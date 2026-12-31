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
    codex_needs_catalog_reconcile, codex_record_exists, is_same_dir_legacy_helper_rename,
    reconcile_codex_managed_config,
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
    check_directory_ancestors(dir)?;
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

fn check_directory_ancestors(dir: &Path) -> Result<(), String> {
    for ancestor in dir.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(ancestor.to_str(), Some("/var" | "/tmp" | "/etc")) {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if !meta.is_dir() || is_link(&meta) {
                    return Err("配置目录路径包含符号链接或非目录节点".into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(())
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

pub(crate) fn atomic_write_secret_when(
    path: &Path,
    data: &[u8],
    before_replace: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    atomic_write_with_mode(path, data, true, before_replace)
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
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(io_error)?;
    }
    #[cfg(windows)]
    if restrict_permissions {
        apply_windows_owner_only_dacl(staged.as_file())?;
    }
    #[cfg(not(any(unix, windows)))]
    let _ = restrict_permissions;
    staged.write_all(data).map_err(io_error)?;
    staged.as_file().sync_all().map_err(io_error)?;
    before_replace()?;
    staged
        .persist(path)
        .map_err(|error| io_error(error.error))?;
    sync_directory(parent)
}

#[cfg(windows)]
fn apply_windows_owner_only_dacl(file: &File) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER_CLASS: u32 = 1;
    const SDDL_REVISION_1: u32 = 1;
    const SE_FILE_OBJECT: u32 = 1;
    const READ_CONTROL: u32 = 0x0002_0000;
    const WRITE_DAC: u32 = 0x0004_0000;
    const FILE_SHARE_ALL: u32 = 0x0000_0007;
    const INVALID_HANDLE_VALUE: isize = -1;
    const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
    const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;

    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn ReOpenFile(
            original_file: *mut c_void,
            desired_access: u32,
            share_mode: u32,
            flags_and_attributes: u32,
        ) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: *mut c_void,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
        fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            string_security_descriptor: *const u16,
            string_sd_revision: u32,
            security_descriptor: *mut *mut c_void,
            security_descriptor_size: *mut u32,
        ) -> i32;
        fn GetSecurityDescriptorDacl(
            security_descriptor: *mut c_void,
            dacl_present: *mut i32,
            dacl: *mut *mut c_void,
            dacl_defaulted: *mut i32,
        ) -> i32;
        fn SetSecurityInfo(
            handle: *mut c_void,
            object_type: u32,
            security_info: u32,
            psid_owner: *mut c_void,
            psid_group: *mut c_void,
            pdacl: *mut c_void,
            psacl: *mut c_void,
        ) -> u32;
    }

    let mut token: *mut c_void = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
        || token.is_null()
    {
        return Err("无法设置配置文件最小访问权限".into());
    }
    struct HandleGuard(*mut c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseHandle(self.0) };
            }
        }
    }
    let _token_guard = HandleGuard(token);

    let mut needed = 0u32;
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return Err("无法设置配置文件最小访问权限".into());
    }
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    if unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buffer.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    } == 0
    {
        return Err("无法设置配置文件最小访问权限".into());
    }
    let user_sid = unsafe { (*(buffer.as_ptr() as *const SidAndAttributes)).sid };
    if user_sid.is_null() {
        return Err("无法设置配置文件最小访问权限".into());
    }

    let mut sid_ptr: *mut u16 = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user_sid, &mut sid_ptr) } == 0 || sid_ptr.is_null() {
        return Err("无法设置配置文件最小访问权限".into());
    }
    let sid_string = unsafe {
        let mut len = 0usize;
        while *sid_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_ptr, len);
        let text = String::from_utf16_lossy(slice);
        LocalFree(sid_ptr as *mut c_void);
        text
    };

    // Protected DACL granting Full Access only to current user, SYSTEM, and Administrators.
    let sddl = format!("D:P(A;;FA;;;{sid_string})(A;;FA;;;SY)(A;;FA;;;BA)");
    let sddl_wide: Vec<u16> = std::ffi::OsStr::new(&sddl)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut sd: *mut c_void = std::ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    } == 0
        || sd.is_null()
    {
        return Err("无法设置配置文件最小访问权限".into());
    }
    struct LocalMemGuard(*mut c_void);
    impl Drop for LocalMemGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { LocalFree(self.0) };
            }
        }
    }
    let _sd_guard = LocalMemGuard(sd);

    let mut dacl_present = 0i32;
    let mut dacl: *mut c_void = std::ptr::null_mut();
    let mut dacl_defaulted = 0i32;
    if unsafe {
        GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted)
    } == 0
        || dacl_present == 0
        || dacl.is_null()
    {
        return Err("无法设置配置文件最小访问权限".into());
    }

    let dac_handle = unsafe {
        ReOpenFile(
            file.as_raw_handle(),
            READ_CONTROL | WRITE_DAC,
            FILE_SHARE_ALL,
            0,
        )
    };
    if dac_handle.is_null() || (dac_handle as isize) == INVALID_HANDLE_VALUE {
        return Err("无法设置配置文件最小访问权限".into());
    }
    let _dac_guard = HandleGuard(dac_handle);

    let status = unsafe {
        SetSecurityInfo(
            dac_handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err("无法设置配置文件最小访问权限".into());
    }
    Ok(())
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
