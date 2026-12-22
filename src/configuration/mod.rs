mod claude_code;
mod claude_desktop;
mod codex;
pub mod cursor;
mod opencode;

pub use claude_code::{
    apply_claude_code, claude_code_configured, claude_code_credential_referenced,
    claude_code_record_exists, restore_claude_code,
};
pub use claude_desktop::{claude_policy_values, claude_profile};
pub(crate) use claude_desktop::claude_profile_settings;
pub use codex::{apply_codex, codex_is_configured, restore_codex};
pub(crate) use codex::{
    apply_codex_with_catalog, codex_configured_model, codex_credential_referenced,
    codex_record_exists,
};
pub use opencode::{
    apply_opencode, opencode_configured, opencode_credential_referenced, opencode_record_exists,
    restore_opencode,
};

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) fn operation_lock(dir: &Path, name: &str) -> Result<File, String> {
    let path = checked_path(dir, name)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io_error)?;
    fs2::FileExt::try_lock_exclusive(&file).map_err(|_| "另一个配置操作正在运行")?;
    Ok(file)
}

pub(crate) fn checked_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let metadata = fs::symlink_metadata(dir).map_err(io_error)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err("配置目录不是普通目录".into());
    }
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if is_link(&metadata) || !metadata.is_file() => {
            Err("配置路径不是普通文件".into())
        }
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(io_error(error)),
    }
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(error)),
    }
}

pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    atomic_write_when(path, data, || Ok(()))
}

pub(crate) fn atomic_write_secret(path: &Path, data: &[u8]) -> Result<(), String> {
    atomic_write_with_mode(path, data, true, || Ok(()))
}

pub(crate) fn atomic_write_when(
    path: &Path,
    data: &[u8],
    before_replace: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    atomic_write_with_mode(path, data, false, before_replace)
}

fn atomic_write_with_mode(
    path: &Path,
    data: &[u8],
    restrict_permissions: bool,
    before_replace: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let parent = path.parent().ok_or("配置路径缺少目录")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    #[cfg(unix)]
    if restrict_permissions {
        use std::os::unix::fs::PermissionsExt;
        let _ = staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = restrict_permissions;
    staged.write_all(data).map_err(io_error)?;
    staged.as_file().sync_all().map_err(io_error)?;
    before_replace()?;
    staged
        .persist(path)
        .map_err(|error| io_error(error.error))?;
    sync_directory(parent)
}

pub(crate) fn durable_remove(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or("配置路径缺少目录")?;
    match fs::remove_file(path) {
        Ok(()) => sync_directory(parent),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

pub(crate) fn sync_directory(_parent: &Path) -> Result<(), String> {
    #[cfg(unix)]
    File::open(_parent)
        .and_then(|dir| dir.sync_all())
        .map_err(io_error)?;
    Ok(())
}

pub(crate) fn io_error(error: io::Error) -> String {
    format!("配置文件访问失败（{}）", error.kind())
}
