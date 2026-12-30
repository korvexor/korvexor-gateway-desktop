use crate::gateway::{AUTO_MODEL, GATEWAY_ROOT};
use crate::ui::i18n::Locale;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorSetupGuide {
    pub base_url: String,
    pub recommended_model: String,
    pub virtual_models: Vec<String>,
    pub checklist: Vec<&'static str>,
}

pub fn cursor_setup_checklist(locale: Locale) -> Vec<&'static str> {
    match locale {
        Locale::ZhCn => vec![
            "0. 首次使用需登录免费 Cursor 账号（无需 OpenAI / Anthropic 账号或 Cursor Pro 订阅）",
            "1. 打开 Cursor，按 Ctrl+Shift+J（macOS 为 Cmd+Shift+J）进入 Settings → Models",
            "2. 在 Models 列表点击 + Add Model，添加 korvexor/auto",
            "3. 展开 API Keys，开启 OpenAI API Key 与 Override OpenAI Base URL",
            "4. 粘贴上方 Base URL（必须含 /v1）与 API Key，点击 Verify 确认连通",
            "5. 回到本工具点击「已完成」（自定义端点用于 Chat / Agent，Tab 补全仍走 Cursor 内置服务）",
        ],
        Locale::EnUs => vec![
            "0. First-time setup: sign in with a free Cursor account once (no OpenAI/Anthropic/Pro plan needed)",
            "1. Open Cursor, press Ctrl+Shift+J (Cmd+Shift+J on macOS) → Settings → Models",
            "2. Click + Add Model and add korvexor/auto",
            "3. Expand API Keys, enable OpenAI API Key & Override OpenAI Base URL",
            "4. Paste Base URL (must end with /v1) and API Key, then click Verify",
            "5. Return here and click Done (custom endpoint is for Chat/Agent; Tab uses Cursor built-in)",
        ],
    }
}

pub fn cursor_setup_guide(gateway_root: &str) -> CursorSetupGuide {
    CursorSetupGuide {
        base_url: format!("{}/v1", gateway_root.trim_end_matches('/')),
        recommended_model: AUTO_MODEL.to_owned(),
        virtual_models: vec!["gpt-4o".into(), "o3".into()],
        checklist: cursor_setup_checklist(Locale::ZhCn),
    }
}

pub fn default_cursor_setup_guide() -> CursorSetupGuide {
    cursor_setup_guide(GATEWAY_ROOT)
}

pub fn cursor_user_dir(home: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(app_data) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(app_data).join("Cursor").join("User");
        }
        home.join("AppData")
            .join("Roaming")
            .join("Cursor")
            .join("User")
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library")
            .join("Application Support")
            .join("Cursor")
            .join("User")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        home.join(".config").join("Cursor").join("User")
    }
}

pub fn cursor_state_db_path(user_dir: &Path) -> PathBuf {
    user_dir.join("globalStorage").join("state.vscdb")
}

/// Read-only existence check for Cursor's local state database (never mutates live WAL SQLite).
pub fn cursor_state_db_exists(user_dir: &Path) -> bool {
    cursor_state_db_path(user_dir).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn cursor_guide_includes_v1_base_url_and_add_model_step() {
        let guide = cursor_setup_guide("https://api.korvexor.cn/");
        assert_eq!(guide.base_url, "https://api.korvexor.cn/v1");
        assert_eq!(guide.recommended_model, "korvexor/auto");
        assert!(guide.checklist.iter().any(|step| step.contains("+ Add Model")));
        assert!(guide.checklist.iter().any(|step| step.contains("korvexor/auto")));

        let en_steps = cursor_setup_checklist(Locale::EnUs);
        assert_eq!(en_steps.len(), 6);
        assert!(en_steps[0].contains("free Cursor account"));
        assert!(en_steps.iter().any(|step| step.contains("+ Add Model")));
        assert!(en_steps.iter().any(|step| step.contains("Override OpenAI Base URL")));
    }

    #[test]
    fn cursor_state_db_detection_is_read_only() {
        let dir = tempdir().unwrap();
        assert!(!cursor_state_db_exists(dir.path()));
        let gs = dir.path().join("globalStorage");
        fs::create_dir_all(&gs).unwrap();
        fs::write(gs.join("state.vscdb"), b"placeholder").unwrap();
        assert!(cursor_state_db_exists(dir.path()));
    }
}
