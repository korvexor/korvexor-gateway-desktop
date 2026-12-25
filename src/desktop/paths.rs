use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Stable reverse-DNS identifier retained for OS credentials, macOS CFBundleIdentifier,
/// single-instance mutex naming, and legacy v0.4.0 data directory migration.
pub const APP_IDENTIFIER: &str = "com.korvexor.gateway-desktop";

/// Unified runtime data root folder name (`%LOCALAPPDATA%\korvexor` on Windows,
/// `~/Library/Application Support/korvexor` on macOS).
pub const DATA_DIR_NAME: &str = "korvexor";

const MIGRATABLE_FILES: &[&str] = &[
    "settings.json",
    "codex-lifecycle.json",
    "claude-lifecycle.json",
    "claude-code-lifecycle.json",
    "cursor-lifecycle.json",
    "opencode-lifecycle.json",
    "Korvexor-Claude-3P.json",
    "claude-windows-policy.json",
];

/// One-time migration sentinel stored inside the whitelisted `cache/` directory so
/// deleted recovery/profile files in `korvexor/` are never resurrected on later launches.
const LEGACY_MIGRATION_SENTINEL: &str = ".legacy-migration-v05";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub copied_files: Vec<String>,
}

pub fn resolve_windows_data_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join(DATA_DIR_NAME)
}

pub fn resolve_macos_data_dir(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(DATA_DIR_NAME)
}

pub fn resolve_windows_app_data_dir(local_app_data: &Path) -> PathBuf {
    resolve_windows_data_dir(local_app_data)
}

pub fn resolve_windows_local_app_data_dir(local_app_data: &Path) -> PathBuf {
    resolve_windows_data_dir(local_app_data)
}

pub fn resolve_macos_app_data_dir(home: &Path) -> PathBuf {
    resolve_macos_data_dir(home)
}

pub fn resolve_legacy_windows_roaming_dir(roaming_app_data: &Path) -> PathBuf {
    roaming_app_data.join(APP_IDENTIFIER)
}

pub fn resolve_legacy_windows_local_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join(APP_IDENTIFIER)
}

pub fn resolve_legacy_macos_app_data_dir(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_IDENTIFIER)
}

fn parse_absolute_path(value: &OsStr) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).and_then(|value| parse_absolute_path(&value))
}

pub fn home_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(dir) = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(dir);
        }
        if let Some(dir) = env_path("USERPROFILE") {
            return Ok(dir);
        }
        Err("无法定位用户主目录".into())
    }

    #[cfg(not(windows))]
    {
        if let Some(dir) = env_path("HOME") {
            return Ok(dir);
        }
        #[cfg(feature = "desktop")]
        if let Some(dir) = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(dir);
        }
        Err("无法定位用户主目录".into())
    }
}

/// Unified runtime data root directory for all Korvexor Gateway Desktop state:
/// - Windows: `%LOCALAPPDATA%\korvexor`
/// - macOS: `~/Library/Application Support/korvexor`
/// - Other Unix: `$XDG_DATA_HOME/korvexor` or `~/.local/share/korvexor`
pub fn data_root_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(local) = directories::BaseDirs::new()
            .map(|dirs| dirs.data_local_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(resolve_windows_data_dir(&local));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            return Ok(resolve_windows_data_dir(&local));
        }
        Err("无法定位应用数据目录".into())
    }

    #[cfg(target_os = "macos")]
    {
        Ok(resolve_macos_data_dir(&home_dir()?))
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(xdg) = env_path("XDG_DATA_HOME") {
            return Ok(xdg.join(DATA_DIR_NAME));
        }
        #[cfg(feature = "desktop")]
        if let Some(dirs) = directories::BaseDirs::new()
            && dirs.data_dir().is_absolute()
        {
            return Ok(dirs.data_dir().join(DATA_DIR_NAME));
        }
        Ok(home_dir()?.join(".local").join("share").join(DATA_DIR_NAME))
    }
}

