use super::downloads::{
    create_staging_dir, prepare_download_root, publish_staging, write_codex_instructions,
};
use super::transfer::{
    CANCELLED_ERROR, MAX_CONSECUTIVE_FAILURES, MAX_DOWNLOAD_DURATION, MAX_TOKEN_RENEWALS,
    backoff_delay, sleep_interruptible,
};
use super::{InstallerGrant, SavedInstaller, extract_codex_bundle, verify_installer_bytes};
use crate::account::CONSOLE_API_ROOT;
use crate::desktop::Client;
use crate::gateway::validate_key;
use reqwest::blocking::{Client as Http, Response};
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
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
const AUTH_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_AUTH_BYTES: usize = 32 * 1024;
const AUTH_READ_BUFFER_BYTES: usize = 8 * 1024;
const DOWNLOAD_READ_BUFFER_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
struct Authorization {
    code: i64,
    data: Option<InstallerGrant>,
}

fn http(io_timeout: Duration) -> Result<Http, String> {
    // reqwest::blocking::ClientBuilder::timeout bounds request headers and each Response::read()
    // call (there is no separate read_timeout on blocking::ClientBuilder).
    Http::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(io_timeout)
        .tcp_keepalive(TCP_KEEPALIVE)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法建立安全下载连接".into())
}

fn authorization(client: Client, key: &str) -> Result<InstallerGrant, (Option<u16>, String)> {
    validate_key(key).map_err(|err| (None, err))?;
    let platform = if cfg!(windows) { "windows" } else { "macos" };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err((None, "当前处理器架构暂不提供安装包".into())),
    };
    let request = serde_json::json!({
        "product": client.id(),
        "platform": platform,
        "arch": arch,
    });
    let deadline = Instant::now() + AUTH_TIMEOUT;
    let mut response = http(AUTH_TIMEOUT)
        .map_err(|err| (None, err))?
        .post(format!("{CONSOLE_API_ROOT}/v1/desktop/download-authorizations"))
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .body(request.to_string())
        .send()
        .map_err(|_| {
            (
                None,
                "无法连接 Gateway 下载授权服务，请检查网络或代理设置".into(),
            )
        })?;
    let status = response.status().as_u16();
    if !matches!(status, 200 | 201) {
        return Err((
            Some(status),
            super::installer_authorization_failure(status).into(),
        ));
    }
    let mut body = Vec::new();
    let mut buffer = [0u8; AUTH_READ_BUFFER_BYTES];
    loop {
        if Instant::now() >= deadline {
            return Err((
                None,
                "无法连接 Gateway 下载授权服务，请检查网络或代理设置".into(),
            ));
        }
        match response.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                if body.len() + count > MAX_AUTH_BYTES {
                    return Err((None, "Gateway 下载授权响应无效".into()));
                }
                body.extend_from_slice(&buffer[..count]);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err((None, "Gateway 下载授权响应无效".into())),
        }
    }
    let authorization: Authorization =
        serde_json::from_slice(&body).map_err(|_| (None, "Gateway 下载授权响应无效".into()))?;
    let grant = authorization
        .data
        .filter(|_| authorization.code == 0)
        .ok_or_else(|| (None, "Gateway 暂未提供这个安装包。可以使用官方下载。".into()))?;
    grant
        .validate(client.id(), platform, arch)
        .map_err(|err| (None, err))?;
    Ok(grant)
}

/// Download, verify, and atomically publish the installer on the target download volume
/// with a single on-disk hash pass and no extra cross-volume copies.
pub fn download_installer(
    client: Client,
    key: &str,
    downloads: &Path,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(&str, u64, Option<u64>),
) -> Result<SavedInstaller, String> {
    download_installer_with_refresh(client, key, || Ok(None), downloads, cancel, progress)
}

