use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en-US")]
    EnUs,
}

impl Locale {
    /// Parses a BCP-47 / POSIX locale tag (e.g. `"zh-CN"`, `"zh_TW.UTF-8"`, `"en-US"`).
    /// Any tag starting with `"zh"` (case-insensitive) resolves to `Locale::ZhCn`;
    /// everything else resolves to `Locale::EnUs`.
    pub fn from_locale_tag(tag: &str) -> Self {
        let trimmed = tag.trim();
        if trimmed.len() >= 2 && trimmed[..2].eq_ignore_ascii_case("zh") {
            Self::ZhCn
        } else {
            Self::EnUs
        }
    }

    pub fn detect_system() -> Self {
        #[cfg(windows)]
        {
            if let Some(tag) = detect_windows_locale() {
                return Self::from_locale_tag(&tag);
            }
            Self::EnUs
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(tag) = detect_env_locale(&["LC_ALL", "LANG"]) {
                return Self::from_locale_tag(&tag);
            }
            if let Some(tag) = detect_macos_apple_locale() {
                return Self::from_locale_tag(&tag);
            }
            Self::EnUs
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            if let Some(tag) = detect_env_locale(&["LC_ALL", "LC_MESSAGES", "LANG"]) {
                return Self::from_locale_tag(&tag);
            }
            Self::EnUs
        }
    }

    pub const fn t(self, zh: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::ZhCn => zh,
            Self::EnUs => en,
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        }
    }

    pub const fn is_en(self) -> bool {
        matches!(self, Self::EnUs)
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }

    pub const fn short_toggle_label(self) -> &'static str {
        match self {
            Self::ZhCn => "EN",
            Self::EnUs => "中",
        }
    }
}

#[cfg(windows)]
fn detect_windows_locale() -> Option<String> {
    const LOCALE_NAME_MAX_LENGTH: usize = 85;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }

    let mut buf = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: `buf` is a valid writable UTF-16 buffer of length `LOCALE_NAME_MAX_LENGTH`.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return None;
    }
    let slice_len = ((len as usize) - 1).min(buf.len());
    let tag = String::from_utf16_lossy(&buf[..slice_len]);
    let trimmed = tag.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(not(windows))]
fn detect_env_locale(keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("c")
                && !trimmed.eq_ignore_ascii_case("posix")
                && !trimmed.to_ascii_lowercase().starts_with("c.")
            {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn detect_macos_apple_locale() -> Option<String> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8(output.stdout).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_locale_tag_maps_zh_prefix_and_defaults_others_to_en() {
        for zh in ["zh", "zh-CN", "zh_CN.UTF-8", "ZH-Hans", "zh_TW", "  zh-HK  "] {
            assert_eq!(Locale::from_locale_tag(zh), Locale::ZhCn, "tag={zh:?}");
        }
        for en in ["en", "en-US", "en_GB.UTF-8", "ja-JP", "fr_FR", "", "   ", "C"] {
            assert_eq!(Locale::from_locale_tag(en), Locale::EnUs, "tag={en:?}");
        }
    }

    #[test]
    fn locale_helpers_and_serde_roundtrip() {
        assert_eq!(Locale::ZhCn.t("中文", "English"), "中文");
        assert_eq!(Locale::EnUs.t("中文", "English"), "English");

        assert_eq!(Locale::ZhCn.toggle(), Locale::EnUs);
        assert_eq!(Locale::EnUs.toggle(), Locale::ZhCn);

        assert!(!Locale::ZhCn.is_en());
        assert!(Locale::EnUs.is_en());

        assert_eq!(Locale::ZhCn.code(), "zh-CN");
        assert_eq!(Locale::EnUs.code(), "en-US");

        assert_eq!(Locale::ZhCn.short_toggle_label(), "EN");
        assert_eq!(Locale::EnUs.short_toggle_label(), "中");

        assert_eq!(serde_json::to_string(&Locale::ZhCn).unwrap(), "\"zh-CN\"");
        assert_eq!(serde_json::to_string(&Locale::EnUs).unwrap(), "\"en-US\"");
        assert_eq!(
            serde_json::from_str::<Locale>("\"zh-CN\"").unwrap(),
            Locale::ZhCn
        );
        assert_eq!(
            serde_json::from_str::<Locale>("\"en-US\"").unwrap(),
            Locale::EnUs
        );
    }

    #[test]
    fn detect_system_returns_valid_locale() {
        let detected = Locale::detect_system();
        assert!(matches!(detected, Locale::ZhCn | Locale::EnUs));
    }
}
