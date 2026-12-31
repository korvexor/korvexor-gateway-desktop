use crate::configuration::atomic_write;
use crate::desktop::paths;
use crate::ui::i18n::Locale;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
pub const SETTINGS_FILENAME: &str = "settings.json";
pub const AUTO_CHECK_INTERVAL_SECS: u64 = 4 * 60 * 60;

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub auto_check_updates: bool,
    pub auto_download_updates: bool,
    pub skipped_version: Option<String>,
    pub last_update_check_unix: u64,
    pub launch_on_startup: bool,
    pub start_minimized_on_autostart: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    pub show_claude_desktop: bool,
    #[serde(default)]
    pub locale: Option<Locale>,
    #[serde(default = "default_true")]
    pub diagnostics_auto_upload: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            auto_check_updates: true,
            auto_download_updates: true,
            skipped_version: None,
            last_update_check_unix: 0,
            launch_on_startup: false,
            start_minimized_on_autostart: true,
            close_to_tray: true,
            show_claude_desktop: false,
            locale: None,
            diagnostics_auto_upload: true,
        }
    }
}

impl AppSettings {
    pub fn normalized(&self) -> Self {
        let skipped = self
            .skipped_version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            auto_check_updates: self.auto_check_updates,
            auto_download_updates: self.auto_download_updates,
            skipped_version: skipped,
            last_update_check_unix: self.last_update_check_unix,
            launch_on_startup: self.launch_on_startup,
            start_minimized_on_autostart: self.start_minimized_on_autostart,
            close_to_tray: self.close_to_tray,
            show_claude_desktop: self.show_claude_desktop,
            locale: self.locale,
            diagnostics_auto_upload: self.diagnostics_auto_upload,
        }
    }

    pub fn effective_locale(&self) -> Locale {
        self.locale.unwrap_or_else(Locale::detect_system)
    }

    pub fn is_version_skipped(&self, version: &str) -> bool {
        self.skipped_version
            .as_deref()
            .is_some_and(|skipped| skipped.trim() == version.trim())
    }

    pub fn should_auto_check(&self, now_unix: u64, interval_secs: u64) -> bool {
        if !self.auto_check_updates {
            return false;
        }
        if self.last_update_check_unix == 0 || now_unix < self.last_update_check_unix {
            return true;
        }
        now_unix.saturating_sub(self.last_update_check_unix) >= interval_secs
    }
}

pub fn load_settings_from_dir(dir: &Path) -> AppSettings {
    let path = dir.join(SETTINGS_FILENAME);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return AppSettings::default();
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return AppSettings::default();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return AppSettings::default();
    };
    serde_json::from_str::<AppSettings>(&raw)
        .map(|s| s.normalized())
        .unwrap_or_default()
}

pub fn save_settings_to_dir(dir: &Path, settings: &AppSettings) -> Result<AppSettings, String> {
    fs::create_dir_all(dir).map_err(|_| "无法创建应用设置目录".to_string())?;
    let dir_meta = fs::symlink_metadata(dir).map_err(|_| "无法读取应用设置目录".to_string())?;
    if !dir_meta.is_dir() || dir_meta.file_type().is_symlink() {
        return Err("应用设置目录不安全，已取消保存".into());
    }
    let path = dir.join(SETTINGS_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&path)
        && (meta.is_dir() || meta.file_type().is_symlink())
    {
        return Err("应用设置文件路径不安全，已取消保存".into());
    }
    let normalized = settings.normalized();
    let encoded =
        serde_json::to_vec_pretty(&normalized).map_err(|_| "无法序列化应用设置".to_string())?;
    atomic_write(&path, &encoded)?;
    Ok(normalized)
}

pub fn load_settings(sandbox: bool) -> AppSettings {
    if sandbox {
        return AppSettings::default();
    }
    match paths::app_data_dir() {
        Ok(dir) => load_settings_from_dir(&dir),
        Err(_) => AppSettings::default(),
    }
}