/// Same as `download_installer`, except if download authorization returns HTTP 401 with the
/// initial (e.g. locally cached) Gateway API Key, invokes `refresh_key` once to obtain a fresh
/// key from the signed-in account session and retries authorization once before failing.
pub fn download_installer_with_refresh(
    client: Client,
    key: &str,
    mut refresh_key: impl FnMut() -> Result<Option<String>, String>,
    downloads: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(&str, u64, Option<u64>),
) -> Result<SavedInstaller, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    progress("authorizing", 0, None);
    let (mut grant, mut active_key) = super::authorize_with_single_refresh(
        key,
        |candidate| authorization(client, candidate),
        &mut refresh_key,
    )?;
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
    // Per-operation timeout (READ_TIMEOUT = 30s) bounds stalled reads; deadline bounds total duration (1h).
    let fetch = http(READ_TIMEOUT)?;
    let total_size = grant.size_bytes;
    let deadline = Instant::now() + MAX_DOWNLOAD_DURATION;
    let mut received = 0u64;
    let mut consecutive_failures = 0usize;
    let mut renewals = 0usize;
    let mut buffer = [0u8; DOWNLOAD_READ_BUFFER_BYTES];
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
        let mut response = match request.send() {
            Ok(response) => response,
            Err(_) => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络或代理设置后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel)?;
                continue;
            }
        };
        match response.status().as_u16() {
            502..=504 => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel)?;
                continue;
            }
            401 | 403 => {
                if renewals >= MAX_TOKEN_RENEWALS {
                    return Err("下载授权续期次数已达上限，请重新下载".into());
                }
                let (refreshed, updated_key) = super::authorize_with_single_refresh(
                    &active_key,
                    |candidate| authorization(client, candidate),
                    &mut refresh_key,
                )?;
                active_key = updated_key;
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
            if Instant::now() >= deadline {
                return Err("安装包下载超时，请检查网络后重新下载".into());
            }
            match response.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let count_u64 = count as u64;
                    if received + chunk_total + count_u64 > total_size {
                        return Err("下载内容超出授权的长度".into());
                    }
                    file.write_all(&buffer[..count])
                        .map_err(|_| "无法写入安装包")?;
                    chunk_total += count_u64;
                    progress("downloading", received + chunk_total, Some(total_size));
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        received += chunk_total;
        if received < total_size {
            if chunk_total > 0 {
                consecutive_failures = 0;
                sleep_interruptible(Duration::from_millis(250), &cancel)?;
            } else {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络后重新下载".into());
                }
                sleep_interruptible(backoff_delay(consecutive_failures), &cancel)?;
            }
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    file.sync_all().map_err(|_| "无法保存安装包")?;
    drop(file);
    progress("verifying", total_size, Some(total_size));

    let product = client.id();
    let platform_name = if cfg!(windows) { "windows" } else { "macos" };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("当前处理器架构暂不提供安装包".into()),
    };
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut verify_file = options
        .open(&staged_download)
        .map_err(|_| "无法锁定已下载文件")?;
    verify_installer_bytes(&mut verify_file, &grant)?;

    if is_zip {
        verify_file
            .seek(SeekFrom::Start(0))
            .map_err(|_| "无法读取离线包")?;
        let (msix_path, license_path) = extract_codex_bundle(&mut verify_file, staging.path())?;
        drop(verify_file);
        let _ = fs::remove_file(&staged_download);
        let mut msix_options = File::options();
        msix_options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            msix_options.share_mode(1);
        }
        let _msix_lock = msix_options
            .open(&msix_path)
            .map_err(|_| "无法锁定已解压的安装包")?;
        platform::verify_staged(&msix_path, Some(&license_path), product, arch, &grant)?;
        drop(_msix_lock);
        write_codex_instructions(staging.path())?;
    } else {
        platform::verify_staged(&staged_download, None, product, arch, &grant)?;
        drop(verify_file);
    }
    publish_staging(staging, &root, product, platform_name, arch, &grant)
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
