use crate::desktop::Desktop;
use crate::desktop::installer_jobs::InstallerJobs;
use crate::desktop::update_policy;
#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
use crate::desktop::paths;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use crate::installers::transfer::{CANCELLED_ERROR, sleep_interruptible};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use minisign_verify::{PublicKey, Signature};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use reqwest::blocking::Client as HttpClient;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use reqwest::header::{ACCEPT, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use std::io::{ErrorKind, Read};
#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
use std::path::Component;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use std::time::{Duration, Instant};
use std::time::SystemTime;
use url::Url;

include!(concat!(env!("OUT_DIR"), "/update_channel.rs"));

pub const UNAVAILABLE: &str = "此版本或安装方式暂未启用在线更新";

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const IO_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const TCP_KEEPALIVE: Duration = Duration::from_secs(30);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MAX_UPDATE_DURATION: Duration = Duration::from_secs(600);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MAX_CONSECUTIVE_FAILURES: usize = 6;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MAX_FULL_RESTARTS: usize = 2;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const BACKOFF_SECONDS: [u64; 5] = [1, 2, 4, 8, 10];
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const DOWNLOAD_READ_BUFFER_BYTES: usize = 64 * 1024;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MANIFEST_READ_BUFFER_BYTES: usize = 8 * 1024;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const PROGRESS_INTERVAL: Duration = Duration::from_millis(125);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const SIGNATURE_VERIFY_ERROR: &str = "更新包签名校验失败，已停止更新";
#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
const MAX_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateStatus {
    pub state: &'static str,
    pub version: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    pub phase: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingUpdate {
    pub version: String,
    pub download_url: Url,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    WindowsInstallerLaunched,
    MacosBundleReplaced(PathBuf),
}

#[derive(Clone, Default)]
pub struct UpdateCancel(Arc<AtomicBool>);

impl UpdateCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0)
    }
}

pub fn platform_manifest_key(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some("windows-x86_64"),
        ("macos", "aarch64") => Some("darwin-aarch64"),
        ("macos", "x86_64") => Some("darwin-x86_64"),
        _ => None,
    }
}

/// Extract the signed version token (`version:<ver>`) from a minisign trusted comment.
///
/// Splits strictly on `'\t'` (matching minisign / Tauri signer format so filenames containing
/// spaces cannot spoof a `version:` token) and rejects empty or duplicate `version:` tokens.
pub fn extract_signed_version(trusted_comment: &str) -> Option<&str> {
    let mut found = None;
    for token in trusted_comment.split('\t') {
        if let Some(version) = token.strip_prefix("version:") {
            if version.is_empty() || found.is_some() {
                return None;
            }
            found = Some(version);
        }
    }
    found
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    platforms: BTreeMap<String, ManifestPlatform>,
}

#[derive(Deserialize)]
struct ManifestPlatform {
    url: String,
    signature: String,
}

