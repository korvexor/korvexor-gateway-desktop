use std::path::Path;

pub const WINDOWS_RUN_VALUE_NAME: &str = "KorvexorGatewayDesktop";
pub const MACOS_LAUNCH_AGENT_LABEL: &str = "com.korvexor.gateway-desktop";
pub const AUTOSTART_ARG: &str = "--autostart";
pub const UNAVAILABLE_REASON: &str = "仅安装版支持开机启动";

#[cfg(all(feature = "live", windows))]
const WINDOWS_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(all(feature = "live", windows))]
const WINDOWS_STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(all(feature = "live", windows))]
const WINDOWS_APPROVED_ENABLED: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutostartStatus {
    /// Not available (sandbox, debug build, or unsupported platform).
    Unavailable(String),
    /// Not registered for login startup.
    Disabled,
    /// Registered and active for login startup.
    Enabled,
    /// Present in Windows `Run` key, but disabled by user in Task Manager (`StartupApproved\Run`).
    DisabledBySystem,
}

impl AutostartStatus {
    pub fn is_available(&self) -> bool {
        !matches!(self, Self::Unavailable(_))
    }

    pub fn is_enabled(&self) -> bool {
        matches!(self, Self::Enabled)
    }
}

pub fn format_windows_run_command(executable: &Path) -> Result<String, String> {
    if !executable.is_absolute() {
        return Err("安装路径无效，无法配置开机启动".into());
    }
    let raw = executable
        .to_str()
        .ok_or("安装路径包含不支持的字符，无法配置开机启动")?;
    if raw.is_empty() || raw.contains('"') || raw.chars().any(|c| c.is_control()) {
        return Err("安装路径包含不支持的字符，无法配置开机启动".into());
    }
    Ok(format!("\"{raw}\" {AUTOSTART_ARG}"))
}

/// Inspects Windows `StartupApproved\Run` binary value.
/// Returns `Some(true)` if explicitly enabled (`0x02` / `0x06`),
/// `Some(false)` if disabled by user in Task Manager (`0x03` / `0x07`),
/// or `None` if absent/unrecognized.
pub fn parse_windows_startup_approved(bytes: &[u8]) -> Option<bool> {
    let first = *bytes.first()?;
    if bytes.len() < 4 {
        return None;
    }
    match first {
        0x02 | 0x06 => Some(true),
        0x03 | 0x07 => Some(false),
        _ => None,
    }
}

#[cfg(all(feature = "live", target_os = "macos"))]
pub fn build_macos_launch_agent_plist(executable: &Path) -> Result<Vec<u8>, String> {
    if !executable.is_absolute() {
        return Err("安装路径无效，无法配置开机启动".into());
    }
    let raw = executable
        .to_str()
        .ok_or("安装路径包含不支持的字符，无法配置开机启动")?;
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("安装路径包含不支持的字符，无法配置开机启动".into());
    }
    let mut dict = plist::Dictionary::new();
    dict.insert(
        "Label".into(),
        plist::Value::String(MACOS_LAUNCH_AGENT_LABEL.into()),
    );
    dict.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![
            plist::Value::String(raw.into()),
            plist::Value::String(AUTOSTART_ARG.into()),
        ]),
    );
    dict.insert("RunAtLoad".into(), plist::Value::Boolean(true));
    dict.insert(
        "ProcessType".into(),
        plist::Value::String("Interactive".into()),
    );

    let mut buf = Vec::new();
    plist::Value::Dictionary(dict)
        .to_writer_xml(&mut buf)
        .map_err(|_| "无法生成 macOS 开机启动配置".to_string())?;
    Ok(buf)
}

#[cfg(all(feature = "live", target_os = "macos"))]
pub fn parse_macos_launch_agent_executable(raw: &[u8]) -> Option<String> {
    let value = plist::Value::from_reader_xml(raw).ok()?;
    let dict = value.as_dictionary()?;
    if dict.get("Label").and_then(plist::Value::as_string) != Some(MACOS_LAUNCH_AGENT_LABEL) {
        return None;
    }
    if dict.get("RunAtLoad").and_then(plist::Value::as_boolean) != Some(true) {
        return None;
    }
    let args = dict.get("ProgramArguments").and_then(plist::Value::as_array)?;
    let exe = args.first().and_then(plist::Value::as_string)?;
    (!exe.is_empty()).then(|| exe.to_owned())
}

