use crate::configuration::atomic_write;
use crate::desktop::Desktop;
use crate::desktop::installer_jobs::InstallerJobs;
#[cfg(any(
    windows,
    all(feature = "live", target_os = "macos", not(debug_assertions))
))]
use crate::desktop::paths;
use crate::desktop::update_policy;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use crate::installers::transfer::{CANCELLED_ERROR, sleep_interruptible};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use minisign_verify::{PublicKey, Signature};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use reqwest::blocking::Client as HttpClient;
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use reqwest::header::{ACCEPT, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use std::io::ErrorKind;
#[cfg(any(test, all(feature = "live", target_os = "macos", not(debug_assertions))))]
use std::path::Component;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;

include!(concat!(env!("OUT_DIR"), "/update_channel.rs"));

pub const UNAVAILABLE: &str = "此版本或安装方式暂未启用在线更新";

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
const STREAM_READ_BUFFER_BYTES: usize = 64 * 1024;
const READY_METADATA_FILE: &str = "ready.json";
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const IO_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
const TCP_KEEPALIVE: Duration = Duration::from_secs(30);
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
    pub sha256: Option<String>,
    pub size: Option<u64>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedUpdate {
    pub version: String,
    pub filename: String,
    pub staged_path: PathBuf,
    pub sha256: String,
    pub signature: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub downloaded_at_unix: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    Unavailable(String),
    UpToDate {
        checked_at_unix: u64,
    },
    Available {
        update: PendingUpdate,
        checked_at_unix: u64,
    },
    AlreadyReady {
        staged: StagedUpdate,
        checked_at_unix: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateUiState {
    Unavailable {
        reason: String,
    },
    Idle {
        last_checked_unix: u64,
    },
    Checking {
        manual: bool,
    },
    UpToDate {
        checked_at_unix: u64,
    },
    Available {
        update: PendingUpdate,
    },
    Downloading {
        version: String,
        downloaded: u64,
        total: Option<u64>,
        notes: Option<String>,
    },
    ReadyToInstall {
        staged: StagedUpdate,
    },
    Installing {
        version: String,
    },
    Error {
        message: String,
        retryable: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsHandoff {
    pub msi_path: PathBuf,
    pub staging_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    pub executable: PathBuf,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    WindowsInstallerLaunched,
    WindowsInstallerHandoff(WindowsHandoff),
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

/// Extract the signed filename token (`file:<filename>`) from a minisign trusted comment.
///
/// Splits strictly on `'\t'` and rejects empty or duplicate `file:` tokens so signed artifacts
/// for another architecture or platform cannot be substituted.
pub fn extract_signed_file(trusted_comment: &str) -> Option<&str> {
    let mut found = None;
    for token in trusted_comment.split('\t') {
        if let Some(file) = token.strip_prefix("file:") {
            if file.is_empty() || found.is_some() {
                return None;
            }
            found = Some(file);
        }
    }
    found
}

pub fn expected_artifact_filename(version: &str, os: &str, arch: &str) -> Option<String> {
    let suffix = update_policy::platform_artifact(os, arch)?;
    Some(format!("korvexor-gateway-desktop-{version}-{suffix}"))
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    pub_date: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    platforms: BTreeMap<String, ManifestPlatform>,
}

#[derive(Deserialize)]
struct ManifestPlatform {
    url: String,
    signature: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

fn is_valid_sha256_hex(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_safe_version_dir_name(version: &str) -> bool {
    !version.is_empty()
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
        && !version.contains("..")
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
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

    let sha256 = match entry.sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(hex) if is_valid_sha256_hex(hex) => Some(hex.to_ascii_lowercase()),
        Some(_) => return Err("更新清单中的安装包地址或签名无效".into()),
        None => None,
    };
    if let Some(size) = entry.size
        && (size == 0 || size > MAX_UPDATE_BYTES)
    {
        return Err("更新清单中的安装包地址或签名无效".into());
    }
    let notes = manifest
        .notes
        .as_deref()
        .map(|raw| {
            raw.chars()
                .filter(|&c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                .take(4096)
                .collect::<String>()
        })
        .map(|cleaned| cleaned.trim().to_owned())
        .filter(|s| !s.is_empty());
    let pub_date = manifest
        .pub_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    Ok(Some(PendingUpdate {
        version: manifest.version,
        download_url,
        signature: signature.to_owned(),
        sha256,
        size: entry.size,
        notes,
        pub_date,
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
        expected_file: &str,
    ) -> Result<(), String> {
        verify_signature_with_key(
            &self.pubkey,
            payload,
            signature_raw,
            expected_version,
            expected_file,
        )
    }

    pub fn verify_bytes_signature(
        &self,
        payload: &[u8],
        signature_raw: &str,
        expected_version: &str,
        expected_file: &str,
        expected_sha256: Option<&str>,
    ) -> Result<(String, u64), String> {
        verify_bytes_with_key(
            &self.pubkey,
            payload,
            signature_raw,
            expected_version,
            expected_file,
            expected_sha256,
        )
    }

    pub fn verify_file_signature(
        &self,
        path: &Path,
        signature_raw: &str,
        expected_version: &str,
        expected_file: &str,
        expected_sha256: Option<&str>,
    ) -> Result<(String, u64), String> {
        verify_file_streaming_with_key(
            &self.pubkey,
            path,
            signature_raw,
            expected_version,
            expected_file,
            expected_sha256,
        )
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
fn verify_trusted_comment(
    signature: &Signature,
    expected_version: &str,
    expected_file: &str,
) -> Result<(), String> {
    let comment = signature.trusted_comment();
    let signed_version = extract_signed_version(comment).ok_or(SIGNATURE_VERIFY_ERROR)?;
    if signed_version != expected_version {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    let signed_file = extract_signed_file(comment).ok_or(SIGNATURE_VERIFY_ERROR)?;
    if signed_file != expected_file {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    Ok(())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn verify_signature_with_key(
    pubkey: &PublicKey,
    payload: &[u8],
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
) -> Result<(), String> {
    let signature = parse_signature(signature_raw)?;
    pubkey
        .verify(payload, &signature, false)
        .map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    verify_trusted_comment(&signature, expected_version, expected_file)
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn verify_bytes_with_key(
    pubkey: &PublicKey,
    payload: &[u8],
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
    expected_sha256: Option<&str>,
) -> Result<(String, u64), String> {
    let len = payload.len() as u64;
    if len == 0 {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    if len > MAX_UPDATE_BYTES {
        return Err("更新包长度超出安全上限".into());
    }
    verify_signature_with_key(
        pubkey,
        payload,
        signature_raw,
        expected_version,
        expected_file,
    )?;
    let digest = format_hex_lower(&Sha256::digest(payload));
    if let Some(expected) = expected_sha256
        && digest != expected.trim().to_ascii_lowercase()
    {
        return Err("更新包 SHA-256 校验失败，已停止更新".into());
    }
    Ok((digest, len))
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn verify_update_signature(
    pubkey_raw: &str,
    payload: &[u8],
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
) -> Result<(), String> {
    let pubkey = parse_public_key(pubkey_raw)?;
    verify_signature_with_key(&pubkey, payload, signature_raw, expected_version, expected_file)
}

fn format_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn compute_file_sha256_streaming(path: &Path) -> Result<(String, u64), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "更新包校验失败，已停止更新")?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }
    let mut file = fs::File::open(path).map_err(|_| "更新包校验失败，已停止更新")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_READ_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total = total
                    .checked_add(n as u64)
                    .ok_or("更新包长度超出安全上限")?;
                if total > MAX_UPDATE_BYTES {
                    return Err("更新包长度超出安全上限".into());
                }
                hasher.update(&buf[..n]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("更新包校验失败，已停止更新".into()),
        }
    }
    if total == 0 {
        return Err("更新包校验失败，已停止更新".into());
    }
    let digest = format_hex_lower(&hasher.finalize());
    Ok((digest, total))
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn verify_reader_streaming_with_key<R: Read, W: io::Write>(
    pubkey: &PublicKey,
    mut reader: R,
    mut sink: Option<&mut W>,
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
    expected_sha256: Option<&str>,
) -> Result<(String, u64), String> {
    let signature = parse_signature(signature_raw)?;
    verify_trusted_comment(&signature, expected_version, expected_file)?;
    let mut verifier = pubkey
        .verify_stream(&signature)
        .map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_READ_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total = total
                    .checked_add(n as u64)
                    .ok_or("更新包长度超出安全上限")?;
                if total > MAX_UPDATE_BYTES {
                    return Err("更新包长度超出安全上限".into());
                }
                hasher.update(&buf[..n]);
                verifier.update(&buf[..n]);
                if let Some(writer) = sink.as_deref_mut() {
                    writer
                        .write_all(&buf[..n])
                        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试".to_string())?;
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(SIGNATURE_VERIFY_ERROR.into()),
        }
    }
    if total == 0 {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    verifier.finalize().map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    let digest = format_hex_lower(&hasher.finalize());
    if let Some(expected) = expected_sha256
        && digest != expected.trim().to_ascii_lowercase()
    {
        return Err("更新包 SHA-256 校验失败，已停止更新".into());
    }
    Ok((digest, total))
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn verify_file_streaming_with_key(
    pubkey: &PublicKey,
    path: &Path,
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
    expected_sha256: Option<&str>,
) -> Result<(String, u64), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(SIGNATURE_VERIFY_ERROR.into());
    }
    let file = fs::File::open(path).map_err(|_| SIGNATURE_VERIFY_ERROR)?;
    verify_reader_streaming_with_key::<_, io::Sink>(
        pubkey,
        file,
        None,
        signature_raw,
        expected_version,
        expected_file,
        expected_sha256,
    )
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn verify_update_file_signature(
    pubkey_raw: &str,
    path: &Path,
    signature_raw: &str,
    expected_version: &str,
    expected_file: &str,
    expected_sha256: Option<&str>,
) -> Result<(String, u64), String> {
    let pubkey = parse_public_key(pubkey_raw)?;
    verify_file_streaming_with_key(
        &pubkey,
        path,
        signature_raw,
        expected_version,
        expected_file,
        expected_sha256,
    )
}

/// Normalizes a Windows `Internet Settings\ProxyServer` string (single endpoint or
/// semicolon-separated protocol map like `http=127.0.0.1:8080;https=127.0.0.1:7890`)
/// into an HTTP/HTTPS proxy URL suitable for `reqwest::Proxy::https`.
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let chosen = if trimmed.contains('=') {
        let mut https_entry = None;
        let mut http_entry = None;
        for pair in trimmed.split(';') {
            let pair = pair.trim();
            let Some((scheme, target)) = pair.split_once('=') else {
                continue;
            };
            let target = target.trim();
            if target.is_empty() {
                continue;
            }
            match scheme.trim().to_ascii_lowercase().as_str() {
                "https" => https_entry = Some(target),
                "http" => http_entry = Some(target),
                _ => {}
            }
        }
        https_entry.or(http_entry)?
    } else {
        trimmed
    };
    normalize_proxy_url(chosen)
}

fn normalize_proxy_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = Url::parse(&candidate).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.has_host() => Some(parsed.to_string()),
        _ => None,
    }
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn detect_system_https_proxy() -> Option<String> {
    for var in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(val) = std::env::var(var)
            && let Some(normalized) = normalize_proxy_url(&val)
        {
            return Some(normalized);
        }
    }

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let internet = hkcu
            .open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                KEY_READ,
            )
            .ok()?;
        let enabled: u32 = internet.get_value("ProxyEnable").unwrap_or(0);
        if enabled != 1 {
            return None;
        }
        let server: String = internet.get_value("ProxyServer").ok()?;
        parse_windows_proxy_server(&server)
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let output = Command::new("/usr/sbin/scutil").arg("--proxy").output().ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut enabled = false;
        let mut host: Option<String> = None;
        let mut port: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                let v = v.trim();
                match k {
                    "HTTPSEnable" => enabled = v == "1",
                    "HTTPSProxy" if !v.is_empty() => host = Some(v.to_owned()),
                    "HTTPSPort" if !v.is_empty() => port = Some(v.to_owned()),
                    _ => {}
                }
            }
        }
        if enabled
            && let (Some(h), Some(p)) = (host, port)
        {
            return normalize_proxy_url(&format!("{h}:{p}"));
        }
        return None;
    }
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn http_client_with_proxy(
    timeout: Duration,
    proxy_url: Option<&str>,
    error_message: &'static str,
) -> Result<HttpClient, String> {
    let mut builder = HttpClient::builder()
        .https_only(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        .tcp_keepalive(TCP_KEEPALIVE)
        .redirect(reqwest::redirect::Policy::none());
    match proxy_url {
        Some(raw) => {
            let proxy = reqwest::Proxy::https(raw).map_err(|_| error_message.to_string())?;
            builder = builder.proxy(proxy);
        }
        None => {
            builder = builder.no_proxy();
        }
    }
    builder.build().map_err(|_| error_message.into())
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn http_client(timeout: Duration, error_message: &'static str) -> Result<HttpClient, String> {
    http_client_with_proxy(timeout, None, error_message)
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn fetch_manifest(
    channel: &UpdateChannel,
    current_version: &str,
) -> Result<Option<PendingUpdate>, String> {
    let direct_client = http_client_with_proxy(MANIFEST_TIMEOUT, None, "无法初始化桌面工具更新")?;
    let mut deadline = Instant::now() + MANIFEST_TIMEOUT;
    let mut response = match direct_client
        .get(channel.endpoint.clone())
        .header(ACCEPT, "application/json")
        .send()
    {
        Ok(resp) => resp,
        Err(_) => {
            if let Some(proxy) = detect_system_https_proxy()
                && let Ok(proxy_client) =
                    http_client_with_proxy(MANIFEST_TIMEOUT, Some(&proxy), "无法初始化桌面工具更新")
            {
                let resp = proxy_client
                    .get(channel.endpoint.clone())
                    .header(ACCEPT, "application/json")
                    .send()
                    .map_err(|_| "无法检查桌面工具更新，请检查网络或代理设置后重试")?;
                // Reset body-read deadline after fallback succeeds so a slow direct timeout
                // does not immediately abort reading the proxied manifest body.
                deadline = Instant::now() + MANIFEST_TIMEOUT;
                resp
            } else {
                return Err("无法检查桌面工具更新，请检查网络或代理设置后重试".into());
            }
        }
    };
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

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PartMeta {
    url: String,
    etag: Option<String>,
    total: Option<u64>,
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn load_part_meta(meta_path: &Path, expected_url: &str) -> Option<PartMeta> {
    let meta = fs::symlink_metadata(meta_path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let raw = fs::read_to_string(meta_path).ok()?;
    let parsed: PartMeta = serde_json::from_str(&raw).ok()?;
    (parsed.url == expected_url).then_some(parsed)
}

#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
fn save_part_meta(meta_path: &Path, meta: &PartMeta) {
    if let Ok(encoded) = serde_json::to_vec(meta) {
        let _ = atomic_write(meta_path, &encoded);
    }
}

/// Streams an update artifact directly to `part_path` in 64KB chunks with HTTP `Range`/`If-Range`
/// resume across transient failures and restarts, capped at `MAX_UPDATE_BYTES`, with Direct-first
/// -> System-Proxy fallback.
#[cfg(all(feature = "live", any(windows, target_os = "macos")))]
pub fn download_to_disk_resumable<F>(
    url: &Url,
    part_path: &Path,
    meta_path: &Path,
    cancel: &UpdateCancel,
    mut on_progress: F,
) -> Result<u64, String>
where
    F: FnMut(UpdateProgress),
{
    use std::io::{Seek, SeekFrom, Write};

    let mut use_proxy: Option<String> = None;
    let mut client = http_client_with_proxy(IO_TIMEOUT, None, "无法建立安全更新连接")?;
    let cancel_flag = cancel.flag();
    let deadline = Instant::now() + MAX_UPDATE_DURATION;

    if let Ok(meta) = fs::symlink_metadata(part_path)
        && (meta.is_dir() || meta.file_type().is_symlink())
    {
        return Err("更新缓存文件路径异常".into());
    }

    let (mut file, mut downloaded, mut expected_total, mut etag) =
        if let Some(prev) = load_part_meta(meta_path, url.as_str())
            && let Ok(existing) = fs::OpenOptions::new().read(true).write(true).open(part_path)
            && let Ok(len) = existing.metadata().map(|m| m.len())
            && len <= MAX_UPDATE_BYTES
            && prev.total.is_none_or(|t| len <= t)
        {
            let mut f = existing;
            f.seek(SeekFrom::End(0))
                .map_err(|_| "无法读取更新缓存文件".to_string())?;
            (f, len, prev.total, prev.etag)
        } else {
            let _ = fs::remove_file(part_path);
            let _ = fs::remove_file(meta_path);
            let f = fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .read(true)
                .write(true)
                .open(part_path)
                .map_err(|_| "无法创建更新缓存文件".to_string())?;
            (f, 0u64, None, None)
        };

    let mut consecutive_failures = 0usize;
    let mut full_restarts = 0usize;
    let mut last_report = Instant::now();
    let mut read_buf = vec![0u8; DOWNLOAD_READ_BUFFER_BYTES];

    on_progress(UpdateProgress {
        phase: "downloading",
        downloaded,
        total: expected_total,
    });

    if let Some(total) = expected_total
        && downloaded == total
        && total > 0
    {
        file.sync_all()
            .map_err(|_| "无法保存更新缓存文件".to_string())?;
        return Ok(downloaded);
    }

    loop {
        if cancel.is_cancelled() {
            return Err(CANCELLED_ERROR.into());
        }
        if Instant::now() >= deadline {
            return Err("下载桌面工具更新超时，请稍后重试".into());
        }

        let offset = downloaded;
        let build_req = |http: &HttpClient| {
            let mut req = http
                .get(url.clone())
                .header(ACCEPT, "application/octet-stream")
                .header("Accept-Encoding", "identity");
            if offset > 0 {
                req = req.header(RANGE, format!("bytes={offset}-"));
                if let Some(tag) = &etag {
                    req = req.header(IF_RANGE, tag);
                }
            }
            req
        };

        let mut response = match build_req(&client).send() {
            Ok(response) => response,
            Err(_) => {
                // Direct-first -> System-Proxy fallback on initial transport failure.
                if use_proxy.is_none()
                    && let Some(proxy) = detect_system_https_proxy()
                    && let Ok(proxy_client) =
                        http_client_with_proxy(IO_TIMEOUT, Some(&proxy), "无法建立安全更新连接")
                {
                    use_proxy = Some(proxy);
                    client = proxy_client;
                    if let Ok(resp) = build_req(&client).send() {
                        resp
                    } else {
                        consecutive_failures += 1;
                        if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                            return Err("无法下载桌面工具更新包，请检查网络或代理设置后重试".into());
                        }
                        let delay = Duration::from_secs(
                            BACKOFF_SECONDS
                                [(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                        );
                        sleep_interruptible(delay, &cancel_flag)?;
                        continue;
                    }
                } else {
                    consecutive_failures += 1;
                    if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                        return Err("无法下载桌面工具更新包，请检查网络或代理设置后重试".into());
                    }
                    let delay = Duration::from_secs(
                        BACKOFF_SECONDS
                            [(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                    );
                    sleep_interruptible(delay, &cancel_flag)?;
                    continue;
                }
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
                save_part_meta(
                    meta_path,
                    &PartMeta {
                        url: url.to_string(),
                        etag: etag.clone(),
                        total: expected_total,
                    },
                );
            }
            update_policy::UpdateRangePlan::RestartFromZero { total } => {
                full_restarts += 1;
                if full_restarts > MAX_FULL_RESTARTS {
                    return Err("更新包下载多次重置，请稍后重试".into());
                }
                file.set_len(0)
                    .and_then(|_| file.seek(SeekFrom::Start(0)))
                    .map_err(|_| "无法重置更新缓存文件".to_string())?;
                downloaded = 0;
                expected_total = total;
                etag = response_etag;
                save_part_meta(
                    meta_path,
                    &PartMeta {
                        url: url.to_string(),
                        etag: etag.clone(),
                        total: expected_total,
                    },
                );
            }
        }

        let mut made_progress = false;
        let mut stream_failed = false;
        loop {
            if cancel.is_cancelled() {
                let _ = file.flush();
                return Err(CANCELLED_ERROR.into());
            }
            if Instant::now() >= deadline {
                return Err("下载桌面工具更新超时，请稍后重试".into());
            }
            match response.read(&mut read_buf) {
                Ok(0) => break,
                Ok(count) => {
                    let next_len = downloaded
                        .checked_add(count as u64)
                        .ok_or("更新包长度超出安全上限")?;
                    if next_len > MAX_UPDATE_BYTES {
                        return Err("更新包长度超出安全上限".into());
                    }
                    if expected_total.is_some_and(|total| next_len > total) {
                        return Err("更新包长度与清单响应不一致".into());
                    }
                    file.write_all(&read_buf[..count])
                        .map_err(|_| "写入更新缓存文件失败，请检查磁盘空间".to_string())?;
                    downloaded = next_len;
                    made_progress = true;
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

        if !stream_failed
            && expected_total.is_none_or(|total| downloaded == total)
            && downloaded > 0
        {
            file.sync_all()
                .map_err(|_| "无法保存更新缓存文件".to_string())?;
            return Ok(downloaded);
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

pub fn hydrate_staged_update_in_dir<V>(
    staging_root: &Path,
    current_version: &str,
    mut verify_file: V,
) -> Option<StagedUpdate>
where
    V: FnMut(&StagedUpdate) -> Result<(), String>,
{
    let Ok(entries) = fs::read_dir(staging_root) else {
        return None;
    };
    let mut best: Option<(String, PathBuf, StagedUpdate)> = None;
    let mut to_remove: Vec<PathBuf> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Some(dir_name) = entry.file_name().to_str().map(str::to_owned) else {
            to_remove.push(path);
            continue;
        };
        if !is_safe_version_dir_name(&dir_name) {
            to_remove.push(path);
            continue;
        }
        match compare_semver(&dir_name, current_version) {
            Ok(ord) if ord.is_gt() => {}
            _ => {
                // Already installed this version (or older / invalid) — clean up stale staging dir.
                to_remove.push(path);
                continue;
            }
        }

        let ready_path = path.join(READY_METADATA_FILE);
        let Ok(ready_meta) = fs::symlink_metadata(&ready_path) else {
            // Incomplete `.part` download for a newer version — leave intact for resume.
            continue;
        };
        if !ready_meta.is_file() || ready_meta.file_type().is_symlink() {
            to_remove.push(path);
            continue;
        }
        let Ok(raw) = fs::read_to_string(&ready_path) else {
            to_remove.push(path);
            continue;
        };
        let Ok(mut staged) = serde_json::from_str::<StagedUpdate>(&raw) else {
            to_remove.push(path);
            continue;
        };
        if staged.version != dir_name
            || staged.filename.is_empty()
            || staged.filename.contains('/')
            || staged.filename.contains('\\')
            || !is_valid_sha256_hex(&staged.sha256)
        {
            to_remove.push(path);
            continue;
        }
        let expected_file = path.join(&staged.filename);
        staged.staged_path = expected_file.clone();
        let Ok(file_meta) = fs::symlink_metadata(&expected_file) else {
            to_remove.push(path);
            continue;
        };
        if !file_meta.is_file() || file_meta.file_type().is_symlink() {
            to_remove.push(path);
            continue;
        }
        if verify_file(&staged).is_err() {
            to_remove.push(path);
            continue;
        }

        let is_newer = match &best {
            None => true,
            Some((best_ver, _, _)) => {
                compare_semver(&staged.version, best_ver).is_ok_and(|o| o.is_gt())
            }
        };
        if is_newer {
            if let Some((_, old_dir, _)) = best.replace((staged.version.clone(), path, staged)) {
                to_remove.push(old_dir);
            }
        } else {
            to_remove.push(path);
        }
    }

    for stale in to_remove {
        let _ = fs::remove_dir_all(stale);
    }

    best.map(|(_, _, staged)| staged)
}

pub fn promote_verified_part(
    version_dir: &Path,
    part_path: &Path,
    meta_path: &Path,
    filename: &str,
    update: &PendingUpdate,
    sha256: String,
    size_bytes: u64,
) -> Result<StagedUpdate, String> {
    let final_path = version_dir.join(filename);
    if fs::symlink_metadata(&final_path).is_ok() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(part_path, &final_path).map_err(|_| "无法保存已校验的更新包".to_string())?;
    let _ = fs::remove_file(meta_path);

    let staged = StagedUpdate {
        version: update.version.clone(),
        filename: filename.to_owned(),
        staged_path: final_path,
        sha256,
        signature: update.signature.clone(),
        size_bytes,
        notes: update.notes.clone(),
        pub_date: update.pub_date.clone(),
        downloaded_at_unix: unix_now_secs(),
    };
    let encoded = serde_json::to_vec_pretty(&staged)
        .map_err(|_| "无法写入更新缓存元数据".to_string())?;
    atomic_write(&version_dir.join(READY_METADATA_FILE), &encoded)?;
    Ok(staged)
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

    let dir = paths::logs_dir().ok()?.join("install");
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

#[cfg(any(test, all(feature = "live", windows, not(debug_assertions))))]
#[cfg(all(feature = "live", windows))]
fn verify_and_stage_windows_msi_from_handle(
    pubkey: &PublicKey,
    base_temp_dir: &Path,
    version: &str,
    expected_file: &str,
    signature_raw: &str,
    expected_sha256: &str,
    source_path: &Path,
) -> Result<(tempfile::TempDir, PathBuf, String), String> {
    use std::os::windows::fs::OpenOptionsExt;

    if !is_safe_version_dir_name(version) || !is_valid_sha256_hex(expected_sha256) {
        return Err("更新包校验失败，已停止更新".into());
    }
    if !is_real_absolute_dir(base_temp_dir) {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }
    let src_meta = fs::symlink_metadata(source_path)
        .map_err(|_| "更新包校验失败，已停止更新".to_string())?;
    if !src_meta.is_file() || src_meta.file_type().is_symlink() {
        return Err("更新包校验失败，已停止更新".into());
    }

    // Open the staged MSI once with FILE_SHARE_READ only so no concurrent process can
    // write/rename it while we simultaneously verify Ed25519 + SHA-256 and stage a copy.
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(source_path)
        .map_err(|_| "更新包校验失败，已停止更新".to_string())?;

    let staging_dir = tempfile::Builder::new()
        .prefix("korvexor-gateway-update-")
        .tempdir_in(base_temp_dir)
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;
    let mut staged = tempfile::NamedTempFile::new_in(staging_dir.path())
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试")?;

    let (digest, _) = verify_reader_streaming_with_key(
        pubkey,
        reader,
        Some(staged.as_file_mut()),
        signature_raw,
        version,
        expected_file,
        Some(expected_sha256),
    )?;
    staged
        .as_file()
        .sync_all()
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
    Ok((staging_dir, target, digest))
}

#[cfg(windows)]
const WINDOWS_HANDOFF_SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$parentPid = 0
[void][int]::TryParse($env:KORVEXOR_UPDATE_PARENT_PID, [ref]$parentPid)
if ($parentPid -gt 0) {
    Wait-Process -Id $parentPid -Timeout 15 -ErrorAction SilentlyContinue
}
$msi = $env:KORVEXOR_UPDATE_MSI
$expectedSha = $env:KORVEXOR_UPDATE_SHA256
$stageDir = $env:KORVEXOR_UPDATE_STAGE_DIR
$logPath = $env:KORVEXOR_UPDATE_LOG
$exePath = $env:KORVEXOR_UPDATE_EXE
$systemDir = [Environment]::GetFolderPath('System')
$msiexec = Join-Path $systemDir 'msiexec.exe'
$exitCode = 1603
$msiStream = $null
try {
    if ([string]::IsNullOrWhiteSpace($msi) -or [string]::IsNullOrWhiteSpace($expectedSha) -or ($expectedSha -notmatch '^[0-9a-fA-F]{64}$')) {
        throw 'Invalid update handoff parameters'
    }
    # Hold FileShare.Read lock across SHA-256 verification and msiexec execution so no
    # medium-integrity process can modify or rename the MSI before elevation reads it.
    $msiStream = [IO.FileStream]::new($msi, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $hashBytes = $sha.ComputeHash($msiStream)
        $actualSha = ([BitConverter]::ToString($hashBytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
    if ($actualSha -ne $expectedSha.ToLowerInvariant()) {
        throw 'Update MSI SHA-256 verification failed'
    }
    $args = @('/i', ('"' + $msi + '"'), '/passive', 'REBOOT=ReallySuppress')
    if ($logPath) {
        $args += @('/L*V!', ('"' + $logPath + '"'))
    }
    $proc = Start-Process -FilePath $msiexec -ArgumentList $args -PassThru -Wait -ErrorAction Stop
    if ($null -ne $proc) {
        $exitCode = $proc.ExitCode
    }
} catch {
    if ($exitCode -eq 1603 -and ($_.Exception.NativeErrorCode -eq 1223 -or ($_.Exception.InnerException -and $_.Exception.InnerException.NativeErrorCode -eq 1223) -or $_.Exception.Message -eq 'The operation was canceled by the user')) {
        $exitCode = 1223
    }
} finally {
    if ($null -ne $msiStream) {
        $msiStream.Dispose()
    }
}
if ($stageDir -and (Test-Path -LiteralPath $stageDir)) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
}
if (($exitCode -in @(0, 3010, 1602, 1223)) -and $exePath) {
    $launchExe = $exePath
    if (!(Test-Path -LiteralPath $launchExe -PathType Leaf)) {
        $parentDir = Split-Path -Parent $exePath
        if ($parentDir) {
            $renamedExe = Join-Path $parentDir 'korvexor-gateway.exe'
            if (Test-Path -LiteralPath $renamedExe -PathType Leaf) {
                $launchExe = $renamedExe
            }
        }
    }
    if (Test-Path -LiteralPath $launchExe -PathType Leaf) {
        Start-Process -FilePath $launchExe -WorkingDirectory (Split-Path -Parent $launchExe)
    }
}
"#;

#[cfg(windows)]
const WINDOWS_HANDOFF_CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const WINDOWS_HANDOFF_CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const WINDOWS_HANDOFF_CREATION_FLAGS: u32 =
    WINDOWS_HANDOFF_CREATE_NO_WINDOW | WINDOWS_HANDOFF_CREATE_NEW_PROCESS_GROUP;

/// Spawns a background, non-elevated Windows helper that waits for this process to exit,
/// locks the staged MSI with `FileShare.Read`, verifies its SHA-256 on the locked stream,
/// runs `msiexec /i <staged_msi> /passive REBOOT=ReallySuppress` while keeping the handle locked,
/// cleans up the temp staging dir, and relaunches `korvexor-gateway.exe` on success
/// (`0`/`3010`) or UAC cancel (`1602`/`1223`).
#[cfg(windows)]
pub fn launch_windows_installer_handoff(handoff: &WindowsHandoff) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    if !is_valid_sha256_hex(&handoff.sha256) {
        return Err("更新包校验失败，已停止更新".into());
    }
    let system_root_path = paths::system_windows_dir()
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试".to_string())?;
    let powershell = system_root_path.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = std::process::Command::new(powershell);
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            WINDOWS_HANDOFF_SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("KORVEXOR_UPDATE_PARENT_PID", std::process::id().to_string())
        .env("KORVEXOR_UPDATE_MSI", &handoff.msi_path)
        .env("KORVEXOR_UPDATE_SHA256", &handoff.sha256)
        .env("KORVEXOR_UPDATE_STAGE_DIR", &handoff.staging_dir)
        .env("KORVEXOR_UPDATE_EXE", &handoff.executable)
        .creation_flags(WINDOWS_HANDOFF_CREATION_FLAGS);
    if let Some(log_path) = &handoff.log_path {
        command.env("KORVEXOR_UPDATE_LOG", log_path);
    } else {
        command.env_remove("KORVEXOR_UPDATE_LOG");
    }
    command
        .spawn()
        .map_err(|_| "无法安装桌面工具更新，请关闭其他实例后重试".to_string())?;
    Ok(())
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn prepare_windows_handoff_verified_from_file(
    channel: &UpdateChannel,
    installed_executable: &Path,
    version: &str,
    expected_file: &str,
    signature_raw: &str,
    expected_sha256: &str,
    source_path: &Path,
) -> Result<InstallOutcome, String> {
    let base_temp = resolve_windows_temp_base(
        paths::app_local_data_dir().ok().as_deref(),
        std::env::temp_dir(),
    )?;
    let (staging_dir, msi_path, verified_sha256) = verify_and_stage_windows_msi_from_handle(
        &channel.pubkey,
        &base_temp,
        version,
        expected_file,
        signature_raw,
        expected_sha256,
        source_path,
    )?;
    let log_path = windows_update_log_path();
    let staging_path = staging_dir.keep();
    Ok(InstallOutcome::WindowsInstallerHandoff(WindowsHandoff {
        msi_path,
        staging_dir: staging_path,
        log_path,
        executable: installed_executable.to_path_buf(),
        sha256: verified_sha256,
    }))
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn install_verified_bytes(
    installed_executable: &Path,
    update: &PendingUpdate,
    bytes: &[u8],
) -> Result<InstallOutcome, String> {
    let base_temp = resolve_windows_temp_base(
        paths::app_local_data_dir().ok().as_deref(),
        std::env::temp_dir(),
    )?;
    let sha256 = format_hex_lower(&Sha256::digest(bytes));
    let (staging_dir, msi_path) = stage_windows_msi(&base_temp, &update.version, bytes)?;
    if !msi_path.is_absolute() {
        return Err("无法安装桌面工具更新，请关闭其他实例后重试".into());
    }
    let log_path = windows_update_log_path();
    let staging_path = staging_dir.keep();
    Ok(InstallOutcome::WindowsInstallerHandoff(WindowsHandoff {
        msi_path,
        staging_dir: staging_path,
        log_path,
        executable: installed_executable.to_path_buf(),
        sha256,
    }))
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

    pub fn is_channel_available(&self, installed_executable: Option<&Path>) -> bool {
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            UpdateChannel::from_compiled().is_some()
                && verified_installed_executable(installed_executable).is_some()
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = installed_executable;
            false
        }
    }

    pub fn hydrate_staged_update(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
    ) -> Option<StagedUpdate> {
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            let channel = UpdateChannel::from_compiled()?;
            verified_installed_executable(installed_executable)?;
            let staging_root = paths::updates_staging_dir().ok()?;
            hydrate_staged_update_in_dir(&staging_root, current_version, |staged| {
                let expected_file = expected_artifact_filename(
                    &staged.version,
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                )
                .ok_or_else(|| UNAVAILABLE.to_string())?;
                if staged.filename != expected_file {
                    return Err(SIGNATURE_VERIFY_ERROR.into());
                }
                channel
                    .verify_file_signature(
                        &staged.staged_path,
                        &staged.signature,
                        &staged.version,
                        &expected_file,
                        Some(&staged.sha256),
                    )
                    .map(|_| ())
            })
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = (installed_executable, current_version);
            None
        }
    }

    pub fn check_update_v2(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
    ) -> Result<UpdateCheckOutcome, String> {
        let now = unix_now_secs();
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            if let Some(channel) = UpdateChannel::from_compiled()
                && verified_installed_executable(installed_executable).is_some()
            {
                return match fetch_manifest(&channel, current_version)? {
                    Some(update) => {
                        if let Some(staged) =
                            self.hydrate_staged_update(installed_executable, current_version)
                            && staged.version == update.version
                        {
                            return Ok(UpdateCheckOutcome::AlreadyReady {
                                staged,
                                checked_at_unix: now,
                            });
                        }
                        Ok(UpdateCheckOutcome::Available {
                            update,
                            checked_at_unix: now,
                        })
                    }
                    None => Ok(UpdateCheckOutcome::UpToDate {
                        checked_at_unix: now,
                    }),
                };
            }
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        let _ = (installed_executable, current_version, now);

        Ok(UpdateCheckOutcome::Unavailable(UNAVAILABLE.into()))
    }

    pub fn download_update<F>(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
        expected_update: &PendingUpdate,
        cancel: &UpdateCancel,
        mut on_progress: F,
    ) -> Result<StagedUpdate, String>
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
            verified_installed_executable(installed_executable).ok_or(UNAVAILABLE)?;
            let suffix = update_policy::platform_artifact(std::env::consts::OS, std::env::consts::ARCH)
                .ok_or(UNAVAILABLE)?;
            if !is_safe_version_dir_name(&expected_update.version) {
                return Err("更新清单中的安装包地址或签名无效".into());
            }
            if compare_semver(&expected_update.version, current_version)
                .is_err_and(|_| true)
                || compare_semver(&expected_update.version, current_version)
                    .is_ok_and(|o| !o.is_gt())
            {
                return Err("可用版本已变化，请重新检查更新".into());
            }
            if !update_policy::artifact_matches(
                channel.endpoint(),
                &expected_update.download_url,
                &expected_update.version,
                suffix,
            ) {
                return Err("更新清单中的安装包地址或签名无效".into());
            }

            cancel.reset();
            let staging_root = paths::updates_staging_dir()?;
            fs::create_dir_all(&staging_root)
                .map_err(|_| "无法创建更新缓存目录".to_string())?;
            let version_dir = staging_root.join(&expected_update.version);
            fs::create_dir_all(&version_dir)
                .map_err(|_| "无法创建更新缓存目录".to_string())?;
            let filename = format!(
                "korvexor-gateway-desktop-{}-{suffix}",
                expected_update.version
            );
            let part_path = version_dir.join(format!("{filename}.part"));
            let meta_path = version_dir.join(format!("{filename}.part.meta"));

            download_to_disk_resumable(
                &expected_update.download_url,
                &part_path,
                &meta_path,
                cancel,
                &mut on_progress,
            )?;
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.into());
            }
            let (sha256, size_bytes) = match channel.verify_file_signature(
                &part_path,
                &expected_update.signature,
                &expected_update.version,
                &filename,
                expected_update.sha256.as_deref(),
            ) {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = fs::remove_file(&part_path);
                    let _ = fs::remove_file(&meta_path);
                    return Err(error);
                }
            };
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.into());
            }
            promote_verified_part(
                &version_dir,
                &part_path,
                &meta_path,
                &filename,
                expected_update,
                sha256,
                size_bytes,
            )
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
                expected_update,
                cancel,
                &mut on_progress,
            );
            Err(UNAVAILABLE.into())
        }
    }

    pub fn apply_staged_update(
        &self,
        installed_executable: Option<&Path>,
        current_version: &str,
        expected_version: &str,
        desktop: &Arc<Mutex<Desktop>>,
        installers: &InstallerJobs,
    ) -> Result<InstallOutcome, String> {
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            let channel = UpdateChannel::from_compiled().ok_or(UNAVAILABLE)?;
            let executable =
                verified_installed_executable(installed_executable).ok_or(UNAVAILABLE)?;
            if !is_safe_version_dir_name(expected_version) {
                return Err("更新包校验失败，已停止更新".into());
            }
            if !compare_semver(expected_version, current_version).is_ok_and(|o| o.is_gt()) {
                return Err("可用版本已变化，请重新检查更新".into());
            }
            installers.ensure_update_safe()?;
            {
                let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
                desktop.ensure_update_safe()?;
            }

            let suffix =
                update_policy::platform_artifact(std::env::consts::OS, std::env::consts::ARCH)
                    .ok_or(UNAVAILABLE)?;
            let expected_filename = format!("korvexor-gateway-desktop-{expected_version}-{suffix}");

            let staging_root = paths::updates_staging_dir()?;
            let version_dir = staging_root.join(expected_version);
            let ready_path = version_dir.join(READY_METADATA_FILE);
            let ready_meta = fs::symlink_metadata(&ready_path)
                .map_err(|_| "已下载的更新包不存在或已过期，请重新检查更新")?;
            if !ready_meta.is_file() || ready_meta.file_type().is_symlink() {
                return Err("更新包校验失败，已停止更新".into());
            }
            let raw = fs::read_to_string(&ready_path)
                .map_err(|_| "已下载的更新包不存在或已过期，请重新检查更新")?;
            let staged: StagedUpdate = serde_json::from_str(&raw)
                .map_err(|_| "已下载的更新包元数据损坏，请重新下载")?;
            if staged.version != expected_version
                || staged.filename != expected_filename
                || !is_valid_sha256_hex(&staged.sha256)
            {
                return Err("更新包校验失败，已停止更新".into());
            }
            let file_path = version_dir.join(&staged.filename);
            let file_meta = fs::symlink_metadata(&file_path)
                .map_err(|_| "已下载的更新包不存在或已过期，请重新检查更新")?;
            if !file_meta.is_file() || file_meta.file_type().is_symlink() {
                return Err("更新包校验失败，已停止更新".into());
            }

            #[cfg(windows)]
            {
                installers.ensure_update_safe()?;
                {
                    let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
                    desktop.ensure_update_safe()?;
                }
                // TOCTOU defense: verify Ed25519 (version + file) + SHA-256 and copy to the
                // handoff staging dir from the SAME locked file handle (zero path reopen).
                prepare_windows_handoff_verified_from_file(
                    &channel,
                    &executable,
                    &staged.version,
                    &expected_filename,
                    &staged.signature,
                    &staged.sha256,
                    &file_path,
                )
            }
            #[cfg(target_os = "macos")]
            {
                // TOCTOU defense: read bounded bytes once from a single open handle, then verify
                // Ed25519 (version + file) + SHA-256 and extract directly from `&bytes`.
                let mut file = fs::File::open(&file_path)
                    .map_err(|_| "无法读取已下载的更新包，请重新下载".to_string())?;
                let mut bytes = Vec::new();
                file.by_ref()
                    .take(MAX_UPDATE_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "无法读取已下载的更新包，请重新下载".to_string())?;
                if bytes.len() as u64 > MAX_UPDATE_BYTES {
                    return Err("更新包长度超出安全上限".into());
                }
                channel.verify_bytes_signature(
                    &bytes,
                    &staged.signature,
                    &staged.version,
                    &expected_filename,
                    Some(&staged.sha256),
                )?;

                installers.ensure_update_safe()?;
                {
                    let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
                    desktop.ensure_update_safe()?;
                }

                let update = PendingUpdate {
                    version: staged.version.clone(),
                    download_url: channel.endpoint().clone(),
                    signature: staged.signature.clone(),
                    sha256: Some(staged.sha256.clone()),
                    size: Some(staged.size_bytes),
                    notes: staged.notes.clone(),
                    pub_date: staged.pub_date.clone(),
                };
                install_verified_bytes(&executable, &update, &bytes).map_err(|err| {
                    if err.contains("无法安装") {
                        "无法写入应用程序目录，请确认对 /Applications 拥有写入权限，或手动下载 DMG 覆盖安装".into()
                    } else {
                        err
                    }
                })
            }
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
            );
            Err(UNAVAILABLE.into())
        }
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
            let expected_filename = expected_artifact_filename(
                &update.version,
                std::env::consts::OS,
                std::env::consts::ARCH,
            )
            .ok_or(UNAVAILABLE)?;
            let bytes = download_resumable(&update.download_url, cancel, &mut on_progress)?;
            let downloaded = bytes.len() as u64;
            channel.verify_bytes_signature(
                &bytes,
                &update.signature,
                &update.version,
                &expected_filename,
                update.sha256.as_deref(),
            )?;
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
    fn parse_manifest_windows_only_release_is_safe_for_macos_clients_until_backfilled() {
        let manifest_url =
            Url::parse("https://dl.korvexor.com/v1/desktop-updates/latest.json").unwrap();
        let windows_only_manifest = br#"{
            "version": "0.6.0",
            "pub_date": "2026-12-31T03:45:00Z",
            "notes": "Korvexor Gateway v0.6.0",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://dl.korvexor.com/v1/desktop-updates/artifacts/0.6.0/korvexor-gateway-desktop-0.6.0-windows-x64.msi",
                    "signature": "d2luLXNpZw==",
                    "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    "size": 1024
                }
            }
        }"#;

        // macOS clients on v0.5.6 safely treat missing darwin-* entries as no update available yet.
        assert_eq!(
            parse_manifest_for_platform(
                windows_only_manifest,
                &manifest_url,
                "0.5.6",
                "macos",
                "aarch64"
            ),
            Ok(None)
        );
        assert_eq!(
            parse_manifest_for_platform(
                windows_only_manifest,
                &manifest_url,
                "0.5.6",
                "macos",
                "x86_64"
            ),
            Ok(None)
        );

        // Windows clients on v0.5.6 immediately see the v0.6.0 update.
        let win_update = parse_manifest_for_platform(
            windows_only_manifest,
            &manifest_url,
            "0.5.6",
            "windows",
            "x86_64",
        )
        .expect("windows-only manifest should parse cleanly")
        .expect("windows update should be offered");
        assert_eq!(win_update.version, "0.6.0");
        assert_eq!(
            win_update.download_url.as_str(),
            "https://dl.korvexor.com/v1/desktop-updates/artifacts/0.6.0/korvexor-gateway-desktop-0.6.0-windows-x64.msi"
        );

        // Once macOS arm64 is merged into latest.json, arm64 receives the update while Windows stays intact and Intel still safely sees None.
        let backfilled_manifest = br#"{
            "version": "0.6.0",
            "pub_date": "2026-12-31T04:10:00Z",
            "notes": "Korvexor Gateway v0.6.0",
            "platforms": {
                "darwin-aarch64": {
                    "url": "https://dl.korvexor.com/v1/desktop-updates/artifacts/0.6.0/korvexor-gateway-desktop-0.6.0-macos-arm64.app.tar.gz",
                    "signature": "bWFjLWFybTY0LXNpZw==",
                    "sha256": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
                    "size": 2048
                },
                "windows-x86_64": {
                    "url": "https://dl.korvexor.com/v1/desktop-updates/artifacts/0.6.0/korvexor-gateway-desktop-0.6.0-windows-x64.msi",
                    "signature": "d2luLXNpZw==",
                    "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    "size": 1024
                }
            }
        }"#;

        let mac_arm64_update = parse_manifest_for_platform(
            backfilled_manifest,
            &manifest_url,
            "0.5.6",
            "macos",
            "aarch64",
        )
        .expect("backfilled manifest should parse for macOS arm64")
        .expect("macOS arm64 update should be offered after backfill");
        assert_eq!(mac_arm64_update.version, "0.6.0");
        assert_eq!(
            mac_arm64_update.download_url.as_str(),
            "https://dl.korvexor.com/v1/desktop-updates/artifacts/0.6.0/korvexor-gateway-desktop-0.6.0-macos-arm64.app.tar.gz"
        );
        assert_eq!(
            parse_manifest_for_platform(
                backfilled_manifest,
                &manifest_url,
                "0.5.6",
                "macos",
                "x86_64"
            ),
            Ok(None)
        );
        assert!(
            parse_manifest_for_platform(
                backfilled_manifest,
                &manifest_url,
                "0.5.6",
                "windows",
                "x86_64"
            )
            .expect("windows entry should remain valid after macOS backfill")
            .is_some()
        );
        assert_eq!(
            parse_manifest_for_platform(
                backfilled_manifest,
                &manifest_url,
                "0.6.0",
                "windows",
                "x86_64"
            ),
            Ok(None)
        );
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

        assert_eq!(
            extract_signed_file(
                "timestamp:1700000000\tfile:korvexor-gateway-desktop-0.3.0-windows-x64.msi\tversion:0.3.0"
            ),
            Some("korvexor-gateway-desktop-0.3.0-windows-x64.msi")
        );
        assert_eq!(
            extract_signed_file("timestamp:1700000000 file:app.msi version:2.0.1"),
            None
        );
        assert_eq!(
            extract_signed_file("timestamp:1700000000\tfile:\tversion:0.3.0"),
            None
        );
        assert_eq!(
            extract_signed_file(
                "timestamp:1700000000\tfile:a.msi\tfile:b.msi\tversion:0.3.0"
            ),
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
        let app_local_data = root.path().join("korvexor");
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

        const EXPECTED_FILE: &str = "korvexor-gateway-desktop-0.3.0-windows-x64.msi";

        #[test]
        fn verify_update_signature_accepts_tauri_and_raw_minisign_formats() {
            for pubkey in [PUB_A_TAURI, PUB_A_BOX, PUB_A_LINE] {
                for sig in [SIG_VALID_TAURI, SIG_VALID_BOX] {
                    verify_update_signature(pubkey, PAYLOAD, sig, "0.3.0", EXPECTED_FILE)
                        .expect("valid signature, version, and file must verify");
                }
            }
        }

        #[test]
        fn verify_update_signature_rejects_tampering_version_file_mismatch_and_wrong_key() {
            let mut tampered = PAYLOAD.to_vec();
            tampered[0] ^= 0x01;
            assert_eq!(
                verify_update_signature(
                    PUB_A_TAURI,
                    &tampered,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    EXPECTED_FILE
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(
                    PUB_A_TAURI,
                    PAYLOAD,
                    SIG_WRONG_VER_TAURI,
                    "0.3.0",
                    EXPECTED_FILE
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            // Cross-platform / cross-arch artifact substitution MUST be rejected!
            assert_eq!(
                verify_update_signature(
                    PUB_A_TAURI,
                    PAYLOAD,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    "korvexor-gateway-desktop-0.3.0-macos-arm64.app.tar.gz"
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(
                    PUB_A_TAURI,
                    PAYLOAD,
                    SIG_NO_VER_TAURI,
                    "0.3.0",
                    EXPECTED_FILE
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            assert_eq!(
                verify_update_signature(
                    PUB_B_TAURI,
                    PAYLOAD,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    EXPECTED_FILE
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            // Legacy non-prehashed signatures are rejected when allow_legacy = false.
            assert_eq!(
                verify_update_signature(
                    PUB_A_TAURI,
                    PAYLOAD,
                    SIG_LEGACY_TAURI,
                    "0.3.0",
                    EXPECTED_FILE
                ),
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
                .verify_update_signature(PAYLOAD, SIG_VALID_TAURI, "0.3.0", EXPECTED_FILE)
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

        #[test]
        fn verify_file_signature_streams_sha256_and_minisign_checks() {
            let dir = tempfile::tempdir().unwrap();
            let file_path = dir.path().join("pkg.msi");
            fs::write(&file_path, PAYLOAD).unwrap();
            let (expected_sha, expected_size) = compute_file_sha256_streaming(&file_path).unwrap();
            assert_eq!(expected_size, PAYLOAD.len() as u64);

            let (sha, size) = verify_update_file_signature(
                PUB_A_TAURI,
                &file_path,
                SIG_VALID_TAURI,
                "0.3.0",
                EXPECTED_FILE,
                Some(&expected_sha),
            )
            .expect("valid file should verify");
            assert_eq!(sha, expected_sha);
            assert_eq!(size, expected_size);

            // Wrong expected file (e.g. macOS arm64 vs x86_64) fails.
            assert_eq!(
                verify_update_file_signature(
                    PUB_A_TAURI,
                    &file_path,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    "korvexor-gateway-desktop-0.3.0-macos-x86_64.app.tar.gz",
                    Some(&expected_sha),
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            // Wrong expected SHA-256 fails.
            let wrong_sha = "0".repeat(64);
            assert!(
                verify_update_file_signature(
                    PUB_A_TAURI,
                    &file_path,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    EXPECTED_FILE,
                    Some(&wrong_sha),
                )
                .is_err()
            );

            // Wrong version fails.
            assert_eq!(
                verify_update_file_signature(
                    PUB_A_TAURI,
                    &file_path,
                    SIG_WRONG_VER_TAURI,
                    "0.3.0",
                    EXPECTED_FILE,
                    None,
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );

            // Tampered file fails.
            let mut tampered = PAYLOAD.to_vec();
            tampered[0] ^= 0xFF;
            fs::write(&file_path, &tampered).unwrap();
            assert_eq!(
                verify_update_file_signature(
                    PUB_A_TAURI,
                    &file_path,
                    SIG_VALID_TAURI,
                    "0.3.0",
                    EXPECTED_FILE,
                    None
                ),
                Err(SIGNATURE_VERIFY_ERROR.into())
            );
        }

        #[cfg(windows)]
        #[test]
        fn verify_and_stage_windows_msi_uses_single_handle_and_locks_handoff_script() {
            let dir = tempfile::tempdir().unwrap();
            let src = dir.path().join(EXPECTED_FILE);
            fs::write(&src, PAYLOAD).unwrap();
            let (expected_sha, _) = compute_file_sha256_streaming(&src).unwrap();
            let pubkey = parse_public_key(PUB_A_TAURI).unwrap();

            let (staging_dir, staged_msi, digest) = verify_and_stage_windows_msi_from_handle(
                &pubkey,
                dir.path(),
                "0.3.0",
                EXPECTED_FILE,
                SIG_VALID_TAURI,
                &expected_sha,
                &src,
            )
            .expect("single-handle verify and stage should succeed");
            assert_eq!(digest, expected_sha);
            assert_eq!(fs::read(&staged_msi).unwrap(), PAYLOAD);
            let stage_path = staging_dir.path().to_path_buf();
            drop(staging_dir);
            assert!(!stage_path.exists());

            // Wrong file token fails and cleans up temp staging dir.
            assert!(
                verify_and_stage_windows_msi_from_handle(
                    &pubkey,
                    dir.path(),
                    "0.3.0",
                    "korvexor-gateway-desktop-0.3.0-macos-arm64.app.tar.gz",
                    SIG_VALID_TAURI,
                    &expected_sha,
                    &src,
                )
                .is_err()
            );

            // Handoff script must lock the MSI with FileShare.Read, verify SHA-256, and resolve System dir.
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("KORVEXOR_UPDATE_SHA256"));
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("[IO.FileShare]::Read"));
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("ComputeHash($msiStream)"));
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("GetFolderPath('System')"));
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("NativeErrorCode -eq 1223"));
            assert!(WINDOWS_HANDOFF_SCRIPT.contains("InnerException.NativeErrorCode -eq 1223"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_handoff_powershell_executes_with_creation_flags() {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;

        let dir = tempfile::tempdir().expect("tempdir");
        let marker = dir.path().join("handoff-ran.txt");
        let system_root = paths::system_windows_dir().expect("system windows dir");
        let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");

        let mut child = std::process::Command::new(powershell)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Set-Content -LiteralPath $env:KORVEXOR_TEST_MARKER -Value 'executed' -NoNewline",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("KORVEXOR_TEST_MARKER", &marker)
            .creation_flags(WINDOWS_HANDOFF_CREATION_FLAGS)
            .spawn()
            .expect("spawn powershell handoff test");

        let status = child.wait().expect("wait powershell handoff test");
        assert!(status.success(), "powershell exited with {status}");
        let content = fs::read_to_string(&marker)
            .expect("powershell must actually execute -Command with CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP");
        assert_eq!(content, "executed");
    }

    #[test]
    fn parse_windows_proxy_server_handles_single_and_protocol_map() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890/")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890/")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8080;ftp=127.0.0.1:2121").as_deref(),
            Some("http://127.0.0.1:8080/")
        );
        assert_eq!(parse_windows_proxy_server("   "), None);
        assert_eq!(parse_windows_proxy_server("socks=127.0.0.1:1080"), None);
    }

    #[test]
    fn parse_manifest_accepts_optional_sha256_size_notes_and_rejects_bad_sha256() {
        let manifest_url = sample_manifest_url();
        let sha = "a".repeat(64);
        let manifest = format!(
            r#"{{
                "version": "0.4.1",
                "pub_date": "2026-12-24T12:00:00Z",
                "notes": "Bug fixes and improvements",
                "platforms": {{
                    "windows-x86_64": {{
                        "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/0.4.1/korvexor-gateway-desktop-0.4.1-windows-x64.msi",
                        "signature": "c2ln",
                        "sha256": "{sha}",
                        "size": 123456
                    }}
                }}
            }}"#
        );
        let parsed = parse_manifest_for_platform(
            manifest.as_bytes(),
            &manifest_url,
            "0.4.0",
            "windows",
            "x86_64",
        )
        .expect("manifest ok")
        .expect("newer version");
        assert_eq!(parsed.sha256.as_deref(), Some(sha.as_str()));
        assert_eq!(parsed.size, Some(123456));
        assert_eq!(parsed.notes.as_deref(), Some("Bug fixes and improvements"));
        assert_eq!(parsed.pub_date.as_deref(), Some("2026-12-24T12:00:00Z"));

        let bad_sha = manifest.replace(&sha, "not-a-sha256");
        assert!(
            parse_manifest_for_platform(
                bad_sha.as_bytes(),
                &manifest_url,
                "0.4.0",
                "windows",
                "x86_64",
            )
            .is_err()
        );
    }

    #[test]
    fn hydrate_staged_updates_prunes_stale_and_tampered_and_selects_highest_verified() {
        let root = tempfile::tempdir().unwrap();

        let make_staged = |ver: &str, content: &[u8]| {
            let vdir = root.path().join(ver);
            fs::create_dir_all(&vdir).unwrap();
            let filename = format!("korvexor-gateway-desktop-{ver}-windows-x64.msi");
            let part = vdir.join(format!("{filename}.part"));
            let meta = vdir.join(format!("{filename}.part.meta"));
            fs::write(&part, content).unwrap();
            fs::write(&meta, b"{}").unwrap();
            let (sha, size) = compute_file_sha256_streaming(&part).unwrap();
            let pending = PendingUpdate {
                version: ver.into(),
                download_url: Url::parse(&format!(
                    "https://dl.korvexor.com/v1/desktop-updates/artifacts/{ver}/{filename}"
                ))
                .unwrap(),
                signature: format!("sig-{ver}"),
                sha256: Some(sha.clone()),
                size: Some(size),
                notes: Some(format!("Release {ver}")),
                pub_date: None,
            };
            promote_verified_part(&vdir, &part, &meta, &filename, &pending, sha, size).unwrap()
        };

        // 0.4.0 (stale == current), 0.4.1 (superseded), 0.4.2 (valid highest), 0.4.3 (tampered)
        let _ = make_staged("0.4.0", b"old-bytes");
        let _ = make_staged("0.4.1", b"mid-bytes");
        let expected = make_staged("0.4.2", b"good-newest-bytes");
        let bad = make_staged("0.4.3", b"tampered-bytes");
        fs::write(&bad.staged_path, b"corrupted-after-stage").unwrap();

        let hydrated = hydrate_staged_update_in_dir(root.path(), "0.4.0", |staged| {
            let (actual_sha, _) = compute_file_sha256_streaming(&staged.staged_path)?;
            if actual_sha != staged.sha256 {
                return Err("sha mismatch".into());
            }
            Ok(())
        })
        .expect("0.4.2 should hydrate");

        assert_eq!(hydrated.version, expected.version);
        assert_eq!(hydrated.sha256, expected.sha256);
        assert!(root.path().join("0.4.2").is_dir());
        assert!(!root.path().join("0.4.0").exists(), "stale <= current must be pruned");
        assert!(!root.path().join("0.4.1").exists(), "older staged must be pruned");
        assert!(!root.path().join("0.4.3").exists(), "tampered staged must be pruned");
    }

    #[cfg(not(all(feature = "live", windows)))]
    #[test]
    fn stage_windows_msi_bytes_cleans_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let (staging_dir, staged_msi) =
            stage_windows_msi(dir.path(), "0.4.1", b"msi-payload-0.4.1").expect("stage ok");
        assert_eq!(fs::read(&staged_msi).unwrap(), b"msi-payload-0.4.1");
        let path_copy = staging_dir.path().to_path_buf();
        drop(staging_dir);
        assert!(!path_copy.exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_handoff_script_falls_back_to_renamed_exe() {
        assert!(WINDOWS_HANDOFF_SCRIPT.contains("Join-Path $parentDir 'korvexor-gateway.exe'"));
        assert!(WINDOWS_HANDOFF_SCRIPT.contains("Start-Process -FilePath $launchExe"));
    }
}