pub fn parse_manifest_for_platform(
    manifest_bytes: &[u8],
    manifest_url: &Url,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<Option<PendingUpdate>, String> {
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err("更新清单中的安装包地址或签名无效".into());
    }
    let (Some(platform_key), Some(artifact_suffix)) = (
        platform_manifest_key(os, arch),
        update_policy::platform_artifact(os, arch),
    ) else {
        return Ok(None);
    };

    let manifest: Manifest =
        serde_json::from_slice(manifest_bytes).map_err(|_| "更新清单中的安装包地址或签名无效")?;
    let ordering = compare_semver(&manifest.version, current_version)
        .map_err(|_| "更新清单中的安装包地址或签名无效")?;
    if !ordering.is_gt() {
        return Ok(None);
    }

    let Some(entry) = manifest.platforms.get(platform_key) else {
        return Ok(None);
    };
    let signature = entry.signature.trim();
    if signature.is_empty() {
        return Err("更新清单中的安装包地址或签名无效".into());
    }
    let download_url =
        Url::parse(entry.url.trim()).map_err(|_| "更新清单中的安装包地址或签名无效")?;
    if !update_policy::artifact_matches(
        manifest_url,
        &download_url,
        &manifest.version,
        artifact_suffix,
    ) {
        return Err("更新清单中的安装包地址或签名无效".into());
    }

    Ok(Some(PendingUpdate {
        version: manifest.version,
        download_url,
        signature: signature.to_owned(),
    }))
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn compare_semver(remote: &str, current: &str) -> Result<std::cmp::Ordering, ()> {
    let remote = semver::Version::parse(remote).map_err(|_| ())?;
    let current = semver::Version::parse(current).map_err(|_| ())?;
    Ok(remote.cmp(&current))
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
fn compare_semver(remote: &str, current: &str) -> Result<std::cmp::Ordering, ()> {
    let remote = ParsedSemver::parse(remote)?;
    let current = ParsedSemver::parse(current)?;
    Ok(remote.cmp(&current))
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
#[derive(Debug, PartialEq, Eq)]
enum PreIdentifier {
    Numeric(u64),
    AlphaNumeric(String),
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
impl Ord for PreIdentifier {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNumeric(_)) => Ordering::Less,
            (Self::AlphaNumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNumeric(a), Self::AlphaNumeric(b)) => a.cmp(b),
        }
    }
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
impl PartialOrd for PreIdentifier {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
#[derive(Debug, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreIdentifier>,
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
impl ParsedSemver {
    fn parse(raw: &str) -> Result<Self, ()> {
        let (without_build, build) = match raw.split_once('+') {
            Some((left, right)) => (left, Some(right)),
            None => (raw, None),
        };
        if let Some(build) = build
            && (build.is_empty()
                || build.split('.').any(|part| {
                    part.is_empty()
                        || !part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
        {
            return Err(());
        }

        let (core, pre_raw) = match without_build.split_once('-') {
            Some((left, right)) => (left, Some(right)),
            None => (without_build, None),
        };
        let mut core_parts = core.split('.');
        let major = parse_semver_num(core_parts.next().ok_or(())?)?;
        let minor = parse_semver_num(core_parts.next().ok_or(())?)?;
        let patch = parse_semver_num(core_parts.next().ok_or(())?)?;
        if core_parts.next().is_some() {
            return Err(());
        }

        let mut pre = Vec::new();
        if let Some(pre_raw) = pre_raw {
            if pre_raw.is_empty() {
                return Err(());
            }
            for part in pre_raw.split('.') {
                if part.is_empty()
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                {
                    return Err(());
                }
                if part.bytes().all(|b| b.is_ascii_digit()) {
                    pre.push(PreIdentifier::Numeric(parse_semver_num(part)?));
                } else {
                    pre.push(PreIdentifier::AlphaNumeric(part.to_owned()));
                }
            }
        }

        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
fn parse_semver_num(part: &str) -> Result<u64, ()> {
    if part.is_empty()
        || !part.bytes().all(|b| b.is_ascii_digit())
        || (part.len() > 1 && part.starts_with('0'))
    {
        return Err(());
    }
    part.parse::<u64>().map_err(|_| ())
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
impl Ord for ParsedSemver {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

#[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
impl PartialOrd for ParsedSemver {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(any(test, all(feature = "live", any(windows, target_os = "macos"))))]
fn decode_base64(input: &str) -> Result<Vec<u8>, ()> {
    let bytes = input.as_bytes();
    let (chunks, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(());
    }
    let mut out = Vec::with_capacity(chunks.len().saturating_mul(3));
    let total_chunks = chunks.len();
    for (index, chunk) in chunks.iter().enumerate() {
        let is_last = index + 1 == total_chunks;
        let v0 = decode_b64_digit(chunk[0])?;
        let v1 = decode_b64_digit(chunk[1])?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' || (v1 & 0x0f) != 0 {
                return Err(());
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else if chunk[3] == b'=' {
            if !is_last {
                return Err(());
            }
            let v2 = decode_b64_digit(chunk[2])?;
            if (v2 & 0x03) != 0 {
                return Err(());
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push(((v1 & 0x0f) << 4) | (v2 >> 2));
        } else {
            let v2 = decode_b64_digit(chunk[2])?;
            let v3 = decode_b64_digit(chunk[3])?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push(((v1 & 0x0f) << 4) | (v2 >> 2));
            out.push(((v2 & 0x03) << 6) | v3);
        }
    }
    Ok(out)
}

#[cfg(any(test, all(feature = "live", any(windows, target_os = "macos"))))]
fn decode_b64_digit(byte: u8) -> Result<u8, ()> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(()),
    }
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
#[derive(Clone, Debug)]
pub struct UpdateChannel {
    endpoint: Url,
    pubkey: PublicKey,
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
impl UpdateChannel {
    pub fn from_compiled() -> Option<Self> {
        Self::from_parts(UPDATE_ENDPOINT, UPDATE_PUBKEY)
    }

    pub fn from_parts(endpoint: &str, pubkey: &str) -> Option<Self> {
        update_policy::platform_artifact(std::env::consts::OS, std::env::consts::ARCH)?;
        platform_manifest_key(std::env::consts::OS, std::env::consts::ARCH)?;
        let endpoint = Url::parse(endpoint.trim()).ok()?;
        if !update_policy::is_manifest(&endpoint) {
            return None;
        }
        let pubkey = parse_public_key(pubkey).ok()?;
        Some(Self { endpoint, pubkey })
    }

    pub fn endpoint(&self) -> &Url {
        &self.endpoint
    }

    pub fn verify_update_signature(
        &self,
        payload: &[u8],
        signature_raw: &str,
        expected_version: &str,
    ) -> Result<(), String> {
        verify_signature_with_key(&self.pubkey, payload, signature_raw, expected_version)
    }
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn parse_public_key(raw: &str) -> Result<PublicKey, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    if trimmed.contains('\n') {
        return PublicKey::decode(trimmed).map_err(|_| SIGNATURE_VERIFY_ERROR.into());
    }
    if let Ok(decoded_bytes) = decode_base64(trimmed)
        && let Ok(decoded_str) = std::str::from_utf8(&decoded_bytes)
        && let Ok(key) = PublicKey::decode(decoded_str)
    {
        return Ok(key);
    }
    PublicKey::from_base64(trimmed).map_err(|_| SIGNATURE_VERIFY_ERROR.into())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn parse_signature(raw: &str) -> Result<Signature, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    if trimmed.contains('\n') {
        return Signature::decode(trimmed).map_err(|_| SIGNATURE_VERIFY_ERROR.into());
    }
    let decoded_bytes = decode_base64(trimmed).map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    let decoded_str = std::str::from_utf8(&decoded_bytes).map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    Signature::decode(decoded_str).map_err(|_| SIGNATURE_VERIFY_ERROR.into())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn verify_signature_with_key(
    pubkey: &PublicKey,
    payload: &[u8],
    signature_raw: &str,
    expected_version: &str,
) -> Result<(), String> {
    let signature = parse_signature(signature_raw)?;
    pubkey
        .verify(payload, &signature, false)
        .map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    let signed_version =
        extract_signed_version(signature.trusted_comment()).ok_or(SIGNATURE_VERIFY_ERROR)?;
    if signed_version != expected_version {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    Ok(())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn verify_update_signature(
    pubkey_raw: &str,
    payload: &[u8],
    signature_raw: &str,
    expected_version: &str,
) -> Result<(), String> {
    let pubkey = parse_public_key(pubkey_raw)?;
    verify_signature_with_key(&pubkey, payload, signature_raw, expected_version)
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn http_client(timeout: Duration, error_message: &'static str) -> Result<HttpClient, String> {
    HttpClient::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        .tcp_keepalive(TCP_KEEPALIVE)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| error_message.into())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn fetch_manifest(
    channel: &UpdateChannel,
    current_version: &str,
) -> Result<Option<PendingUpdate>, String> {
    let client = http_client(MANIFEST_TIMEOUT, "无法初始化桌面工具更新")?;
    let deadline = Instant::now() + MANIFEST_TIMEOUT;
    let mut response = client
        .get(channel.endpoint.clone())
        .header(ACCEPT, "application/json")
        .send()
        .map_err(|_| "无法检查桌面工具更新，请检查网络或代理设置后重试")?;
    let status = response.status().as_u16();
    if status == 204 {
        return Ok(None);
    }
    if status != 200 {
        return Err("无法检查桌面工具更新，请检查网络或代理设置后重试".into());
    }

    let mut body = Vec::new();
    let mut read_buf = [0u8; MANIFEST_READ_BUFFER_BYTES];
    loop {
        if Instant::now() >= deadline {
            return Err("无法检查桌面工具更新，请检查网络或代理设置后重试".into());
        }
        match response.read(&mut read_buf) {
            Ok(0) => break,
            Ok(count) => {
                if body.len() + count > MAX_MANIFEST_BYTES {
                    return Err("更新清单中的安装包地址或签名无效".into());
                }
                body.extend_from_slice(&read_buf[..count]);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err("无法检查桌面工具更新，请检查网络或代理设置后重试".into()),
        }
    }

    parse_manifest_for_platform(
        &body,
        &channel.endpoint,
        current_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn download_resumable<F>(
    url: &Url,
    cancel: &UpdateCancel,
    mut on_progress: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(UpdateProgress),
{
    let client = http_client(IO_TIMEOUT, "无法建立安全更新连接")?;
    let cancel_flag = cancel.flag();
    let deadline = Instant::now() + MAX_UPDATE_DURATION;
    let mut bytes: Vec<u8> = Vec::new();
    let mut expected_total: Option<u64> = None;
    let mut etag: Option<String> = None;
    let mut consecutive_failures = 0usize;
    let mut full_restarts = 0usize;
    let mut last_report = Instant::now();
    let mut read_buf = vec![0u8; DOWNLOAD_READ_BUFFER_BYTES];

    on_progress(UpdateProgress {
        phase: "downloading",
        downloaded: 0,
        total: None,
    });

    loop {
        if cancel.is_cancelled() {
            return Err(CANCELLED_ERROR.into());
        }
        if Instant::now() >= deadline {
            return Err("下载桌面工具更新超时，请稍后重试".into());
        }

        let offset = bytes.len() as u64;
        let mut request = client
            .get(url.clone())
            .header(ACCEPT, "application/octet-stream")
            .header("Accept-Encoding", "identity");
        if offset > 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
            if let Some(tag) = &etag {
                request = request.header(IF_RANGE, tag);
            }
        }

        let mut response = match request.send() {
            Ok(response) => response,
            Err(_) => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("无法下载桌面工具更新包，请检查网络或代理设置后重试".into());
                }
                let delay = Duration::from_secs(
                    BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                );
                sleep_interruptible(delay, &cancel_flag)?;
                continue;
            }
        };

        let status = response.status().as_u16();
        if matches!(status, 502..=504) {
            consecutive_failures += 1;
            if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                return Err("无法下载桌面工具更新包，请稍后重试".into());
            }
            let delay = Duration::from_secs(
                BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
            );
            sleep_interruptible(delay, &cancel_flag)?;
            continue;
        }

        let content_range = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok());
        let content_length = response.content_length();
        let response_etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);

        match update_policy::validate_update_response(
            status,
            offset,
            expected_total,
            content_range,
            content_length,
            MAX_UPDATE_BYTES,
        )? {
            update_policy::UpdateRangePlan::Append { total } => {
                if expected_total.is_none() {
                    expected_total = total;
                }
                if etag.is_none() {
                    etag = response_etag;
                }
            }
            update_policy::UpdateRangePlan::RestartFromZero { total } => {
                full_restarts += 1;
                if full_restarts > MAX_FULL_RESTARTS {
                    return Err("更新包下载多次重置，请稍后重试".into());
                }
                bytes.clear();
                expected_total = total;
                etag = response_etag;
            }
        }

        let mut made_progress = false;
        let mut stream_failed = false;
        loop {
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.into());
            }
            if Instant::now() >= deadline {
                return Err("下载桌面工具更新超时，请稍后重试".into());
            }
            match response.read(&mut read_buf) {
                Ok(0) => break,
                Ok(count) => {
                    let next_len = bytes.len() as u64 + count as u64;
                    if next_len > MAX_UPDATE_BYTES {
                        return Err("更新包长度超出安全上限".into());
                    }
                    if expected_total.is_some_and(|total| next_len > total) {
                        return Err("更新包长度与清单响应不一致".into());
                    }
                    bytes.extend_from_slice(&read_buf[..count]);
                    made_progress = true;
                    let downloaded = bytes.len() as u64;
                    if last_report.elapsed() >= PROGRESS_INTERVAL
                        || expected_total == Some(downloaded)
                    {
                        on_progress(UpdateProgress {
                            phase: "downloading",
                            downloaded,
                            total: expected_total,
                        });
                        last_report = Instant::now();
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => {
                    stream_failed = true;
                    break;
                }
            }
        }

        let downloaded = bytes.len() as u64;
        if !stream_failed
            && expected_total.is_none_or(|total| downloaded == total)
            && downloaded > 0
        {
            return Ok(bytes);
        }
        if made_progress {
            consecutive_failures = 0;
            sleep_interruptible(Duration::from_millis(250), &cancel_flag)?;
        } else {
            consecutive_failures += 1;
            if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                return Err("无法下载桌面工具更新包，请稍后重试".into());
            }
            let delay = Duration::from_secs(
                BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
            );
            sleep_interruptible(delay, &cancel_flag)?;
        }
    }
}

pub fn prune_old_update_logs(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut logs: Vec<(SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("update-") || !name.ends_with(".log") {
                return None;
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() || meta.file_type().is_symlink() {
                return None;
            }
            Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), path))
        })
        .collect();
    if logs.len() <= keep {
        return;
    }
    logs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, stale) in logs.into_iter().skip(keep) {
        let _ = fs::remove_file(stale);
    }
}

#[cfg(any(test, all(feature = "live", windows, not(debug_assertions))))]
fn is_real_absolute_dir(path: &Path) -> bool {
    path.is_absolute()
        && fs::symlink_metadata(path)
            .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
}

#[cfg(any(test, all(feature = "live", windows, not(debug_assertions))))]
fn resolve_windows_temp_base(
    local_app_data_dir: Option<&Path>,
    fallback_temp: PathBuf,
) -> Result<PathBuf, String> {
    if let Some(candidate) = local_app_data_dir
        .and_then(Path::parent)
        .map(|parent| parent.join("Temp"))
        && is_real_absolute_dir(&candidate)
    {
        return Ok(candidate);
    }
    if is_real_absolute_dir(&fallback_temp) {
        return Ok(fallback_temp);
    }
    Err("无法安装桌面工具更新，请关闭其他实例后重试".into())
}

#[cfg(any(test, all(feature = "live", windows, not(debug_assertions))))]
fn stage_windows_msi(
    base_temp_dir: &Path,
    version: &str,
    bytes: &[u8],
) -> Result<(tempfile::TempDir, PathBuf), String> {
    use std::io::Write;

    if version.is_empty()
        || version
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')))
    {
        return Err("更新包校验失败，已停止更新".into());
    }
    if !is_real_absolute_dir(base_temp_dir) {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }

    let staging_dir = tempfile::Builder::new()
        .prefix("korvexor-gateway-update-")
        .tempdir_in(base_temp_dir)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    let mut staged = tempfile::NamedTempFile::new_in(staging_dir.path())
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    staged
        .write_all(bytes)
        .and_then(|_| staged.as_file().sync_all())
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;

    let target = staging_dir
        .path()
        .join(format!("korvexor-gateway-desktop-{version}.msi"));
    if !target.is_absolute() {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }
    staged
        .persist_noclobber(&target)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    Ok((staging_dir, target))
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn windows_update_log_path() -> Option<PathBuf> {
    use std::time::UNIX_EPOCH;

    let dir = paths::app_local_data_dir()
        .ok()?
        .join("logs")
        .join("install");
    fs::create_dir_all(&dir).ok()?;
    let meta = fs::symlink_metadata(&dir).ok()?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return None;
    }
    prune_old_update_logs(&dir, 10);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let path = dir.join(format!("update-{ts}.log"));
    let text = path.to_str()?;
    (!text.contains('"')).then_some(path)
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn machine_msi_directory() -> Option<PathBuf> {
    use winreg::{
        RegKey,
        enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY},
    };

    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let marker = machine
        .open_subkey_with_flags(r"Software\Korvexor\GatewayDesktop\Installer", flags)
        .ok()?;
    let path: String = marker.get_value("InstallPath").ok()?;
    let product_code: String = marker.get_value("ProductCode").ok()?;
    let native_registration = machine
        .open_subkey_with_flags(
            format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{product_code}"),
            flags,
        )
        .ok()?;
    if native_registration
        .get_value::<u32, _>("WindowsInstaller")
        .ok()?
        != 1
    {
        return None;
    }
    let registered: String = native_registration.get_value("InstallLocation").ok()?;
    let path = PathBuf::from(path).canonicalize().ok()?;
    (PathBuf::from(registered).canonicalize().ok()? == path).then_some(path)
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn install_verified_bytes(
    _installed_executable: &Path,
    update: &PendingUpdate,
    bytes: &[u8],
) -> Result<InstallOutcome, String> {
    // Never write temporary MSI files inside %LOCALAPPDATA%\com.korvexor.gateway-desktop\,
    // because GatewayDataActions rejects uninstall cleanup if anything other than EBWebView
    // or logs exists there.
    let base_temp = resolve_windows_temp_base(
        paths::app_local_data_dir().ok().as_deref(),
        std::env::temp_dir(),
    )?;
    let (staging_dir, msi_path) = stage_windows_msi(&base_temp, &update.version, bytes)?;
    if !msi_path.is_absolute() {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }
    let log_path = windows_update_log_path();
    let system_root = std::env::var_os("SystemRoot")
        .ok_or("无法安装桌面工具更新，请关闭其他实例后重试")?;
    let system_root_path = PathBuf::from(&system_root);
    if !system_root_path.is_absolute() {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }
    let msiexec = system_root_path.join(r"System32\msiexec.exe");
    let mut command = std::process::Command::new(msiexec);
    command
        .arg("/i")
        .arg(&msi_path)
        .arg("/passive")
        .arg("REBOOT=ReallySuppress");
    if let Some(log_path) = log_path {
        command.arg("/L*V!").arg(log_path);
    }
    command
        .spawn()
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试".to_string())?;
    // Keep staged directory only after msiexec has spawned; on any prior error, dropping
    // `staging_dir` removes the staged MSI and directory automatically.
    let _ = staging_dir.keep();
    Ok(InstallOutcome::WindowsInstallerLaunched)
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn sanitize_relative_tar_path(path: &Path) -> Result<Option<PathBuf>, String> {
    if path.is_absolute() {
        return Err("更新包校验失败，已停止更新".into());
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("更新包校验失败，已停止更新".into());
            }
        }
    }
    Ok((!clean.as_os_str().is_empty()).then_some(clean))
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn validate_relative_symlink_target(entry_rel_path: &Path, target: &Path) -> Result<(), String> {
    if target.is_absolute() {
        return Err("更新包校验失败，已停止更新".into());
    }
    let mut depth: Vec<std::ffi::OsString> = entry_rel_path
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_os_string()),
            _ => None,
        })
        .collect();
    for component in target.components() {
        match component {
            Component::Normal(part) => depth.push(part.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth.pop().is_none() {
                    return Err("更新包校验失败，已停止更新".into());
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("更新包校验失败，已停止更新".into());
            }
        }
    }
    Ok(())
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn swap_bundle_with_backup(target_app: &Path, staged_app: &Path) -> Result<(), String> {
    let install_dir = target_app
        .parent()
        .ok_or("无法安装桌面工具更新，请关闭其他实例后重试")?;
    let app_name = target_app
        .file_name()
        .ok_or("无法安装桌面工具更新，请关闭其他实例后重试")?;
    let backup_dir = tempfile::Builder::new()
        .prefix(".korvexor-update-backup-")
        .tempdir_in(install_dir)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    let backup_app = backup_dir.path().join(app_name);

    fs::rename(target_app, &backup_app)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    if fs::rename(staged_app, target_app).is_err() {
        if fs::rename(&backup_app, target_app).is_ok() {
            return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
        }
        let kept_dir = backup_dir.keep();
        return Err(format!(
            "更新未完成，上一版本保存在 {}",
            kept_dir.join(app_name).display()
        ));
    }
    drop(backup_dir);
    Ok(())
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn resolve_macos_app_bundle(executable: &Path, home: Option<&Path>) -> Option<PathBuf> {
    use std::ffi::OsStr;

    let resolved = executable.canonicalize().ok()?;
    let macos = resolved.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let install_dir = bundle.parent()?;
    let system_apps = Path::new("/Applications").canonicalize().ok();
    let user_apps = home.and_then(|dir| dir.join("Applications").canonicalize().ok());
    let installed = [system_apps, user_apps]
        .into_iter()
        .flatten()
        .any(|path| path == install_dir);
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension() == Some(OsStr::new("app"))
        && installed)
        .then(|| bundle.to_path_buf())
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn ensure_no_symlink_ancestors(root: &Path, rel_path: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in rel_path.components() {
        if let Component::Normal(part) = component {
            current.push(part);
            if let Ok(meta) = fs::symlink_metadata(&current)
                && meta.file_type().is_symlink()
            {
                return Err("更新包校验失败，已停止更新".into());
            }
        }
    }
    Ok(())
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn is_single_safe_filename(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn verify_symlinks_within_bundle(bundle_root: &Path, current: &Path) -> Result<(), String> {
    let canonical_bundle = bundle_root
        .canonicalize()
        .map_err(|_| "更新包校验失败，已停止更新")?;
    verify_symlinks_within_bundle_inner(&canonical_bundle, bundle_root, current)
}

#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
fn verify_symlinks_within_bundle_inner(
    canonical_bundle: &Path,
    bundle_root: &Path,
    current: &Path,
) -> Result<(), String> {
    for entry in fs::read_dir(current).map_err(|_| "更新包校验失败，已停止更新")? {
        let entry = entry.map_err(|_| "更新包校验失败，已停止更新")?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|_| "更新包校验失败，已停止更新")?;
        if meta.file_type().is_symlink() {
            let link_target = fs::read_link(&path).map_err(|_| "更新包校验失败，已停止更新")?;
            let rel = path
                .strip_prefix(bundle_root)
                .map_err(|_| "更新包校验失败，已停止更新")?;
            validate_relative_symlink_target(rel, &link_target)?;
            // Reject dangling symlinks, symlink loops, and any symlink resolving outside
            // the staged `.app` bundle.
            let resolved = path
                .canonicalize()
                .map_err(|_| "更新包校验失败，已停止更新")?;
            if !resolved.starts_with(canonical_bundle) {
                return Err("更新包校验失败，已停止更新".into());
            }
        } else if meta.is_dir() {
            verify_symlinks_within_bundle_inner(canonical_bundle, bundle_root, &path)?;
        }
    }
    Ok(())
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn extract_tar_gz_safely(bytes: &[u8], staging_root: &Path) -> Result<(), String> {
    use flate2::read::GzDecoder;
    use std::io::{Cursor, Write};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tar::{Archive, EntryType};

    let decoder = GzDecoder::new(Cursor::new(bytes));
    let mut archive = Archive::new(decoder);
    let mut total_written = 0u64;
    let mut copy_buf = vec![0u8; 64 * 1024];
    let mut deferred_dir_modes: Vec<(PathBuf, u32)> = Vec::new();

    for entry in archive
        .entries()
        .map_err(|_| "更新包校验失败，已停止更新")?
    {
        let mut entry = entry.map_err(|_| "更新包校验失败，已停止更新")?;
        let entry_type = entry.header().entry_type();
        if matches!(
            entry_type,
            EntryType::XGlobalHeader
                | EntryType::XHeader
                | EntryType::GNULongName
                | EntryType::GNULongLink
        ) {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|_| "更新包校验失败，已停止更新")?
            .into_owned();
        let Some(rel_path) = sanitize_relative_tar_path(&raw_path)? else {
            if entry_type == EntryType::Directory {
                continue;
            }
            return Err("更新包校验失败，已停止更新".into());
        };
        let dest_path = staging_root.join(&rel_path);
        let mode = entry.header().mode().ok().map(|value| value & 0o777);

        match entry_type {
            EntryType::Directory => {
                ensure_no_symlink_ancestors(staging_root, &rel_path)?;
                fs::create_dir_all(&dest_path)
                    .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
                if let Some(mode) = mode {
                    deferred_dir_modes.push((dest_path, mode));
                }
            }
            EntryType::Regular | EntryType::Continuous => {
                if let Some(parent_rel) = rel_path.parent() {
                    ensure_no_symlink_ancestors(staging_root, parent_rel)?;
                    fs::create_dir_all(staging_root.join(parent_rel))
                        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
                }
                if fs::symlink_metadata(&dest_path).is_ok() {
                    return Err("更新包校验失败，已停止更新".into());
                }
                let mut file = fs::File::create_new(&dest_path)
                    .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
                loop {
                    let count = entry
                        .read(&mut copy_buf)
                        .map_err(|_| "更新包校验失败，已停止更新")?;
                    if count == 0 {
                        break;
                    }
                    total_written = total_written
                        .checked_add(count as u64)
                        .ok_or("更新包校验失败，已停止更新")?;
                    if total_written > MAX_EXTRACTED_BYTES {
                        return Err("更新包校验失败，已停止更新".into());
                    }
                    file.write_all(&copy_buf[..count])
                        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
                }
                if let Some(mode) = mode {
                    let _ = fs::set_permissions(&dest_path, fs::Permissions::from_mode(mode));
                }
            }
            EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(|_| "更新包校验失败，已停止更新")?
                    .ok_or("更新包校验失败，已停止更新")?
                    .into_owned();
                validate_relative_symlink_target(&rel_path, &target)?;
                if let Some(parent_rel) = rel_path.parent() {
                    ensure_no_symlink_ancestors(staging_root, parent_rel)?;
                    fs::create_dir_all(staging_root.join(parent_rel))
                        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
                }
                if fs::symlink_metadata(&dest_path).is_ok() {
                    return Err("更新包校验失败，已停止更新".into());
                }
                symlink(&target, &dest_path)
                    .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
            }
            _ => return Err("更新包校验失败，已停止更新".into()),
        }
    }

    // Apply directory modes deepest-first so read-only parent directories do not block
    // child file/directory creation during extraction.
    deferred_dir_modes.sort_by(|(a, _), (b, _)| b.components().count().cmp(&a.components().count()));
    for (dir_path, mode) in deferred_dir_modes {
        let _ = fs::set_permissions(&dir_path, fs::Permissions::from_mode(mode));
    }

    Ok(())
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn verify_staged_macos_app(staging_root: &Path, expected_version: &str) -> Result<PathBuf, String> {
    let staged_app = staging_root.join("Korvexor Gateway.app");
    let app_meta = fs::symlink_metadata(&staged_app).map_err(|_| "更新包校验失败，已停止更新")?;
    if !app_meta.is_dir() || app_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    let contents_dir = staged_app.join("Contents");
    let contents_meta =
        fs::symlink_metadata(&contents_dir).map_err(|_| "更新包校验失败，已停止更新")?;
    if !contents_meta.is_dir() || contents_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    let info_plist = contents_dir.join("Info.plist");
    let plist_meta =
        fs::symlink_metadata(&info_plist).map_err(|_| "更新包校验失败，已停止更新")?;
    if !plist_meta.is_file() || plist_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    let value = plist::Value::from_file(&info_plist).map_err(|_| "更新包校验失败，已停止更新")?;
    let dict = value
        .as_dictionary()
        .ok_or("更新包校验失败，已停止更新")?;
    let bundle_id = dict
        .get("CFBundleIdentifier")
        .and_then(plist::Value::as_string);
    let version = dict
        .get("CFBundleShortVersionString")
        .and_then(plist::Value::as_string);
    let executable_name = dict
        .get("CFBundleExecutable")
        .and_then(plist::Value::as_string)
        .filter(|name| is_single_safe_filename(name))
        .ok_or("更新包校验失败，已停止更新")?;
    if bundle_id != Some(paths::APP_IDENTIFIER) || version != Some(expected_version) {
        return Err("更新包校验失败，已停止更新".into());
    }

    let macos_dir = contents_dir.join("MacOS");
    let macos_meta =
        fs::symlink_metadata(&macos_dir).map_err(|_| "更新包校验失败，已停止更新")?;
    if !macos_meta.is_dir() || macos_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    let executable_path = macos_dir.join(executable_name);
    let exec_meta =
        fs::symlink_metadata(&executable_path).map_err(|_| "更新包校验失败，已停止更新")?;
    if !exec_meta.is_file() || exec_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    verify_symlinks_within_bundle(&staged_app, &staged_app)?;
    Ok(staged_app)
}

#[cfg(target_os = "macos")]
pub fn relaunch_macos_app(app_path: &Path) -> Result<(), String> {
    std::process::Command::new("/usr/bin/open")
        .arg("-n")
        .arg(app_path)
        .spawn()
        .map_err(|_| "无法重新启动桌面工具".to_string())?;
    Ok(())
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn install_verified_bytes(
    installed_executable: &Path,
    update: &PendingUpdate,
    bytes: &[u8],
) -> Result<InstallOutcome, String> {
    let home = paths::home_dir().ok();
    let target_app = resolve_macos_app_bundle(installed_executable, home.as_deref())
        .ok_or(UNAVAILABLE)?;
    let install_dir = target_app
        .parent()
        .ok_or("无法安装桌面工具更新，请关闭其他实例后重试")?;
    let staging_dir = tempfile::Builder::new()
        .prefix(".korvexor-update-stage-")
        .tempdir_in(install_dir)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;

    extract_tar_gz_safely(bytes, staging_dir.path())?;
    let staged_app = verify_staged_macos_app(staging_dir.path(), &update.version)?;
    swap_bundle_with_backup(&target_app, &staged_app)?;

    // Refresh LaunchServices metadata; the caller drops InstanceGuard before invoking
    // `relaunch_macos_app` so the new instance does not race with the single-instance lock.
    let _ = std::process::Command::new("/usr/bin/touch")
        .arg(&target_app)
        .status();
    Ok(InstallOutcome::MacosBundleReplaced(target_app))
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn verified_installed_executable(installed_executable: Option<&Path>) -> Option<PathBuf> {
    let executable = installed_executable?;
    #[cfg(windows)]
    {
        if !update_policy::matches_registered_msi(executable, &machine_msi_directory()?) {
            return None;
        }
        Some(executable.to_path_buf())
    }
    #[cfg(target_os = "macos")]
    {
        let home = paths::home_dir().ok();
        resolve_macos_app_bundle(executable, home.as_deref())?;
        Some(executable.to_path_buf())
    }
}

#[derive(Clone, Default)]
pub struct UpdateRuntime;

impl UpdateRuntime {
    pub fn new() -> Self {
        Self
    }

    pub fn check_update(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
    ) -> Result<UpdateStatus, String> {
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            if let Some(channel) = UpdateChannel::from_compiled()
                && verified_installed_executable(installed_executable).is_some()
            {
                return Ok(match fetch_manifest(&channel, current_version)? {
                    Some(update) => UpdateStatus {
                        state: "available",
                        message: format!("可更新到 {}", update.version),
                        version: update.version,
                    },
                    None => UpdateStatus {
                        state: "current",
                        version: current_version.to_owned(),
                        message: "当前暂无可用更新".into(),
                    },
                });
            }
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        let _ = installed_executable;

        Ok(UpdateStatus {
            state: "unavailable",
            version: current_version.to_owned(),
            message: UNAVAILABLE.into(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn install_update<F>(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
        expected_version: &str,
        desktop: &Arc<Mutex<Desktop>>,
        installers: &InstallerJobs,
        cancel: &UpdateCancel,
        mut on_progress: F,
    ) -> Result<InstallOutcome, String>
    where
        F: FnMut(UpdateProgress),
    {
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            let channel = UpdateChannel::from_compiled().ok_or(UNAVAILABLE)?;
            let executable =
                verified_installed_executable(installed_executable).ok_or(UNAVAILABLE)?;
            installers.ensure_update_safe()?;
            {
                let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
                desktop.ensure_update_safe()?;
            }
            cancel.reset();
            let update = fetch_manifest(&channel, current_version)?
                .filter(|update| update.version == expected_version)
                .ok_or("可用版本已变化，请重新检查更新")?;
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.into());
            }
            let bytes = download_resumable(&update.download_url, cancel, &mut on_progress)?;
            let downloaded = bytes.len() as u64;
            channel.verify_update_signature(&bytes, &update.signature, &update.version)?;
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.into());
            }
            installers.ensure_update_safe()?;
            {
                let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
                desktop.ensure_update_safe()?;
            }
            on_progress(UpdateProgress {
                phase: "installing",
                downloaded,
                total: Some(downloaded),
            });
            install_verified_bytes(&executable, &update, &bytes)
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = (
                installed_executable,
                current_version,
                expected_version,
                desktop,
                installers,
                cancel,
                &mut on_progress,
            );
            Err(UNAVAILABLE.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn sample_manifest_url() -> Url {
        Url::parse("https://api.korvexor.cn/v1/desktop-updates/latest.json").unwrap()
    }

    #[test]
    fn platform_manifest_key_maps_supported_targets() {
        assert_eq!(
            platform_manifest_key("windows", "x86_64"),
            Some("windows-x86_64")
        );
        assert_eq!(
            platform_manifest_key("macos", "aarch64"),
            Some("darwin-aarch64")
        );
        assert_eq!(
            platform_manifest_key("macos", "x86_64"),
            Some("darwin-x86_64")
        );
        assert_eq!(platform_manifest_key("windows", "aarch64"), None);
        assert_eq!(platform_manifest_key("linux", "x86_64"), None);
    }

    #[test]
    fn parse_manifest_extracts_platform_entry() {
        let manifest_url = sample_manifest_url();
        let manifest = br#"{
            "version": "0.3.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.3.0-windows-x64.msi",
                    "signature": "dGVzdC1zaWduYXR1cmU="
                },
                "darwin-aarch64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.3.0-macos-arm64.app.tar.gz",
                    "signature": "ZGFyd2luLXNpZw=="
                }
            }
        }"#;

        let win = parse_manifest_for_platform(manifest, &manifest_url, "0.2.0", "windows", "x86_64")
            .expect("valid windows manifest should parse")
            .expect("newer version should be returned");
        assert_eq!(win.version, "0.3.0");
        assert_eq!(
            win.download_url.as_str(),
            "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.3.0-windows-x64.msi"
        );
        assert_eq!(win.signature, "dGVzdC1zaWduYXR1cmU=");

        let mac = parse_manifest_for_platform(manifest, &manifest_url, "0.2.0", "macos", "aarch64")
            .expect("valid macOS manifest should parse")
            .expect("newer macOS version should be returned");
        assert_eq!(mac.version, "0.3.0");
        assert_eq!(mac.signature, "ZGFyd2luLXNpZw==");

        // Missing platform entry returns Ok(None).
        let missing_platform =
            parse_manifest_for_platform(manifest, &manifest_url, "0.2.0", "macos", "x86_64")
                .expect("missing platform entry should not error");
        assert_eq!(missing_platform, None);
    }

    #[test]
    fn parse_manifest_rejects_same_or_older_semver_versions() {
        let manifest_url = sample_manifest_url();
        let manifest = br#"{
            "version": "0.2.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.2.0/korvexor-gateway-desktop-0.2.0-windows-x64.msi",
                    "signature": "c2ln"
                }
            }
        }"#;

        assert_eq!(
            parse_manifest_for_platform(manifest, &manifest_url, "0.2.0", "windows", "x86_64"),
            Ok(None)
        );
        assert_eq!(
            parse_manifest_for_platform(manifest, &manifest_url, "0.2.1", "windows", "x86_64"),
            Ok(None)
        );
        assert_eq!(
            parse_manifest_for_platform(manifest, &manifest_url, "1.0.0", "windows", "x86_64"),
            Ok(None)
        );
        // Prerelease is older than release; release is newer than prerelease.
        let prerelease = br#"{
            "version": "0.3.0-rc.1",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0-rc.1/korvexor-gateway-desktop-0.3.0-rc.1-windows-x64.msi",
                    "signature": "c2ln"
                }
            }
        }"#;
        assert_eq!(
            parse_manifest_for_platform(prerelease, &manifest_url, "0.3.0", "windows", "x86_64"),
            Ok(None)
        );
    }

    #[test]
    fn parse_manifest_rejects_invalid_url_host_filename_or_empty_signature() {
        let manifest_url = sample_manifest_url();

        let wrong_host = br#"{
            "version": "0.3.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://evil.example/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.3.0-windows-x64.msi",
                    "signature": "c2ln"
                }
            }
        }"#;
        assert_eq!(
            parse_manifest_for_platform(wrong_host, &manifest_url, "0.2.0", "windows", "x86_64"),
            Err("更新清单中的安装包地址或签名无效".into())
        );

        let wrong_filename = br#"{
            "version": "0.3.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.2.9-windows-x64.msi",
                    "signature": "c2ln"
                }
            }
        }"#;
        assert_eq!(
            parse_manifest_for_platform(
                wrong_filename,
                &manifest_url,
                "0.2.0",
                "windows",
                "x86_64"
            ),
            Err("更新清单中的安装包地址或签名无效".into())
        );

        let empty_signature = br#"{
            "version": "0.3.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.3.0/korvexor-gateway-desktop-0.3.0-windows-x64.msi",
                    "signature": "   "
                }
            }
        }"#;
        assert_eq!(
            parse_manifest_for_platform(
                empty_signature,
                &manifest_url,
                "0.2.0",
                "windows",
                "x86_64"
            ),
            Err("更新清单中的安装包地址或签名无效".into())
        );

        let oversized = vec![b' '; MAX_MANIFEST_BYTES + 1];
        assert!(
            parse_manifest_for_platform(&oversized, &manifest_url, "0.2.0", "windows", "x86_64")
                .is_err()
        );
    }

    #[test]
    fn extract_signed_version_parses_strict_tokens() {
        assert_eq!(
            extract_signed_version(
                "timestamp:1700000000\tfile:korvexor-gateway-desktop-0.3.0-windows-x64.msi\tversion:0.3.0"
            ),
            Some("0.3.0")
        );
        assert_eq!(
            extract_signed_version(
                "timestamp:1700000000\tfile:Korvexor Gateway.app.tar.gz\tversion:1.2.3"
            ),
            Some("1.2.3")
        );
        // Spaces inside filenames must not spoof a `version:` token.
        assert_eq!(
            extract_signed_version(
                "timestamp:1700000000\tfile:Korvexor Gateway version:9.9.9.app.tar.gz\tversion:1.2.3"
            ),
            Some("1.2.3")
        );
        assert_eq!(
            extract_signed_version("timestamp:1700000000 file:app.msi version:2.0.1"),
            None
        );
        assert_eq!(
            extract_signed_version("timestamp:1700000000\tfile:app.msi"),
            None
        );
        assert_eq!(
            extract_signed_version("timestamp:1700000000\tfile:app-version:0.3.0.msi"),
            None
        );
        assert_eq!(
            extract_signed_version("timestamp:1700000000\tversion:"),
            None
        );
        assert_eq!(
            extract_signed_version("timestamp:1700000000\tversion:0.2.0\tversion:0.3.0"),
            None
        );
    }

    #[test]
    fn strict_base64_decoder_matches_rfc4648() {
        assert_eq!(decode_base64(""), Ok(Vec::new()));
        assert_eq!(decode_base64("Zg=="), Ok(b"f".to_vec()));
        assert_eq!(decode_base64("Zm8="), Ok(b"fo".to_vec()));
        assert_eq!(decode_base64("Zm9v"), Ok(b"foo".to_vec()));
        assert_eq!(decode_base64("Zm9vYg=="), Ok(b"foob".to_vec()));
        assert_eq!(decode_base64("Zm9vYmE="), Ok(b"fooba".to_vec()));
        assert_eq!(decode_base64("Zm9vYmFy"), Ok(b"foobar".to_vec()));

        // Reject invalid length, non-canonical pad bits, mid-string padding, bad alphabet.
        assert!(decode_base64("abc").is_err());
        assert!(decode_base64("Zh==").is_err());
        assert!(decode_base64("Zm9=").is_err());
        assert!(decode_base64("Zg==Zg==").is_err());
        assert!(decode_base64("Zm9!").is_err());
    }

    #[test]
    fn prune_old_update_logs_keeps_latest_ten_and_preserves_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let unrelated = dir.path().join("other.log");
        fs::write(&unrelated, b"keep").unwrap();
        let subdir = dir.path().join("update-dir.log");
        fs::create_dir(&subdir).unwrap();

        for idx in 0..12 {
            let path = dir.path().join(format!("update-{idx:02}.log"));
            fs::write(&path, format!("log-{idx}")).unwrap();
            // Sleep briefly only if needed? Instead use explicit order via filename tie-breaker
            // when timestamps are equal on fast filesystems.
        }

        prune_old_update_logs(dir.path(), 10);

        let remaining_logs: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (name.starts_with("update-") && entry.path().is_file()).then_some(name)
            })
            .collect();
        assert_eq!(remaining_logs.len(), 10);
        assert!(unrelated.is_file());
        assert!(subdir.is_dir());
    }

    #[test]
    fn stage_windows_msi_uses_unique_dir_and_cleans_up_on_drop() {
        let root = tempfile::tempdir().unwrap();
        let app_local_data = root.path().join("com.korvexor.gateway-desktop");
        let sibling_temp = root.path().join("Temp");
        fs::create_dir(&app_local_data).unwrap();
        fs::create_dir(&sibling_temp).unwrap();

        let fallback = tempfile::tempdir().unwrap();
        let resolved =
            resolve_windows_temp_base(Some(&app_local_data), fallback.path().to_path_buf())
                .expect("should prefer sibling Local\\Temp");
        assert_eq!(resolved, sibling_temp);
        assert!(!resolved.starts_with(&app_local_data));

        // Falls back when sibling Temp does not exist.
        fs::remove_dir(&sibling_temp).unwrap();
        let resolved_fallback =
            resolve_windows_temp_base(Some(&app_local_data), fallback.path().to_path_buf())
                .expect("should fall back to valid temp_dir");
        assert_eq!(resolved_fallback, fallback.path());

        let payload = b"fake-msi-bytes";
        let (staging_dir, msi_path) =
            stage_windows_msi(&resolved_fallback, "0.3.0", payload)
                .expect("staging MSI should succeed");
        assert!(msi_path.is_absolute());
        assert!(msi_path.starts_with(staging_dir.path()));
        assert!(
            staging_dir
                .path()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("korvexor-gateway-update-")
        );
        assert_eq!(
            msi_path.file_name().unwrap().to_string_lossy(),
            "korvexor-gateway-desktop-0.3.0.msi"
        );
        assert_eq!(fs::read(&msi_path).unwrap(), payload);

        // Dropping staging_dir without keep() removes both the MSI and staging dir.
        let staging_path = staging_dir.path().to_path_buf();
        drop(staging_dir);
        assert!(!msi_path.exists());
        assert!(!staging_path.exists());

        // Reject path-traversal version strings.
        assert!(stage_windows_msi(&resolved_fallback, "../0.3.0", payload).is_err());
    }

    #[test]
    fn single_safe_filename_validator_rejects_separators_and_traversal() {
        assert!(is_single_safe_filename("korvexor-gateway-desktop"));
        assert!(!is_single_safe_filename(""));
        assert!(!is_single_safe_filename("."));
        assert!(!is_single_safe_filename(".."));
        assert!(!is_single_safe_filename("../bin"));
        assert!(!is_single_safe_filename("MacOS/app"));
        assert!(!is_single_safe_filename(r"MacOS\app"));
        assert!(!is_single_safe_filename("/usr/bin/sh"));
    }

    #[test]
    fn verify_symlinks_within_bundle_rejects_bundle_escape_and_dangling_symlinks() {
        let staging = tempfile::tempdir().unwrap();
        let staged_app = staging.path().join("Korvexor Gateway.app");
        let contents = staged_app.join("Contents");
        let resources = contents.join("Resources");
        fs::create_dir_all(&resources).unwrap();
        let data_file = resources.join("data.txt");
        fs::write(&data_file, b"ok").unwrap();

        let sibling_other = staging.path().join("Other.app");
        fs::create_dir(&sibling_other).unwrap();
        fs::write(sibling_other.join("secret.txt"), b"outside").unwrap();

        // Helper to create a file symlink cross-platform; skips only if Windows lacks privilege.
        fn make_file_symlink(target: &Path, link: &Path) -> Result<(), std::io::Error> {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(target, link)
            }
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(target, link)
            }
        }

        // 1. Valid in-bundle relative symlink passes.
        let valid_link = contents.join("valid-link");
        let valid_target = PathBuf::from("Resources").join("data.txt");
        if let Err(err) = make_file_symlink(&valid_target, &valid_link) {
            #[cfg(windows)]
            if err.raw_os_error() == Some(1314) {
                return;
            }
            panic!("failed to create test symlink: {err}");
        }
        verify_symlinks_within_bundle(&staged_app, &staged_app)
            .expect("in-bundle relative symlink should pass");

        // 2. Symlink escaping `staged_app` into sibling `staging_root` is rejected.
        let escape_link = staged_app.join("escape");
        let escape_target = PathBuf::from("..").join("Other.app").join("secret.txt");
        make_file_symlink(&escape_target, &escape_link).expect("create escape symlink");
        assert_eq!(
            verify_symlinks_within_bundle(&staged_app, &staged_app),
            Err("更新包校验失败，已停止更新".into())
        );
        fs::remove_file(&escape_link).unwrap();

        // 3. Dangling symlink inside `staged_app` is rejected outright.
        let dangling_link = contents.join("dangling");
        let dangling_target = PathBuf::from("Resources").join("does-not-exist.txt");
        make_file_symlink(&dangling_target, &dangling_link).expect("create dangling symlink");
        assert_eq!(
            verify_symlinks_within_bundle(&staged_app, &staged_app),
            Err("更新包校验失败，已停止更新".into())
        );
    }

    #[test]
    fn tar_path_and_symlink_validators_block_traversal_and_escapes() {
        assert_eq!(
            sanitize_relative_tar_path(Path::new("./Korvexor Gateway.app/Contents/Info.plist")),
            Ok(Some(PathBuf::from(
                "Korvexor Gateway.app/Contents/Info.plist"
            )))
        );
        assert_eq!(sanitize_relative_tar_path(Path::new(".")), Ok(None));
        assert!(sanitize_relative_tar_path(Path::new("../escape")).is_err());
        assert!(sanitize_relative_tar_path(Path::new("a/../../escape")).is_err());
        assert!(sanitize_relative_tar_path(Path::new("/etc/passwd")).is_err());

        // Relative symlink staying within staging root is allowed.
        assert!(
            validate_relative_symlink_target(
                Path::new("Korvexor Gateway.app/Contents/Frameworks/Foo.framework/Current"),
                Path::new("Versions/A"),
            )
            .is_ok()
        );
        assert!(
            validate_relative_symlink_target(
                Path::new("Korvexor Gateway.app/Contents/MacOS/link"),
                Path::new("../Resources/data"),
            )
            .is_ok()
        );
        // Symlink escaping staging root or absolute symlink is rejected.
        assert!(
            validate_relative_symlink_target(
                Path::new("Korvexor Gateway.app/Contents/link"),
                Path::new("../../../etc/passwd"),
            )
            .is_err()
        );
        assert!(
            validate_relative_symlink_target(
                Path::new("Korvexor Gateway.app/link"),
                Path::new("/Applications/Other.app"),
            )
            .is_err()
        );
    }

    #[test]
    fn swap_bundle_with_backup_swaps_atomically_and_rolls_back_on_error() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Korvexor Gateway.app");
        let staged = dir.path().join("staged.app");
        fs::create_dir(&target).unwrap();
        fs::create_dir(&staged).unwrap();
        fs::write(target.join("version.txt"), "0.2.0").unwrap();
        fs::write(staged.join("version.txt"), "0.3.0").unwrap();

        swap_bundle_with_backup(&target, &staged).expect("swap should succeed");
        assert_eq!(fs::read_to_string(target.join("version.txt")).unwrap(), "0.3.0");
        assert!(!staged.exists());

        // Missing staged path triggers rollback back to existing target.
        let missing_staged = dir.path().join("does-not-exist.app");
        let err = swap_bundle_with_backup(&target, &missing_staged)
            .expect_err("swap with missing staged app must fail");
        assert_eq!(err, "无法安装桌面工具更新，请关闭其他实例后重试");
        assert_eq!(fs::read_to_string(target.join("version.txt")).unwrap(), "0.3.0");
    }

    #[test]
    fn runtime_returns_unavailable_in_debug_or_sandbox_and_accepts_non_sync_callback() {
        let runtime = UpdateRuntime::new();
        let status = runtime
            .check_update(None, "0.2.0")
            .expect("unavailable check should return Ok");
        assert_eq!(status.state, "unavailable");
        assert_eq!(status.version, "0.2.0");
        assert_eq!(status.message, UNAVAILABLE);

        let desktop = Arc::new(Mutex::new(Desktop::sandbox().unwrap()));
        let installers = InstallerJobs::new();
        let cancel = UpdateCancel::new();
        let (tx, _rx) = mpsc::channel::<UpdateProgress>();
        let mut count = 0usize;

        let err = runtime
            .install_update(
                None,
                "0.2.0",
                "0.3.0",
                &desktop,
                &installers,
                &cancel,
                |progress| {
                    count += 1;
                    let _ = tx.send(progress);
                },
            )
            .expect_err("install_update must reject unavailable builds");
        assert_eq!(err, UNAVAILABLE);
        assert_eq!(count, 0);
    }

    #[cfg(all(feature = "live", any(windows, target_os = "macos")))]
    mod minisign_tests {
        use super::*;

        // Deterministic Ed25519 minisign test vectors (prehashed mode `ED` + legacy `Ed`).
        const PAYLOAD: &[u8] = b"korvexor-gateway-desktop-0.3.0-test-payload";
        const PUB_A_LINE: &str = "RWQBAgMEBQYHCNBKsjJ0K7SrOhNovUYV5ObQIkq3GgFrr4UgozLJd4c3";
        const PUB_A_BOX: &str = "untrusted comment: minisign public key 0807060504030201\nRWQBAgMEBQYHCNBKsjJ0K7SrOhNovUYV5ObQIkq3GgFrr4UgozLJd4c3\n";
        const PUB_A_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgMDgwNzA2MDUwNDAzMDIwMQpSV1FCQWdNRUJRWUhDTkJLc2pKMEs3U3JPaE5vdlVZVjVPYlFJa3EzR2dGcnI0VWdvekxKZDRjMwo=";
        const PUB_B_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgMTgxNzE2MTUxNDEzMTIxMQpSV1FSRWhNVUZSWVhHS0NhcGZSNloxbUFML2xWK053dEtoU2x5WjBqdnBmNFpCSi8rVGcwVmFUdwo=";

        const SIG_VALID_BOX: &str = "untrusted comment: signature from minisign secret key\nRUQBAgMEBQYHCKgrpMz6hHHE51DsyCl969L1xyIegz68BP11UqaTR3hOdR+05OUHDID308+TNb7DQwxUsTTsvHYx5kziJLxsXw0=\ntrusted comment: timestamp:1700000000\tfile:korvexor-gateway-desktop-0.3.0-windows-x64.msi\tversion:0.3.0\nJIpe8cuMr7isyTwtXHY8Twrk4XQALImve6E0lMa+s2eCOE8xgsiB4Y5NOUrxBNl+4O6o1PHvKM3rhzxO8SyLAg==\n";
        const SIG_VALID_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRQkFnTUVCUVlIQ0tncnBNejZoSEhFNTFEc3lDbDk2OUwxeHlJZWd6NjhCUDExVXFhVFIzaE9kUiswNU9VSERJRDMwOCtUTmI3RFF3eFVzVFRzdkhZeDVremlKTHhzWHcwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzAwMDAwMDAwCWZpbGU6a29ydmV4b3ItZ2F0ZXdheS1kZXNrdG9wLTAuMy4wLXdpbmRvd3MteDY0Lm1zaQl2ZXJzaW9uOjAuMy4wCkpJcGU4Y3VNcjdpc3lUd3RYSFk4VHdyazRYUUFMSW12ZTZFMGxNYStzMmVDT0U4eGdzaUI0WTVOT1VyeEJObCs0TzZvMVBIdktNM3JoenhPOFN5TEFnPT0K";
        const SIG_WRONG_VER_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRQkFnTUVCUVlIQ0tncnBNejZoSEhFNTFEc3lDbDk2OUwxeHlJZWd6NjhCUDExVXFhVFIzaE9kUiswNU9VSERJRDMwOCtUTmI3RFF3eFVzVFRzdkhZeDVremlKTHhzWHcwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzAwMDAwMDAwCWZpbGU6a29ydmV4b3ItZ2F0ZXdheS1kZXNrdG9wLTAuMi45LXdpbmRvd3MteDY0Lm1zaQl2ZXJzaW9uOjAuMi45ClEwUDk5Rjk4K3FoMEgyT2U5V0dNQVFVRm5ZOVlhWkxkbXdCVVFFMVc1eEVPbitaWVlmOWo4aEV4c3d5ZTlsMWU3LzQvRldCZWJjekM3Ui8vaTZLNkFRPT0K";
        const SIG_NO_VER_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRQkFnTUVCUVlIQ0tncnBNejZoSEhFNTFEc3lDbDk2OUwxeHlJZWd6NjhCUDExVXFhVFIzaE9kUiswNU9VSERJRDMwOCtUTmI3RFF3eFVzVFRzdkhZeDVremlKTHhzWHcwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzAwMDAwMDAwCWZpbGU6a29ydmV4b3ItZ2F0ZXdheS1kZXNrdG9wLTAuMy4wLXdpbmRvd3MteDY0Lm1zaQprUGZnTHR1VFZZcW16SnloTVZZWm5jQjJHOTFycGJ3S1J2YitZWW9pRnE4TmtQWU1CNkttaGp1cWhDUUthT1Y5S3Y5YlZ4amRlei80NCtVOGxBSXRCQT09Cg==";
        const SIG_LEGACY_TAURI: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUldRQkFnTUVCUVlIQ0cxV3UvMlI1OVNDTkltNHkxRnh0NE1yem15WHdkME5Qa29PbTFOaUxEeFVIZXVRbHd0Slptc3NjWmtRVTdKZTFYS0YyTHl6VVFXT3JwRTNBdmpVYVFnPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzAwMDAwMDAwCWZpbGU6a29ydmV4b3ItZ2F0ZXdheS1kZXNrdG9wLTAuMy4wLXdpbmRvd3MteDY0Lm1zaQl2ZXJzaW9uOjAuMy4wCkhTUDdpdzFVWnVMNlFHaTJHSlFhR3YyNWRjam9ybFp5bTlIeGxKZVlJMTdxVTg3ZFd4U3JEQmVRQVNERjUzRXpnRjdnMjNCdWwzUHhWU2NqUG95b0FBPT0K";

        #[test]
        fn verify_update_signature_accepts_tauri_and_raw_minisign_formats() {
            for pubkey in [PUB_A_TAURI, PUB_A_BOX, PUB_A_LINE] {
                for sig in [SIG_VALID_TAURI, SIG_VALID_BOX] {
                    verify_update_signature(pubkey, PAYLOAD, sig, "0.3.0")
                        .expect("valid signature and version must verify");
                }
            }
        }

        #[test]
        fn verify_update_signature_rejects_tampering_version_mismatch_missing_version_and_wrong_key()
        {
            let mut tampered = PAYLOAD.to_vec();
            tampered[0] ^= 0x01;
            assert_eq!(
                verify_update_signature(PUB_A_TAURI, &tampered, SIG_VALID_TAURI, "0.3.0"),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(PUB_A_TAURI, PAYLOAD, SIG_WRONG_VER_TAURI, "0.3.0"),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(PUB_A_TAURI, PAYLOAD, SIG_NO_VER_TAURI, "0.3.0"),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(PUB_B_TAURI, PAYLOAD, SIG_VALID_TAURI, "0.3.0"),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            // Legacy non-prehashed signatures are rejected when allow_legacy = false.
            assert_eq!(
                verify_update_signature(PUB_A_TAURI, PAYLOAD, SIG_LEGACY_TAURI, "0.3.0"),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );
        }

        #[test]
        fn update_channel_validates_endpoint_and_pubkey() {
            assert!(UpdateChannel::from_compiled().is_none());

            let channel = UpdateChannel::from_parts(
                "https://api.korvexor.cn/v1/desktop-updates/latest.json",
                PUB_A_TAURI,
            )
            .expect("valid endpoint and pubkey should build UpdateChannel");
            assert_eq!(
                channel.endpoint().as_str(),
                "https://api.korvexor.cn/v1/desktop-updates/latest.json"
            );
            channel
                .verify_update_signature(PAYLOAD, SIG_VALID_TAURI, "0.3.0")
                .expect("channel should verify valid update signature");

            assert!(
                UpdateChannel::from_parts(
                    "http://api.korvexor.cn/v1/desktop-updates/latest.json",
                    PUB_A_TAURI,
                )
                .is_none()
            );
            assert!(
                UpdateChannel::from_parts(
                    "https://api.korvexor.cn/v1/desktop-updates/latest.json",
                    "not-a-valid-pubkey",
                )
                .is_none()
            );
        }
    }
}
