use super::{InstallerGrant, extract_codex_bundle, verify_installer_bytes};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const RENAME_BACKOFF_MS: [u64; 7] = [100, 200, 300, 500, 500, 750, 1000];
const STALE_STAGING_AGE: Duration = Duration::from_secs(2 * 60 * 60);
const MAX_RECEIPT_BYTES: u64 = 32 * 1024;

pub struct SavedInstaller {
    pub directory: PathBuf,
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadReceipt {
    product: String,
    version: String,
    source_size_bytes: u64,
}

fn is_plain_directory(path: &Path) -> Result<bool, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("无法读取下载目录".into()),
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("下载目录不是普通文件夹".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("下载目录不能是目录链接".into());
        }
    }
    Ok(true)
}

fn is_retryable_rename_error(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
    ) {
        return true;
    }
    #[cfg(windows)]
    if matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
        return true;
    }
    false
}

fn rename_with_retry_using<F, S>(
    from: &Path,
    to: &Path,
    mut rename_fn: F,
    mut sleep_fn: S,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
    S: FnMut(Duration),
{
    let mut attempt = 0usize;
    loop {
        match rename_fn(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if is_retryable_rename_error(&error) && attempt < RENAME_BACKOFF_MS.len() => {
                sleep_fn(Duration::from_millis(RENAME_BACKOFF_MS[attempt]));
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    rename_with_retry_using(from, to, |a, b| fs::rename(a, b), std::thread::sleep)
}

fn cleanup_stale_staging(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(".downloading-") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let stale = meta
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= STALE_STAGING_AGE);
        if stale {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

pub(crate) fn prepare_download_root(downloads: &Path) -> Result<PathBuf, String> {
    let root = downloads.join("Korvexor");
    fs::create_dir_all(downloads).map_err(|_| "无法创建下载目录")?;
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("无法创建 Korvexor 下载目录".into()),
    }
    if !is_plain_directory(&root)? {
        return Err("下载目录不是普通文件夹".into());
    }
    cleanup_stale_staging(&root);
    Ok(root)
}

pub(crate) fn create_staging_dir(root: &Path) -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new()
        .prefix(".downloading-")
        .tempdir_in(root)
        .map_err(|_| "无法创建下载暂存目录".into())
}

pub(crate) fn write_codex_instructions(staging_dir: &Path) -> Result<(), String> {
    write_file(
        &staging_dir.join("Install-Codex.cmd"),
        include_str!("manual-codex.cmd")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .as_bytes(),
    )?;
    write_file(
        &staging_dir.join("安装说明.txt"),
        "Codex 完整离线安装包\r\n\r\n1. 保存工作并退出 Codex。\r\n2. 右键 Install-Codex.cmd，选择「以管理员身份运行」。\r\n3. 等待 Windows 显示安装结果。脚本会尝试为当前用户立即注册；若开始菜单仍未显示应用，请注销 Windows 后重新登录。\r\n\r\napplication.msix 和 license.xml 必须保持在同一文件夹。复制给另一台电脑时请复制整个文件夹。\r\n更新已有版本时也使用此入口；Windows 会检查包版本和安装策略。\r\n"
            .as_bytes(),
    )
}

pub(crate) fn publish_staging(
    staging: tempfile::TempDir,
    root: &Path,
    product: &str,
    platform: &str,
    arch: &str,
    grant: &InstallerGrant,
) -> Result<SavedInstaller, String> {
    let receipt = serde_json::json!({
        "product": product,
        "platform": platform,
        "arch": arch,
        "version": grant.version,
        "sourceSha256": grant.sha256,
        "sourceSizeBytes": grant.size_bytes
    });
    write_file(
        &staging.path().join("download.json"),
        serde_json::to_string_pretty(&receipt)
            .map_err(|_| "无法记录下载信息")?
            .as_bytes(),
    )?;
    let unique = staging
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("无法命名下载目录")?
        .trim_start_matches(".downloading-");
    let directory = root.join(format!("{product}-{}-{unique}", grant.version));
    rename_with_retry(staging.path(), &directory).map_err(|_| "无法完成安装文件保存")?;
    let _old_path = staging.keep();
    Ok(SavedInstaller {
        directory,
        version: grant.version.clone(),
    })
}

fn has_valid_payload(directory: &Path, receipt: &DownloadReceipt) -> bool {
    let has_codex_bundle = directory.join("application.msix").is_file()
        && directory.join("license.xml").is_file()
        && directory.join("Install-Codex.cmd").is_file();
    if has_codex_bundle {
        return true;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.flatten().any(|entry| {
        if entry.file_name() == "download.json" {
            return false;
        }
        entry
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == receipt.source_size_bytes)
    })
}

/// Locate the most recently saved, intact installer directory for `product` under `downloads/Korvexor`.
pub fn latest_saved_installer(downloads: &Path, product: &str) -> Option<SavedInstaller> {
    let root = downloads.join("Korvexor");
    if !is_plain_directory(&root).ok()? {
        return None;
    }
    let prefix = format!("{product}-");
    let mut best: Option<(SystemTime, SavedInstaller)> = None;
    for entry in fs::read_dir(&root).ok()?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(&prefix) || name.starts_with(".downloading-") {
            continue;
        }
        let path = entry.path();
        if !is_plain_directory(&path).ok().unwrap_or(false) {
            continue;
        }
        let receipt_path = path.join("download.json");
        let Ok(receipt_meta) = fs::symlink_metadata(&receipt_path) else {
            continue;
        };
        if !receipt_meta.is_file()
            || receipt_meta.file_type().is_symlink()
            || receipt_meta.len() > MAX_RECEIPT_BYTES
        {
            continue;
        }
        let Ok(file) = File::open(&receipt_path) else {
            continue;
        };
        let mut text = String::new();
        if file
            .take(MAX_RECEIPT_BYTES + 1)
            .read_to_string(&mut text)
            .is_err()
        {
            continue;
        }
        let Ok(receipt) = serde_json::from_str::<DownloadReceipt>(&text) else {
            continue;
        };
        if receipt.product != product || receipt.version.is_empty() || !has_valid_payload(&path, &receipt) {
            continue;
        }
        let modified = receipt_meta
            .modified()
            .or_else(|_| fs::metadata(&path).and_then(|meta| meta.modified()))
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best
            .as_ref()
            .is_none_or(|(best_time, _)| modified >= *best_time)
        {
            best = Some((
                modified,
                SavedInstaller {
                    directory: path,
                    version: receipt.version,
                },
            ));
        }
    }
    best.map(|(_, saved)| saved)
}

/// Publish only complete, verified files. The saved folder is owned by the user,
/// not by a temporary-directory destructor or the app's uninstall cleanup.
pub fn save_verified_installer(
    mut source: impl Read + Seek,
    grant: &InstallerGrant,
    downloads: &Path,
) -> Result<SavedInstaller, String> {
    let url = url::Url::parse(&grant.download_url).map_err(|_| "安装包地址无效")?;
    let parts: Vec<_> = url.path_segments().ok_or("安装包地址无效")?.collect();
    if parts.len() != 6 {
        return Err("安装包地址无效".into());
    }
    grant.validate(parts[2], parts[3], parts[4])?;
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| "无法读取安装文件")?;
    verify_installer_bytes(&mut source, grant)?;
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| "无法读取安装文件")?;
    let root = prepare_download_root(downloads)?;
    let staging = create_staging_dir(&root)?;
    if grant.installer_type == "zip" {
        extract_codex_bundle(source, staging.path())?;
        write_codex_instructions(staging.path())?;
    } else {
        let path = staging.path().join(&grant.filename);
        let mut output = File::create(&path).map_err(|_| "无法保存安装文件")?;
        std::io::copy(&mut source.take(grant.size_bytes + 1), &mut output)
            .map_err(|_| "保存安装文件失败")?;
        output.sync_all().map_err(|_| "无法完整保存安装文件")?;
        verify_installer_bytes(File::open(&path).map_err(|_| "无法回读安装文件")?, grant)?;
    }
    publish_staging(staging, &root, parts[2], parts[3], parts[4], grant)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "无法保存下载说明")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "无法完整保存下载说明".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_grant(version: &str) -> InstallerGrant {
        InstallerGrant {
            download_url: "https://downloads.example.test/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            download_token: "test-ticket".into(),
            filename: "Claude.msix".into(),
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            size_bytes: 3,
            installer_type: "msix".into(),
            signer: "0123456789abcdef".repeat(4),
            version: version.into(),
            bundle_id: None,
        }
    }

    #[test]
    fn rename_retries_transient_sharing_or_permission_errors() {
        let mut attempts = 0usize;
        let mut slept = Vec::new();
        let result = rename_with_retry_using(
            Path::new("src"),
            Path::new("dst"),
            |_, _| {
                attempts += 1;
                if attempts < 4 {
                    Err(io::Error::new(io::ErrorKind::PermissionDenied, "av scan"))
                } else {
                    Ok(())
                }
            },
            |d| slept.push(d.as_millis() as u64),
        );
        assert!(result.is_ok());
        assert_eq!(attempts, 4);
        assert_eq!(slept, vec![100, 200, 300]);
    }

    #[test]
    fn rename_does_not_retry_non_transient_errors() {
        let mut attempts = 0usize;
        let result = rename_with_retry_using(
            Path::new("src"),
            Path::new("dst"),
            |_, _| {
                attempts += 1;
                Err(io::Error::new(io::ErrorKind::NotFound, "missing"))
            },
            |_| panic!("should not sleep on non-retryable error"),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(attempts, 1);
    }

    #[test]
    fn discovers_latest_intact_saved_installer_and_ignores_incomplete_dirs() {
        let downloads = tempfile::tempdir().unwrap();
        assert!(latest_saved_installer(downloads.path(), "claude").is_none());

        let first =
            save_verified_installer(Cursor::new(b"abc"), &sample_grant("1.0.0"), downloads.path())
                .unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let second =
            save_verified_installer(Cursor::new(b"abc"), &sample_grant("1.1.0"), downloads.path())
                .unwrap();

        // Staging and corrupt/empty folders must be ignored.
        let root = downloads.path().join("Korvexor");
        fs::create_dir_all(root.join(".downloading-orphan")).unwrap();
        let incomplete = root.join("claude-9.9.9-broken");
        fs::create_dir_all(&incomplete).unwrap();
        fs::write(
            incomplete.join("download.json"),
            r#"{"product":"claude","version":"9.9.9","sourceSizeBytes":3}"#,
        )
        .unwrap();

        let found = latest_saved_installer(downloads.path(), "claude").unwrap();
        assert_eq!(found.directory, second.directory);
        assert_eq!(found.version, "1.1.0");
        assert!(latest_saved_installer(downloads.path(), "codex").is_none());

        // Removing the newer folder falls back cleanly to the older valid folder.
        fs::remove_dir_all(&second.directory).unwrap();
        let fallback = latest_saved_installer(downloads.path(), "claude").unwrap();
        assert_eq!(fallback.directory, first.directory);
        assert_eq!(fallback.version, "1.0.0");
    }
}