#[cfg(all(feature = "live", windows))]
mod imp {
    use super::*;
    use std::io::ErrorKind;
    use winreg::RegValue;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, RegType};
    use winreg::RegKey;

    fn canonical_command(executable: &Path) -> Result<String, String> {
        let resolved = executable
            .canonicalize()
            .unwrap_or_else(|_| executable.to_path_buf());
        // Strip extended-length `\\?\` prefix so Windows Run key stays clean and compatible.
        let stripped = resolved
            .to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
            .map(Path::new)
            .unwrap_or(resolved.as_path());
        format_windows_run_command(stripped)
    }

    fn read_run_value() -> Option<String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let run = hkcu.open_subkey_with_flags(WINDOWS_RUN_KEY, KEY_READ).ok()?;
        let val: String = run.get_value(WINDOWS_RUN_VALUE_NAME).ok()?;
        let trimmed = val.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    fn read_startup_approved() -> Option<bool> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu
            .open_subkey_with_flags(WINDOWS_STARTUP_APPROVED_KEY, KEY_READ)
            .ok()?;
        let raw = key.get_raw_value(WINDOWS_RUN_VALUE_NAME).ok()?;
        if raw.vtype != RegType::REG_BINARY {
            return None;
        }
        parse_windows_startup_approved(&raw.bytes)
    }

    pub(super) fn query(_executable: &Path) -> AutostartStatus {
        if read_run_value().is_none() {
            return AutostartStatus::Disabled;
        }
        if read_startup_approved() == Some(false) {
            return AutostartStatus::DisabledBySystem;
        }
        AutostartStatus::Enabled
    }

    pub(super) fn set(executable: &Path, enabled: bool) -> Result<AutostartStatus, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let cmd = canonical_command(executable)?;
            let (run, _) = hkcu
                .create_subkey(WINDOWS_RUN_KEY)
                .map_err(|_| "无法写入 Windows 开机启动注册表项".to_string())?;
            run.set_value(WINDOWS_RUN_VALUE_NAME, &cmd)
                .map_err(|_| "无法写入 Windows 开机启动注册表项".to_string())?;

            // If Task Manager previously marked this entry disabled, reset approval to enabled.
            if let Ok(approved) = hkcu.open_subkey_with_flags(WINDOWS_STARTUP_APPROVED_KEY, KEY_READ | KEY_WRITE)
                && approved.get_raw_value(WINDOWS_RUN_VALUE_NAME).is_ok()
            {
                let value = RegValue {
                    bytes: WINDOWS_APPROVED_ENABLED.to_vec().into(),
                    vtype: RegType::REG_BINARY,
                };
                let _ = approved.set_raw_value(WINDOWS_RUN_VALUE_NAME, &value);
            }
            Ok(query(executable))
        } else {
            if let Ok(run) = hkcu.open_subkey_with_flags(WINDOWS_RUN_KEY, KEY_WRITE) {
                if let Err(err) = run.delete_value(WINDOWS_RUN_VALUE_NAME)
                    && err.kind() != ErrorKind::NotFound
                {
                    return Err("无法移除 Windows 开机启动注册表项".into());
                }
            }
            if let Ok(approved) =
                hkcu.open_subkey_with_flags(WINDOWS_STARTUP_APPROVED_KEY, KEY_WRITE)
            {
                let _ = approved.delete_value(WINDOWS_RUN_VALUE_NAME);
            }
            Ok(AutostartStatus::Disabled)
        }
    }

    pub(super) fn reconcile(executable: &Path, desired_enabled: bool) -> AutostartStatus {
        let current = query(executable);
        if !desired_enabled {
            return current;
        }
        match current {
            AutostartStatus::DisabledBySystem => {
                // Respect user's explicit disable in Windows Task Manager.
                AutostartStatus::DisabledBySystem
            }
            AutostartStatus::Enabled => {
                // Self-heal if installation path changed after reinstall/upgrade.
                if let Ok(expected) = canonical_command(executable)
                    && read_run_value().as_deref() != Some(expected.as_str())
                {
                    return set(executable, true).unwrap_or(AutostartStatus::Enabled);
                }
                AutostartStatus::Enabled
            }
            AutostartStatus::Disabled => set(executable, true).unwrap_or(AutostartStatus::Disabled),
            other => other,
        }
    }
}

#[cfg(all(feature = "live", target_os = "macos"))]
mod imp {
    use super::*;
    use crate::configuration::atomic_write;
    use crate::desktop::paths;
    use std::fs;
    use std::io::ErrorKind;
    use std::path::PathBuf;

    fn agent_path() -> Result<PathBuf, String> {
        Ok(paths::home_dir()?
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{MACOS_LAUNCH_AGENT_LABEL}.plist")))
    }

    fn canonical_exe(executable: &Path) -> PathBuf {
        executable
            .canonicalize()
            .unwrap_or_else(|_| executable.to_path_buf())
    }

    fn read_agent_executable() -> Option<String> {
        let path = agent_path().ok()?;
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return None;
        }
        let raw = fs::read(&path).ok()?;
        parse_macos_launch_agent_executable(&raw)
    }

    pub(super) fn query(_executable: &Path) -> AutostartStatus {
        if read_agent_executable().is_some() {
            AutostartStatus::Enabled
        } else {
            AutostartStatus::Disabled
        }
    }

    pub(super) fn set(executable: &Path, enabled: bool) -> Result<AutostartStatus, String> {
        let path = agent_path()?;
        if enabled {
            let parent = path
                .parent()
                .ok_or("无法定位 macOS LaunchAgents 目录".to_string())?;
            fs::create_dir_all(parent)
                .map_err(|_| "无法创建 macOS LaunchAgents 目录".to_string())?;
            if let Ok(meta) = fs::symlink_metadata(&path)
                && (meta.is_dir() || meta.file_type().is_symlink())
            {
                return Err("macOS 开机启动配置文件路径异常".into());
            }
            let resolved = canonical_exe(executable);
            let bytes = build_macos_launch_agent_plist(&resolved)?;
            atomic_write(&path, &bytes)?;
            Ok(AutostartStatus::Enabled)
        } else {
            match fs::remove_file(&path) {
                Ok(()) => Ok(AutostartStatus::Disabled),
                Err(err) if err.kind() == ErrorKind::NotFound => Ok(AutostartStatus::Disabled),
                Err(_) => Err("无法移除 macOS 开机启动配置".into()),
            }
        }
    }