pub fn app_data_dir() -> Result<PathBuf, String> {
    data_root_dir()
}

pub fn app_local_data_dir() -> Result<PathBuf, String> {
    data_root_dir()
}

pub fn logs_dir() -> Result<PathBuf, String> {
    Ok(data_root_dir()?.join("logs"))
}

pub fn downloads_dir() -> Result<PathBuf, String> {
    Ok(data_root_dir()?.join("downloads"))
}

pub fn download_dir() -> Result<PathBuf, String> {
    downloads_dir()
}

pub fn updates_staging_dir() -> Result<PathBuf, String> {
    Ok(data_root_dir()?.join("updates"))
}

pub fn cache_dir() -> Result<PathBuf, String> {
    Ok(data_root_dir()?.join("cache"))
}

/// Resolves the Windows system root directory (`C:\Windows`) directly via
/// `GetSystemWindowsDirectoryW` instead of the mutable `SystemRoot` environment variable.
#[cfg(windows)]
pub fn system_windows_dir() -> Result<PathBuf, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }

    let mut buffer = vec![0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 {
        return Err("无法定位 Windows 系统目录".into());
    }
    let final_len = if (len as usize) >= buffer.len() {
        buffer.resize(len as usize + 1, 0);
        let retry =
            unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
        if retry == 0 || (retry as usize) >= buffer.len() {
            return Err("无法定位 Windows 系统目录".into());
        }
        retry as usize
    } else {
        len as usize
    };
    let path = PathBuf::from(OsString::from_wide(&buffer[..final_len]));
    if !path.is_absolute() {
        return Err("无法定位 Windows 系统目录".into());
    }
    Ok(path)
}

pub fn legacy_app_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(roaming) = directories::BaseDirs::new()
            .map(|dirs| dirs.data_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(resolve_legacy_windows_roaming_dir(&roaming));
        }
        if let Some(roaming) = env_path("APPDATA") {
            return Ok(resolve_legacy_windows_roaming_dir(&roaming));
        }
        Err("无法定位旧版应用数据目录".into())
    }

    #[cfg(target_os = "macos")]
    {
        Ok(resolve_legacy_macos_app_data_dir(&home_dir()?))
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(xdg) = env_path("XDG_DATA_HOME") {
            return Ok(xdg.join(APP_IDENTIFIER));
        }
        #[cfg(feature = "desktop")]
        if let Some(dirs) = directories::BaseDirs::new()
            && dirs.data_dir().is_absolute()
        {
            return Ok(dirs.data_dir().join(APP_IDENTIFIER));
        }
        Ok(home_dir()?.join(".local").join("share").join(APP_IDENTIFIER))
    }
}

pub fn legacy_app_local_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(local) = directories::BaseDirs::new()
            .map(|dirs| dirs.data_local_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(resolve_legacy_windows_local_dir(&local));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            return Ok(resolve_legacy_windows_local_dir(&local));
        }
        Err("无法定位旧版应用本地数据目录".into())
    }

    #[cfg(not(windows))]
    {
        legacy_app_data_dir()
    }
}

