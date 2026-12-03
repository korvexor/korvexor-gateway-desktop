use super::{InstallerGrant, verify_installer_bytes};
use crate::desktop::Client;
use crate::gateway::{GATEWAY_ROOT, validate_key};
use reqwest::blocking::{Client as Http, Response};
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::Deserialize;
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

#[derive(Deserialize)]
struct Authorization {
    code: i64,
    data: Option<InstallerGrant>,
}

pub struct PreparedInstaller {
    _directory: tempfile::TempDir,
    path: PathBuf,
    grant: InstallerGrant,
}

impl PreparedInstaller {
    pub fn version(&self) -> &str {
        &self.grant.version
    }

    pub fn filename(&self) -> &str {
        &self.grant.filename
    }

    pub fn launch(&self) -> Result<(), String> {
        let metadata = std::fs::symlink_metadata(&self.path)
            .map_err(|_| "已校验的安装包不可读取，请重新下载")?;
        if !metadata.file_type().is_file() {
            return Err("安装包路径不再指向普通文件".into());
        }
        verify_installer_bytes(
            File::open(&self.path).map_err(|_| "无法读取安装包")?,
            &self.grant,
        )?;
        platform::verify(&self.path, &self.grant)?;
        platform::launch(&self.path, &self.grant)
    }
}

fn http(timeout: Duration) -> Result<Http, String> {
    Http::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法建立安全下载连接".into())
}

fn authorization(client: Client, key: &str) -> Result<InstallerGrant, String> {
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
    let response = http(Duration::from_secs(20))?
        .post(format!("{GATEWAY_ROOT}/v1/desktop/download-authorizations"))
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .body(request.to_string())
        .send()
        .map_err(|_| "无法连接 Gateway 下载授权服务")?;
    match response.status().as_u16() {
        200 | 201 => {}
        401 => return Err("Gateway Key 无效或已撤销".into()),
        403 => return Err("当前 Key 未获准下载安装包".into()),
        404 => return Err("当前系统或架构暂无可下载安装包，请使用官方下载".into()),
        429 => return Err("下载授权请求过多，请稍后再试".into()),
        _ => return Err("下载授权暂不可用".into()),
    }
    let authorization: Authorization = serde_json::from_reader(response.take(32 * 1024))
        .map_err(|_| "Gateway 下载授权响应无效")?;
    let grant = authorization
        .data
        .filter(|_| authorization.code == 0)
        .ok_or("Gateway 未发放下载授权")?;
    grant.validate(client.id(), platform, arch)?;
    Ok(grant)
}

pub fn download_installer(
    client: Client,
    key: &str,
    mut progress: impl FnMut(&str, u64, Option<u64>),
) -> Result<PreparedInstaller, String> {
    progress("authorizing", 0, None);
    let grant = authorization(client, key)?;
    let directory = tempfile::Builder::new()
        .prefix("korvexor-installer-")
        .tempdir()
        .map_err(|_| "无法创建安装包下载目录")?;
    let path = directory
        .path()
        .join(format!("installer.{}", grant.installer_type));
    let mut file = File::create(&path).map_err(|_| "无法创建安装包")?;
    let fetch = http(Duration::from_secs(600))?;
    let mut received = 0;
    progress("downloading", received, Some(grant.size_bytes));
    for _ in 0..3 {
        let mut request = fetch
            .get(&grant.download_url)
            .bearer_auth(&grant.download_token)
            .header("Accept-Encoding", "identity");
        if received > 0 {
            request = request.header(RANGE, format!("bytes={received}-"));
        }
        let Ok(mut response) = request.send() else {
            continue;
        };
        match response.status().as_u16() {
            502 | 503 | 504 => continue,
            401 | 403 => return Err("下载授权已失效，请重新准备安装包".into()),
            429 => return Err("安装包下载达到限额，请稍后重试".into()),
            _ => response_matches(&response, received, grant.size_bytes)?,
        }
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let Ok(count) = response.read(&mut buffer) else {
                break;
            };
            if count == 0 {
                break;
            }
            if received + count as u64 > grant.size_bytes {
                return Err("下载内容超出授权的长度".into());
            }
            file.write_all(&buffer[..count])
                .map_err(|_| "无法写入安装包")?;
            received += count as u64;
            progress("downloading", received, Some(grant.size_bytes));
        }
        if received == grant.size_bytes {
            break;
        }
    }
    if received != grant.size_bytes {
        return Err("安装包下载中断，已停止安装，请重新下载".into());
    }
    file.sync_all().map_err(|_| "无法保存安装包")?;
    drop(file);
    progress("verifying", received, Some(grant.size_bytes));
    verify_installer_bytes(File::open(&path).map_err(|_| "无法读取安装包")?, &grant)?;
    platform::verify(&path, &grant)?;
    Ok(PreparedInstaller {
        _directory: directory,
        path,
        grant,
    })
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
