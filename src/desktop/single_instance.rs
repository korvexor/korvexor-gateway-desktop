const INSTANCE_NAME: &str = "com.korvexor.gateway-desktop.single-instance";

pub struct InstanceGuard {
    _inner: single_instance::SingleInstance,
}

#[cfg(target_os = "macos")]
fn instance_lock_name() -> Result<String, String> {
    let path = std::env::temp_dir().join(format!("{INSTANCE_NAME}.lock"));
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
pub fn wake_existing_window() {
    #[cfg(windows)]
    {
        const SW_SHOW: i32 = 5;
        const SW_RESTORE: i32 = 9;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
            fn IsIconic(hwnd: isize) -> i32;
            fn SetForegroundWindow(hwnd: isize) -> i32;
        }

        let title: Vec<u16> = "Korvexor Gateway\0".encode_utf16().collect();
        // SAFETY: `title` is a valid NUL-terminated UTF-16 string.
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd != 0 {
                if IsIconic(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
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
