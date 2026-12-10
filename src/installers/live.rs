use super::downloads::{
    create_staging_dir, prepare_download_root, publish_staging, write_codex_instructions,
};
use super::transfer::{
    CANCELLED_ERROR, MAX_CONSECUTIVE_FAILURES, MAX_DOWNLOAD_DURATION, MAX_TOKEN_RENEWALS,
    backoff_delay,
};
use super::{InstallerGrant, SavedInstaller, extract_codex_bundle, verify_installer_bytes};
use crate::desktop::Client;
use crate::gateway::{GATEWAY_ROOT, validate_key};
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client as Http, Response};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const TCP_KEEPALIVE: Duration = Duration::from_secs(30);
const MAX_AUTH_BYTES: usize = 32 * 1024;

#[derive(Deserialize)]
struct Authorization {
    code: i64,
    data: Option<InstallerGrant>,
}

fn http(total_timeout: Option<Duration>) -> Result<Http, String> {
    let mut builder = Http::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .tcp_keepalive(TCP_KEEPALIVE)
        .redirect(reqwest::redirect::Policy::none());
    if let Some(timeout) = total_timeout {
        builder = builder.timeout(timeout);
    }
    builder
        .build()
        .map_err(|_| "无法建立安全下载连接".into())
}

async fn authorization(client: Client, key: &str) -> Result<InstallerGrant, String> {
    validate_key(key)?;
    let platform = if cfg!(windows) { "windows" } else { "macos" };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("当前处理器架构暂不提供安装包".into()),
    };
    let request = serde_json::json!({
        "product": client.id(),
        "platform": platform,
        "arch": arch,
    });
    let mut response = http(Some(Duration::from_secs(20)))?
        .post(format!("{GATEWAY_ROOT}/v1/desktop/download-authorizations"))
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .body(request.to_string())
        .send()
        .await
        .map_err(|_| "无法连接 Gateway 下载授权服务，请检查网络或代理设置")?;
    let status = response.status().as_u16();
    if !matches!(status, 200 | 201) {
        return Err(super::installer_authorization_failure(status).into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Gateway 下载授权响应无效")?
    {
        if body.len() + chunk.len() > MAX_AUTH_BYTES {
            return Err("Gateway 下载授权响应无效".into());
        }
        body.extend_from_slice(&chunk);
    }
    let authorization: Authorization =
        serde_json::from_slice(&body).map_err(|_| "Gateway 下载授权响应无效")?;
    let grant = authorization
        .data
        .filter(|_| authorization.code == 0)
        .ok_or("Gateway 暂未提供这个安装包。可以使用官方下载。")?;
    grant.validate(client.id(), platform, arch)?;
    Ok(grant)
}

async fn sleep_interruptible(duration: Duration, cancel: &Arc<AtomicBool>) -> Result<(), String> {
    let cancel = Arc::clone(cancel);
    tauri::async_runtime::spawn_blocking(move || {
        super::transfer::sleep_interruptible(duration, &cancel)
    })
    .await
    .map_err(|_| "下载等待异常中断")?
}

/// Download, verify, and atomically publish the installer on the target download volume
/// with a single on-disk hash pass and no extra cross-volume copies.
pub async fn download_installer(
    client: Client,
    key: &str,
    downloads: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(&str, u64, Option<u64>),
) -> Result<SavedInstaller, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    progress("authorizing", 0, None);
    let mut grant = authorization(client, key).await?;
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    let root = prepare_download_root(downloads)?;
    let staging = create_staging_dir(&root)?;
    let is_zip = grant.installer_type == "zip";
    let staged_download = if is_zip {
        staging.path().join(".bundle.zip")
    } else {
        staging.path().join(&grant.filename)
    };
    let mut file = File::create(&staged_download).map_err(|_| "无法创建安装包")?;
    // Per-socket read_timeout (30s) bounds stalled reads; deadline bounds total duration (1h).
    let fetch = http(None)?;
    let total_size = grant.size_bytes;
    let deadline = Instant::now() + MAX_DOWNLOAD_DURATION;
    let mut received = 0u64;
    let mut consecutive_failures = 0usize;
    let mut renewals = 0usize;
    progress("downloading", 0, Some(total_size));

    while received < total_size {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED_ERROR.into());
        }
        if Instant::now() >= deadline {
            return Err("安装包下载超时，请检查网络后重新下载".into());
        }
        let mut request = fetch
            .get(&grant.download_url)
            .bearer_auth(&grant.download_token)
            .header("Accept-Encoding", "identity");
        if received > 0 {
            request = request.header(RANGE, format!("bytes={received}-"));
        }
        let mut response = match request.send().await {
            Ok(response) => response,
            Err(_) => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络或代理设置后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel).await?;
                continue;
            }
        };
        match response.status().as_u16() {
            502 | 503 | 504 => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel).await?;
                continue;
            }
            401 | 403 => {
                if renewals >= MAX_TOKEN_RENEWALS {
                    return Err("下载授权续期次数已达上限，请重新下载".into());
                }
                let refreshed = authorization(client, key).await?;
                if !grant.same_artifact(&refreshed) {
                    return Err("下载目录已更新，已停止混用文件，请重新下载".into());
                }
                grant = refreshed;
                renewals += 1;
                continue;
            }
            429 => return Err("安装包下载达到限额，请稍后重试".into()),
            _ => response_matches(&response, received, total_size)?,
        }
        let mut chunk_total = 0u64;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED_ERROR.into());
            }
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    let count = chunk.len() as u64;
                    if received + chunk_total + count > total_size {
                        return Err("下载内容超出授权的长度".into());
                    }
                    file.write_all(&chunk).map_err(|_| "无法写入安装包")?;
                    chunk_total += count;
                    progress("downloading", received + chunk_total, Some(total_size));
                }
                Ok(None) | Err(_) => break,
            }
        }
        received += chunk_total;
        if received < total_size {
            if chunk_total > 0 {
                consecutive_failures = 0;
                sleep_interruptible(Duration::from_millis(250), &cancel).await?;
            } else {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel).await?;
            }
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    file.sync_all().map_err(|_| "无法保存安装包")?;
    drop(file);
    progress("verifying", total_size, Some(total_size));

    let product = client.id().to_owned();
    let platform_name = if cfg!(windows) { "windows" } else { "macos" };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("当前处理器架构暂不提供安装包".into()),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        let verify_file = options
            .open(&staged_download)
            .map_err(|_| "无法锁定已下载文件")?;
        verify_installer_bytes(verify_file, &grant)?;

        if is_zip {
            let (msix_path, license_path) = extract_codex_bundle(
                File::open(&staged_download).map_err(|_| "无法读取离线包")?,
                staging.path(),
            )?;
            let _ = fs::remove_file(&staged_download);
            platform::verify_staged(&msix_path, Some(&license_path), &product, arch, &grant)?;
            write_codex_instructions(staging.path())?;
        } else {
            platform::verify_staged(&staged_download, None, &product, arch, &grant)?;
        }
        publish_staging(staging, &root, &product, platform_name, arch, &grant)
    })
    .await
    .map_err(|_| "安装包校验与保存任务异常结束")?
}

fn response_matches(response: &Response, offset: u64, total: u64) -> Result<(), String> {
    if offset == 0 {
        if response.status().as_u16() != 200 {
            return Err("下载服务未返回完整安装包".into());
        }
    } else {
        let expected = format!("bytes {offset}-{}/{total}", total - 1);
        if response.status().as_u16() != 206
            || response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                != Some(&expected)
        {
            return Err("断点续传返回的范围不正确".into());
        }
    }
    if response.content_length() != Some(total - offset) {
        return Err("下载长度与安装包授权不匹配".into());
    }
    Ok(())
}