    pub(super) fn reconcile(executable: &Path, desired_enabled: bool) -> AutostartStatus {
        let current = query(executable);
        if !desired_enabled {
            return current;
        }
        let resolved = canonical_exe(executable);
        let expected = resolved.to_str();
        match current {
            AutostartStatus::Enabled => {
                if expected.is_some() && read_agent_executable().as_deref() != expected {
                    return set(executable, true).unwrap_or(AutostartStatus::Enabled);
                }
                AutostartStatus::Enabled
            }
            AutostartStatus::Disabled => set(executable, true).unwrap_or(AutostartStatus::Disabled),
            other => other,
        }
    }
}

pub fn query_autostart(installed_executable: Option<&Path>) -> AutostartStatus {
    let Some(executable) = installed_executable else {
        return AutostartStatus::Unavailable(UNAVAILABLE_REASON.into());
    };
    #[cfg(all(feature = "live", any(windows, target_os = "macos")))]
    {
        imp::query(executable)
    }
    #[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
    {
        let _ = executable;
        AutostartStatus::Unavailable(UNAVAILABLE_REASON.into())
    }
}

pub fn set_autostart(
    installed_executable: Option<&Path>,
    enabled: bool,
) -> Result<AutostartStatus, String> {
    let Some(executable) = installed_executable else {
        return Err(UNAVAILABLE_REASON.into());
    };
    #[cfg(all(feature = "live", any(windows, target_os = "macos")))]
    {
        imp::set(executable, enabled)
    }
    #[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
    {
        let _ = (executable, enabled);
        Err(UNAVAILABLE_REASON.into())
    }
}

pub fn reconcile_autostart(
    installed_executable: Option<&Path>,
    desired_enabled: bool,
) -> AutostartStatus {
    let Some(executable) = installed_executable else {
        return AutostartStatus::Unavailable(UNAVAILABLE_REASON.into());
    };
    #[cfg(all(feature = "live", any(windows, target_os = "macos")))]
    {
        imp::reconcile(executable, desired_enabled)
    }
    #[cfg(not(all(feature = "live", any(windows, target_os = "macos"))))]
    {
        let _ = (executable, desired_enabled);
        AutostartStatus::Unavailable(UNAVAILABLE_REASON.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_run_command_quotes_spaces_and_rejects_unsafe_paths() {
        #[cfg(windows)]
        let valid = Path::new(r"C:\Program Files\Korvexor Gateway\korvexor-gateway-desktop.exe");
        #[cfg(not(windows))]
        let valid = Path::new("/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway-desktop");

        let cmd = format_windows_run_command(valid).expect("valid absolute path");
        assert!(cmd.starts_with('"'));
        assert!(cmd.ends_with("\" --autostart"));

        assert!(format_windows_run_command(Path::new("relative/korvexor.exe")).is_err());
        #[cfg(windows)]
        assert!(
            format_windows_run_command(Path::new(r#"C:\Bad"Path\korvexor.exe"#)).is_err()
        );
    }

    #[test]
    fn startup_approved_parser_distinguishes_enabled_and_disabled() {
        assert_eq!(
            parse_windows_startup_approved(&[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(true)
        );
        assert_eq!(
            parse_windows_startup_approved(&[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(true)
        );
        assert_eq!(
            parse_windows_startup_approved(&[0x03, 0, 0, 0, 0x10, 0x20, 0, 0, 0, 0, 0, 0]),
            Some(false)
        );
        assert_eq!(
            parse_windows_startup_approved(&[0x07, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(false)
        );
        assert_eq!(parse_windows_startup_approved(&[]), None);
        assert_eq!(parse_windows_startup_approved(&[0x03, 0]), None);
        assert_eq!(parse_windows_startup_approved(&[0x99, 0, 0, 0]), None);
    }

    #[cfg(all(feature = "live", target_os = "macos"))]
    #[test]
    fn macos_launch_agent_plist_roundtrips() {
        let exe = Path::new(
            "/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway-desktop",
        );
        let xml = build_macos_launch_agent_plist(exe).expect("plist xml");
        assert_eq!(
            parse_macos_launch_agent_executable(&xml).as_deref(),
            Some("/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway-desktop")
        );
    }

    #[test]
    fn unavailable_when_not_installed() {
        assert_eq!(
            query_autostart(None),
            AutostartStatus::Unavailable(UNAVAILABLE_REASON.into())
        );
        assert!(set_autostart(None, true).is_err());
        assert_eq!(
            reconcile_autostart(None, true),
            AutostartStatus::Unavailable(UNAVAILABLE_REASON.into())
        );
    }
}