fn is_plain_dir(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

fn is_plain_file(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

fn write_migration_sentinel(target_root: &Path) {
    let cache_dir = target_root.join("cache");
    if fs::create_dir_all(&cache_dir).is_err() || !is_plain_dir(&cache_dir) {
        return;
    }
    let sentinel = cache_dir.join(LEGACY_MIGRATION_SENTINEL);
    if fs::symlink_metadata(&sentinel).is_ok() {
        return;
    }
    if let Ok(mut file) = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&sentinel)
    {
        let _ = file.write_all(b"v0.5.0\n").and_then(|_| file.sync_all());
    }
}

/// Safely migrates known v0.4.0 state files (`settings.json`, `*-lifecycle.json`,
/// `Korvexor-Claude-3P.json`, `claude-windows-policy.json`) from legacy
/// `com.korvexor.gateway-desktop` directories into `target_root`.
///
/// - Guarded by a one-time sentinel (`<target_root>/cache/.legacy-migration-v05`) so
///   files deleted later in `target_root` are never resurrected.
/// - Removes migrated plain source files from the legacy directory after durable
///   write + `sync_all()` so stale legacy policy/profile/lifecycle files do not block
///   MSI uninstall cleanup.
/// - Never overwrites existing files in `target_root`, ignores symlinks/reparse points,
///   and never fails startup if legacy directories are missing or unreadable.
pub fn migrate_legacy_data_between(
    legacy_roaming: Option<&Path>,
    legacy_local: Option<&Path>,
    target_root: &Path,
) -> MigrationReport {
    let mut report = MigrationReport::default();
    let sentinel = target_root.join("cache").join(LEGACY_MIGRATION_SENTINEL);
    if fs::symlink_metadata(&sentinel).is_ok() {
        return report;
    }

    let mut sources: Vec<&Path> = Vec::new();
    if let Some(dir) = legacy_roaming
        && dir != target_root
        && is_plain_dir(dir)
    {
        sources.push(dir);
    }
    if let Some(dir) = legacy_local
        && dir != target_root
        && !sources.contains(&dir)
        && is_plain_dir(dir)
    {
        sources.push(dir);
    }
    if sources.is_empty() {
        return report;
    }

    let mut target_ready = is_plain_dir(target_root);
    let mut all_migrated_cleanly = true;
    for filename in MIGRATABLE_FILES {
        let dest = target_root.join(filename);
        let matching_sources: Vec<PathBuf> = sources
            .iter()
            .map(|dir| dir.join(filename))
            .filter(|candidate| is_plain_file(candidate))
            .collect();
        if matching_sources.is_empty() {
            continue;
        }
        if fs::symlink_metadata(&dest).is_ok() {
            // Target already has an authoritative copy; remove stale legacy copies so
            // they cannot resurrect or block MSI uninstall whitelist checks.
            for legacy_src in &matching_sources {
                if is_plain_file(legacy_src) {
                    let _ = fs::remove_file(legacy_src);
                }
            }
            continue;
        }
        let primary_src = &matching_sources[0];
        let Ok(bytes) = fs::read(primary_src) else {
            all_migrated_cleanly = false;
            continue;
        };
        if !target_ready {
            if fs::create_dir_all(target_root).is_err() || !is_plain_dir(target_root) {
                return report;
            }
            target_ready = true;
        }
        let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(&dest) else {
            all_migrated_cleanly = false;
            continue;
        };
        let write_ok = file.write_all(&bytes).and_then(|_| file.sync_all()).is_ok();
        drop(file);
        if write_ok {
            report.copied_files.push((*filename).to_string());
            for legacy_src in &matching_sources {
                if is_plain_file(legacy_src) {
                    let _ = fs::remove_file(legacy_src);
                }
            }
        } else {
            let _ = fs::remove_file(&dest);
            all_migrated_cleanly = false;
        }
    }

    if all_migrated_cleanly {
        write_migration_sentinel(target_root);
    }
    report
}

/// Best-effort one-time startup migration from legacy `com.korvexor.gateway-desktop`
/// directories into the unified `korvexor` data root. Only call in live (non-sandbox) mode.
pub fn migrate_legacy_data_if_needed() -> MigrationReport {
    let Ok(target_root) = data_root_dir() else {
        return MigrationReport::default();
    };
    let legacy_roaming = legacy_app_data_dir().ok();
    let legacy_local = legacy_app_local_data_dir().ok();
    migrate_legacy_data_between(
        legacy_roaming.as_deref(),
        legacy_local.as_deref(),
        &target_root,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_data_dirs_unify_under_local_korvexor() {
        let local = Path::new(r"C:\Users\Alice\AppData\Local");
        let expected = local.join("korvexor");
        assert_eq!(resolve_windows_data_dir(local), expected);
        assert_eq!(resolve_windows_app_data_dir(local), expected);
        assert_eq!(resolve_windows_local_app_data_dir(local), expected);
    }

    #[test]
    fn macos_data_dir_unifies_under_korvexor() {
        let home = Path::new("/Users/alice");
        let expected = home
            .join("Library")
            .join("Application Support")
            .join("korvexor");
        assert_eq!(resolve_macos_data_dir(home), expected);
        assert_eq!(resolve_macos_app_data_dir(home), expected);
    }

    #[test]
    fn legacy_dir_resolvers_retain_v040_identifier() {
        let roaming = Path::new(r"C:\Users\Alice\AppData\Roaming");
        let local = Path::new(r"C:\Users\Alice\AppData\Local");
        assert_eq!(
            resolve_legacy_windows_roaming_dir(roaming),
            roaming.join("com.korvexor.gateway-desktop")
        );
        assert_eq!(
            resolve_legacy_windows_local_dir(local),
            local.join("com.korvexor.gateway-desktop")
        );
        assert_eq!(
            resolve_legacy_macos_app_data_dir(Path::new("/Users/alice")),
            Path::new("/Users/alice")
                .join("Library")
                .join("Application Support")
                .join("com.korvexor.gateway-desktop")
        );
    }

    #[test]
    fn parse_absolute_path_rejects_empty_and_relative_paths() {
        assert_eq!(parse_absolute_path(OsStr::new("")), None);
        assert_eq!(parse_absolute_path(OsStr::new("relative/dir")), None);
        assert_eq!(parse_absolute_path(OsStr::new(".")), None);

        #[cfg(windows)]
        let absolute = OsStr::new(r"C:\Users\Alice\AppData\Local");
        #[cfg(not(windows))]
        let absolute = OsStr::new("/Users/alice");
        assert_eq!(parse_absolute_path(absolute), Some(PathBuf::from(absolute)));
    }

    #[test]
    fn runtime_dirs_all_live_under_unified_korvexor_root() {
        let home = home_dir().expect("home_dir should resolve");
        assert!(home.is_absolute());

        let root = data_root_dir().expect("data_root_dir should resolve");
        let app_data = app_data_dir().expect("app_data_dir should resolve");
        let app_local = app_local_data_dir().expect("app_local_data_dir should resolve");
        assert!(root.is_absolute());
        assert_eq!(root, app_data);
        assert_eq!(root, app_local);
        assert_eq!(
            root.file_name().and_then(|name| name.to_str()),
            Some(DATA_DIR_NAME)
        );

        assert_eq!(logs_dir().expect("logs_dir"), root.join("logs"));
        assert_eq!(downloads_dir().expect("downloads_dir"), root.join("downloads"));
        assert_eq!(download_dir().expect("download_dir"), root.join("downloads"));
        assert_eq!(
            updates_staging_dir().expect("updates_staging_dir"),
            root.join("updates")
        );
        assert_eq!(cache_dir().expect("cache_dir"), root.join("cache"));

        #[cfg(windows)]
        {
            let sys = system_windows_dir().expect("GetSystemWindowsDirectoryW should resolve");
            assert!(sys.is_absolute());
            assert!(sys.join("System32").is_dir());
        }
    }

    #[test]
    fn legacy_migration_copies_known_files_without_overwriting_existing() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy_roaming = tmp.path().join("roaming").join(APP_IDENTIFIER);
        let legacy_local = tmp.path().join("local").join(APP_IDENTIFIER);
        let target = tmp.path().join("local").join(DATA_DIR_NAME);

        fs::create_dir_all(&legacy_roaming).unwrap();
        fs::create_dir_all(&legacy_local).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(
            legacy_roaming.join("settings.json"),
            br#"{"launch_on_startup":true}"#,
        )
        .unwrap();
        fs::write(
            legacy_roaming.join("codex-lifecycle.json"),
            br#"{"phase":"idle"}"#,
        )
        .unwrap();
        fs::write(
            legacy_roaming.join("Korvexor-Claude-3P.json"),
            br#"{"profile":"claude"}"#,
        )
        .unwrap();
        fs::write(
            legacy_roaming.join("claude-windows-policy.json"),
            br#"{"policy":"claude"}"#,
        )
        .unwrap();
        fs::write(
            legacy_local.join("cursor-lifecycle.json"),
            br#"{"phase":"idle","from":"local"}"#,
        )
        .unwrap();
        // Unknown files must NOT be migrated or deleted.
        fs::write(legacy_roaming.join("unrelated.txt"), b"ignore me").unwrap();
        // Existing file in target must NEVER be overwritten.
        fs::write(
            target.join("claude-lifecycle.json"),
            br#"{"phase":"idle","existing":true}"#,
        )
        .unwrap();
        fs::write(
            legacy_roaming.join("claude-lifecycle.json"),
            br#"{"phase":"idle","existing":false}"#,
        )
        .unwrap();

        let report = migrate_legacy_data_between(
            Some(&legacy_roaming),
            Some(&legacy_local),
            &target,
        );

        assert_eq!(
            report.copied_files,
            vec![
                "settings.json".to_string(),
                "codex-lifecycle.json".to_string(),
                "cursor-lifecycle.json".to_string(),
                "Korvexor-Claude-3P.json".to_string(),
                "claude-windows-policy.json".to_string(),
            ]
        );
        assert_eq!(
            fs::read_to_string(target.join("settings.json")).unwrap(),
            r#"{"launch_on_startup":true}"#
        );
        assert_eq!(
            fs::read_to_string(target.join("codex-lifecycle.json")).unwrap(),
            r#"{"phase":"idle"}"#
        );
        assert_eq!(
            fs::read_to_string(target.join("cursor-lifecycle.json")).unwrap(),
            r#"{"phase":"idle","from":"local"}"#
        );
        assert_eq!(
            fs::read_to_string(target.join("claude-lifecycle.json")).unwrap(),
            r#"{"phase":"idle","existing":true}"#
        );
        assert!(!target.join("unrelated.txt").exists());
        assert!(legacy_roaming.join("unrelated.txt").exists());

        // Migrated legacy source files must be removed so uninstall cleanup isn't blocked.
        assert!(!legacy_roaming.join("settings.json").exists());
        assert!(!legacy_roaming.join("codex-lifecycle.json").exists());
        assert!(!legacy_roaming.join("claude-lifecycle.json").exists());
        assert!(!legacy_roaming.join("Korvexor-Claude-3P.json").exists());
        assert!(!legacy_roaming.join("claude-windows-policy.json").exists());
        assert!(!legacy_local.join("cursor-lifecycle.json").exists());

        // One-time sentinel inside whitelisted cache/ directory must exist.
        assert!(target.join("cache").join(LEGACY_MIGRATION_SENTINEL).is_file());

        // Deleting migrated files in target (even if a stale copy somehow remained in legacy)
        // must NEVER resurrect them on a subsequent startup.
        fs::remove_file(target.join("Korvexor-Claude-3P.json")).unwrap();
        fs::remove_file(target.join("claude-windows-policy.json")).unwrap();
        fs::write(
            legacy_roaming.join("Korvexor-Claude-3P.json"),
            br#"{"stale":"should-not-resurrect"}"#,
        )
        .unwrap();

        let second = migrate_legacy_data_between(
            Some(&legacy_roaming),
            Some(&legacy_local),
            &target,
        );
        assert!(second.copied_files.is_empty());
        assert!(!target.join("Korvexor-Claude-3P.json").exists());
        assert!(!target.join("claude-windows-policy.json").exists());
    }

    #[test]
    fn legacy_migration_is_noop_when_legacy_dirs_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let missing_roaming = tmp.path().join("missing-roaming");
        let missing_local = tmp.path().join("missing-local");
        let target = tmp.path().join("korvexor");

        let report = migrate_legacy_data_between(
            Some(&missing_roaming),
            Some(&missing_local),
            &target,
        );
        assert!(report.copied_files.is_empty());
        assert!(!target.exists());
    }
}