pub fn save_settings(sandbox: bool, settings: &AppSettings) -> Result<AppSettings, String> {
    let normalized = settings.normalized();
    if sandbox {
        return Ok(normalized);
    }
    let dir = paths::app_data_dir()?;
    save_settings_to_dir(&dir, &normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_corrupt_settings_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_settings_from_dir(dir.path()), AppSettings::default());

        fs::write(dir.path().join(SETTINGS_FILENAME), b"{broken json").unwrap();
        assert_eq!(load_settings_from_dir(dir.path()), AppSettings::default());
    }

    #[test]
    fn save_and_load_roundtrip_normalizes_fields() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings {
            schema_version: 99,
            auto_check_updates: false,
            auto_download_updates: false,
            skipped_version: Some("  0.4.1  ".into()),
            last_update_check_unix: 1_700_000_000,
            launch_on_startup: true,
            start_minimized_on_autostart: false,
            close_to_tray: false,
            show_claude_desktop: true,
            locale: Some(Locale::EnUs),
            diagnostics_auto_upload: true,
        };
        let saved = save_settings_to_dir(dir.path(), &settings).expect("save ok");
        assert_eq!(saved.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(saved.skipped_version.as_deref(), Some("0.4.1"));

        let loaded = load_settings_from_dir(dir.path());
        assert_eq!(loaded, saved);

        // Blank skipped_version normalizes to None.
        let cleared = save_settings_to_dir(
            dir.path(),
            &AppSettings {
                skipped_version: Some("   ".into()),
                ..saved
            },
        )
        .expect("clear ok");
        assert_eq!(cleared.skipped_version, None);
    }

    #[test]
    fn partial_json_fills_new_fields_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILENAME),
            br#"{"launch_on_startup": true}"#,
        )
        .unwrap();
        let loaded = load_settings_from_dir(dir.path());
        assert!(loaded.launch_on_startup);
        assert!(loaded.auto_check_updates);
        assert!(loaded.auto_download_updates);
        assert!(loaded.start_minimized_on_autostart);
        assert!(loaded.close_to_tray);
        assert!(!loaded.show_claude_desktop);
        assert_eq!(loaded.locale, None);
        assert!(loaded.diagnostics_auto_upload);
        assert_eq!(loaded.effective_locale(), Locale::detect_system());

        // Explicit opt-out persists cleanly.
        fs::write(
            dir.path().join(SETTINGS_FILENAME),
            br#"{"diagnostics_auto_upload": false}"#,
        )
        .unwrap();
        let opted_out = load_settings_from_dir(dir.path());
        assert!(!opted_out.diagnostics_auto_upload);
    }

    #[test]
    fn explicit_locale_overrides_system_detection_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings {
            locale: Some(Locale::EnUs),
            ..AppSettings::default()
        };
        assert_eq!(settings.effective_locale(), Locale::EnUs);
        save_settings_to_dir(dir.path(), &settings).expect("save ok");
        let loaded = load_settings_from_dir(dir.path());
        assert_eq!(loaded.locale, Some(Locale::EnUs));
        assert_eq!(loaded.effective_locale(), Locale::EnUs);
    }

    #[test]
    fn auto_check_interval_and_skip_rules() {
        let mut settings = AppSettings::default();
        assert!(settings.should_auto_check(1_700_000_000, AUTO_CHECK_INTERVAL_SECS));

        settings.last_update_check_unix = 1_700_000_000;
        assert!(!settings.should_auto_check(1_700_000_100, AUTO_CHECK_INTERVAL_SECS));
        assert!(settings.should_auto_check(
            1_700_000_000 + AUTO_CHECK_INTERVAL_SECS,
            AUTO_CHECK_INTERVAL_SECS
        ));

        settings.auto_check_updates = false;
        assert!(!settings.should_auto_check(
            1_700_000_000 + AUTO_CHECK_INTERVAL_SECS * 10,
            AUTO_CHECK_INTERVAL_SECS
        ));

        settings.skipped_version = Some("0.4.1".into());
        assert!(settings.is_version_skipped("0.4.1"));
        assert!(!settings.is_version_skipped("0.4.2"));
    }

    #[test]
    fn sandbox_settings_do_not_touch_live_appdata() {
        let custom = AppSettings {
            launch_on_startup: true,
            ..AppSettings::default()
        };
        let saved = save_settings(true, &custom).expect("sandbox save ok");
        assert!(saved.launch_on_startup);
        assert_eq!(load_settings(true), AppSettings::default());
    }
}
