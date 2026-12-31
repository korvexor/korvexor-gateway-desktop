const INSTANCE_NAME: &str = "com.korvexor.gateway-desktop.single-instance";

pub struct InstanceGuard {
    _inner: single_instance::SingleInstance,
}

#[cfg(target_os = "macos")]
fn instance_lock_name() -> Result<String, String> {
    let dir = crate::desktop::paths::cache_dir()?;
    std::fs::create_dir_all(&dir).map_err(|_| "无法创建应用单实例锁目录".to_string())?;
    let meta =
        std::fs::symlink_metadata(&dir).map_err(|_| "无法校验应用单实例锁目录".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("应用单实例锁目录异常".into());
    }
    let path = dir.join(format!("{INSTANCE_NAME}.lock"));
    path.into_os_string()
        .into_string()
        .map_err(|_| "无法构造应用单实例锁路径".to_string())
}

#[cfg(not(target_os = "macos"))]
fn instance_lock_name() -> Result<String, String> {
    Ok(INSTANCE_NAME.to_string())
}

impl InstanceGuard {
    pub fn acquire() -> Result<Option<Self>, String> {
        let name = instance_lock_name()?;
        Self::acquire_named(&name)
    }

    fn acquire_named(name: &str) -> Result<Option<Self>, String> {
        let inner = single_instance::SingleInstance::new(name)
            .map_err(|_| "无法检查应用单实例锁".to_string())?;
        if inner.is_single() {
            Ok(Some(Self { _inner: inner }))
        } else {
            Ok(None)
        }
    }
}

/// Best-effort attempt to reveal and focus an already-running Korvexor Gateway window
/// (including one hidden in the system tray) when a second instance is launched.
///
/// On Windows, enumerates top-level windows and verifies both the exact window title
/// (`"Korvexor Gateway"`) and that the owning process image path matches `current_exe()`,
/// preventing title-spoofing focus hijacks.
pub fn wake_existing_window() {
    #[cfg(windows)]
    {
        use std::ffi::{OsString, c_void};
        use std::os::windows::ffi::OsStringExt;
        use std::path::{Path, PathBuf};

        const SW_SHOW: i32 = 5;
        const SW_RESTORE: i32 = 9;
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumWindows(
                enum_func: unsafe extern "system" fn(isize, isize) -> i32,
                lparam: isize,
            ) -> i32;
            fn GetWindowTextW(hwnd: isize, string: *mut u16, max_count: i32) -> i32;
            fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
            fn IsIconic(hwnd: isize) -> i32;
            fn SetForegroundWindow(hwnd: isize) -> i32;
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn OpenProcess(
                desired_access: u32,
                inherit_handle: i32,
                process_id: u32,
            ) -> *mut c_void;
            fn QueryFullProcessImageNameW(
                process: *mut c_void,
                flags: u32,
                exe_name: *mut u16,
                size: *mut u32,
            ) -> i32;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }

        struct SearchState {
            current_pid: u32,
            expected_exe: PathBuf,
            matched_hwnd: isize,
        }

        fn process_matches_exe(pid: u32, expected_exe: &Path) -> bool {
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if handle.is_null() {
                return false;
            }
            let mut buf = vec![0u16; 32768];
            let mut len = buf.len() as u32;
            let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
            unsafe { CloseHandle(handle) };
            if ok == 0 || len == 0 {
                return false;
            }
            let image = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
            if let (Ok(actual), Ok(expected)) = (image.canonicalize(), expected_exe.canonicalize()) {
                return actual == expected;
            }
            image
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected_exe.to_string_lossy())
        }

        unsafe extern "system" fn enum_callback(hwnd: isize, lparam: isize) -> i32 {
            let state = unsafe { &mut *(lparam as *mut SearchState) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid == 0 || pid == state.current_pid {
                return 1;
            }
            let mut title_buf = [0u16; 64];
            let len = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
            if len <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&title_buf[..len as usize]);
            if title != "Korvexor Gateway" {
                return 1;
            }
            if process_matches_exe(pid, &state.expected_exe) {
                state.matched_hwnd = hwnd;
                return 0;
            }
            1
        }

        let Ok(expected_exe) = std::env::current_exe() else {
            return;
        };
        let mut state = SearchState {
            current_pid: std::process::id(),
            expected_exe,
            matched_hwnd: 0,
        };
        unsafe {
            let _ = EnumWindows(enum_callback, (&mut state as *mut SearchState) as isize);
            if state.matched_hwnd != 0 {
                if IsIconic(state.matched_hwnd) != 0 {
                    let _ = ShowWindow(state.matched_hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(state.matched_hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(state.matched_hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn second_acquire_is_blocked_until_first_guard_drops() {
        let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        #[cfg(target_os = "macos")]
        let (_temp_dir, name) = {
            let dir = tempfile::tempdir().expect("tempdir for single-instance lock");
            let path = dir.path().join(format!(
                "single-instance-test-{}-{seq}-{unique}.lock",
                std::process::id()
            ));
            let lock_path = path
                .into_os_string()
                .into_string()
                .expect("utf8 lock path");
            (dir, lock_path)
        };

        #[cfg(not(target_os = "macos"))]
        let name = format!(
            "com.korvexor.gateway-desktop.test-{}-{seq}-{unique}",
            std::process::id()
        );

        let first = InstanceGuard::acquire_named(&name)
            .expect("first acquire should succeed")
            .expect("first instance should acquire lock");

        let second =
            InstanceGuard::acquire_named(&name).expect("second acquire check should succeed");
        assert!(second.is_none(), "second instance should be rejected");

        drop(first);

        let third = InstanceGuard::acquire_named(&name)
            .expect("acquire after drop should succeed")
            .expect("lock should be available after drop");
        drop(third);
    }

    #[test]
    fn instance_lock_name_resolves_for_current_platform() {
        let name = instance_lock_name().expect("instance lock name should resolve");
        assert!(name.contains(INSTANCE_NAME));
        #[cfg(target_os = "macos")]
        assert!(std::path::Path::new(&name).is_absolute());
    }
}
