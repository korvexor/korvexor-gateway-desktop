use super::{
    atomic_write_secret_when, checked_path, durable_remove, operation_lock, read,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const SETTINGS_FILE: &str = "settings.json";
const ONBOARDING_FILE: &str = ".claude.json";
const JOURNAL_FILE: &str = ".korvexor-claude-code.json";
const LOCK_FILE: &str = ".korvexor-claude-code.lock";

const ENV_BASE_URL: &str = "ANTHROPIC_BASE_URL";
const ENV_AUTH_TOKEN: &str = "ANTHROPIC_AUTH_TOKEN";
const ENV_API_KEY: &str = "ANTHROPIC_API_KEY";
const ENV_DISABLE_NONESSENTIAL: &str = "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC";
const ENV_API_TIMEOUT_MS: &str = "API_TIMEOUT_MS";
const DEFAULT_API_KEY: &str = "";
const DEFAULT_DISABLE_NONESSENTIAL: &str = "1";
const DEFAULT_API_TIMEOUT_MS: &str = "3000000";
const KEY_HAS_COMPLETED_ONBOARDING: &str = "hasCompletedOnboarding";

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Applied {
    base_url: String,
    token_digest: [u8; 32],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key: Option<String>,
    disable_nonessential: String,
    api_timeout_ms: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct Journal {
    had_file: bool,
    had_env: bool,
    original_base_url: Option<String>,
    original_auth_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_api_key: Option<String>,
    original_disable_nonessential: Option<String>,
    original_api_timeout_ms: Option<String>,
    #[serde(default)]
    managed_onboarding: bool,
    #[serde(default)]
    had_onboarding_file: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_has_completed_onboarding: Option<Value>,
    applied: Applied,
}

fn onboarding_parent_dir(dir: &Path) -> Option<&Path> {
    (dir.file_name().and_then(|name| name.to_str()) == Some(".claude"))
        .then(|| dir.parent())
        .flatten()
}

fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn parse_settings(source: Option<&str>) -> Result<Map<String, Value>, String> {
    let Some(raw) = source.filter(|text| !text.trim().is_empty()) else {
        return Ok(Map::new());
    };
    let parsed: Value =
        serde_json::from_str(raw).map_err(|_| "Claude Code settings.json 无法解析")?;
    parsed
        .as_object()
        .cloned()
        .ok_or_else(|| "Claude Code settings.json 根节点必须是 JSON 对象".into())
}

fn read_journal(path: &Path) -> Result<Option<Journal>, String> {
    read(path)?
        .map(|text| serde_json::from_str(&text).map_err(|_| "Claude Code 配置记录无法解析".into()))
        .transpose()
}

fn write_journal(dir: &Path, path: &Path, journal: &Journal) -> Result<(), String> {
    let bytes = serde_json::to_vec(journal).map_err(|_| "无法记录 Claude Code 配置事务")?;
    atomic_write_secret_when(path, &bytes, || {
        checked_path(dir, JOURNAL_FILE)?;
        Ok(())
    })
}

fn env_str<'a>(root: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    let Some(env) = root.get("env") else {
        return Ok(None);
    };
    let env = env
        .as_object()
        .ok_or_else(|| "Claude Code 配置项 env 必须是 JSON 对象".to_string())?;
    match env.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("Claude Code env.{key} 必须是字符串")),
    }
}

fn matches_applied(root: &Map<String, Value>, applied: &Applied) -> Result<bool, String> {
    let base = env_str(root, ENV_BASE_URL)?;
    let token = env_str(root, ENV_AUTH_TOKEN)?;
    let api_key = env_str(root, ENV_API_KEY)?;
    let disable = env_str(root, ENV_DISABLE_NONESSENTIAL)?;
    let timeout = env_str(root, ENV_API_TIMEOUT_MS)?;
    Ok(base == Some(applied.base_url.as_str())
        && token.is_some_and(|t| token_digest(t) == applied.token_digest)
        && applied
            .api_key
            .as_deref()
            .is_none_or(|expected| api_key == Some(expected))
        && disable == Some(applied.disable_nonessential.as_str())
        && timeout == Some(applied.api_timeout_ms.as_str()))
}

pub fn apply_claude_code(dir: &Path, gateway_root: &str, key: &str) -> Result<(), String> {
    let _lock = operation_lock(dir, LOCK_FILE)?;
    let config_path = checked_path(dir, SETTINGS_FILE)?;
    let journal_path = checked_path(dir, JOURNAL_FILE)?;

    let source = read(&config_path)?;
    let mut root = parse_settings(source.as_deref())?;
    let existing = read_journal(&journal_path)?;

    let onboarding_ctx = if let Some(home) = onboarding_parent_dir(dir) {
        let onboarding_path = checked_path(home, ONBOARDING_FILE)?;
        let onboarding_source = read(&onboarding_path)?;
        let onboarding_root = parse_settings(onboarding_source.as_deref())?;
        Some((home, onboarding_path, onboarding_source, onboarding_root))
    } else {
        None
    };

    let base_url = gateway_root.trim_end_matches('/').to_owned();
    let applied = Applied {
        base_url: base_url.clone(),
        token_digest: token_digest(key),
        api_key: Some(DEFAULT_API_KEY.to_owned()),
        disable_nonessential: DEFAULT_DISABLE_NONESSENTIAL.to_owned(),
        api_timeout_ms: DEFAULT_API_TIMEOUT_MS.to_owned(),
    };

    let journal = match existing {
        Some(mut previous) => {
            if previous.applied.api_key.is_none() {
                previous.original_api_key = env_str(&root, ENV_API_KEY)?.map(str::to_owned);
            }
            if !previous.managed_onboarding
                && let Some((_, _, ref onboarding_source, ref onboarding_root)) = onboarding_ctx
            {
                previous.managed_onboarding = true;
                previous.had_onboarding_file = onboarding_source.is_some();
                previous.original_has_completed_onboarding =
                    onboarding_root.get(KEY_HAS_COMPLETED_ONBOARDING).cloned();
            }
            previous.applied = applied;
            previous
        }
        None => Journal {
            had_file: source.is_some(),
            had_env: root.contains_key("env"),
            original_base_url: env_str(&root, ENV_BASE_URL)?.map(str::to_owned),
            original_auth_token: env_str(&root, ENV_AUTH_TOKEN)?.map(str::to_owned),
            original_api_key: env_str(&root, ENV_API_KEY)?.map(str::to_owned),
            original_disable_nonessential: env_str(&root, ENV_DISABLE_NONESSENTIAL)?
                .map(str::to_owned),
            original_api_timeout_ms: env_str(&root, ENV_API_TIMEOUT_MS)?.map(str::to_owned),
            managed_onboarding: onboarding_ctx.is_some(),
            had_onboarding_file: onboarding_ctx
                .as_ref()
                .is_some_and(|(_, _, src, _)| src.is_some()),
            original_has_completed_onboarding: onboarding_ctx
                .as_ref()
                .and_then(|(_, _, _, obj)| obj.get(KEY_HAS_COMPLETED_ONBOARDING).cloned()),
            applied,
        },
    };

    let env_entry = root
        .entry("env".to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    let env_obj = env_entry
        .as_object_mut()
        .ok_or_else(|| "Claude Code 配置项 env 必须是 JSON 对象".to_string())?;
    env_obj.insert(ENV_BASE_URL.into(), Value::String(base_url));
    env_obj.insert(ENV_AUTH_TOKEN.into(), Value::String(key.to_owned()));
    env_obj.insert(ENV_API_KEY.into(), Value::String(DEFAULT_API_KEY.into()));
    env_obj.insert(
        ENV_DISABLE_NONESSENTIAL.into(),
        Value::String(DEFAULT_DISABLE_NONESSENTIAL.into()),
    );
    env_obj.insert(
        ENV_API_TIMEOUT_MS.into(),
        Value::String(DEFAULT_API_TIMEOUT_MS.into()),
    );

    write_journal(dir, &journal_path, &journal)?;
    let rendered =
        serde_json::to_string_pretty(&Value::Object(root)).map_err(|_| "无法序列化 Claude Code 配置")?
            + "\n";
    atomic_write_secret_when(&config_path, rendered.as_bytes(), || {
        checked_path(dir, SETTINGS_FILE)?;
        Ok(())
    })?;

    if let Some((home, onboarding_path, _, mut onboarding_root)) = onboarding_ctx {
        onboarding_root.insert(KEY_HAS_COMPLETED_ONBOARDING.into(), Value::Bool(true));
        let rendered_onboarding = serde_json::to_string_pretty(&Value::Object(onboarding_root))
            .map_err(|_| "无法序列化 Claude Code 引导状态")?
            + "\n";
        atomic_write_secret_when(&onboarding_path, rendered_onboarding.as_bytes(), || {
            checked_path(home, ONBOARDING_FILE)?;
            Ok(())
        })?;
    }
    Ok(())
}

pub fn restore_claude_code(dir: &Path) -> Result<(), String> {
    let _lock = operation_lock(dir, LOCK_FILE)?;
    let config_path = checked_path(dir, SETTINGS_FILE)?;
    let journal_path = checked_path(dir, JOURNAL_FILE)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(());
    };
    let source = read(&config_path)?;
    let mut root = parse_settings(source.as_deref())?;

    if let Some(env_val) = root.get_mut("env") {
        let env = env_val
            .as_object_mut()
            .ok_or_else(|| "Claude Code 配置项 env 必须是 JSON 对象".to_string())?;
        restore_env_key(
            env,
            ENV_BASE_URL,
            |v| v == journal.applied.base_url,
            journal.original_base_url.as_deref(),
        );
        restore_env_key(
            env,
            ENV_AUTH_TOKEN,
            |v| token_digest(v) == journal.applied.token_digest,
            journal.original_auth_token.as_deref(),
        );
        if let Some(applied_api_key) = journal.applied.api_key.as_deref() {
            restore_env_key(
                env,
                ENV_API_KEY,
                |v| v == applied_api_key,
                journal.original_api_key.as_deref(),
            );
        }
        restore_env_key(
            env,
            ENV_DISABLE_NONESSENTIAL,
            |v| v == journal.applied.disable_nonessential,
            journal.original_disable_nonessential.as_deref(),
        );
        restore_env_key(
            env,
            ENV_API_TIMEOUT_MS,
            |v| v == journal.applied.api_timeout_ms,
            journal.original_api_timeout_ms.as_deref(),
        );
        if !journal.had_env && env.is_empty() {
            root.remove("env");
        }
    }

    let keep_file = source.is_some() && (journal.had_file || !root.is_empty());
    if keep_file {
        let rendered = serde_json::to_string_pretty(&Value::Object(root))
            .map_err(|_| "无法序列化 Claude Code 配置")?
            + "\n";
        atomic_write_secret_when(&config_path, rendered.as_bytes(), || {
            checked_path(dir, SETTINGS_FILE)?;
            Ok(())
        })?;
    } else if source.is_some() {
        durable_remove(&config_path)?;
    }

    if journal.managed_onboarding
        && let Some(home) = onboarding_parent_dir(dir)
    {
        let onboarding_path = checked_path(home, ONBOARDING_FILE)?;
        let onboarding_source = read(&onboarding_path)?;
        if onboarding_source.is_some() {
            let mut onboarding_root = parse_settings(onboarding_source.as_deref())?;
            if onboarding_root.get(KEY_HAS_COMPLETED_ONBOARDING) == Some(&Value::Bool(true)) {
                match &journal.original_has_completed_onboarding {
                    Some(orig) => {
                        onboarding_root
                            .insert(KEY_HAS_COMPLETED_ONBOARDING.into(), orig.clone());
                    }
                    None => {
                        onboarding_root.remove(KEY_HAS_COMPLETED_ONBOARDING);
                    }
                }
            }
            let keep_onboarding = journal.had_onboarding_file || !onboarding_root.is_empty();
            if keep_onboarding {
                let rendered_onboarding =
                    serde_json::to_string_pretty(&Value::Object(onboarding_root))
                        .map_err(|_| "无法序列化 Claude Code 引导状态")?
                        + "\n";
                atomic_write_secret_when(&onboarding_path, rendered_onboarding.as_bytes(), || {
                    checked_path(home, ONBOARDING_FILE)?;
                    Ok(())
                })?;
            } else {
                durable_remove(&onboarding_path)?;
            }
        }
    }

    durable_remove(&journal_path)
}

fn restore_env_key(
    env: &mut Map<String, Value>,
    key: &str,
    matches_managed: impl FnOnce(&str) -> bool,
    original: Option<&str>,
) {
    let is_managed = env
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(matches_managed);
    if !is_managed {
        return;
    }
    match original {
        Some(orig) => {
            env.insert(key.to_owned(), Value::String(orig.to_owned()));
        }
        None => {
            env.remove(key);
        }
    }
}

pub fn claude_code_configured(dir: &Path) -> Result<bool, String> {
    let journal_path = checked_path(dir, JOURNAL_FILE)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(false);
    };
    let config_path = checked_path(dir, SETTINGS_FILE)?;
    let source = read(&config_path)?;
    let root = parse_settings(source.as_deref())?;
    if matches_applied(&root, &journal.applied)? {
        return Ok(true);
    }
    if source.is_none() && !journal.had_file {
        return Ok(false);
    }
    Err("Claude Code 配置存在外部改动".into())
}

pub fn claude_code_record_exists(dir: &Path) -> Result<bool, String> {
    Ok(read_journal(&checked_path(dir, JOURNAL_FILE)?)?.is_some())
}

pub fn claude_code_credential_referenced(dir: &Path) -> Result<bool, String> {
    let config_path = checked_path(dir, SETTINGS_FILE)?;
    let source = read(&config_path)?;
    let root = parse_settings(source.as_deref())?;
    Ok(env_str(&root, ENV_BASE_URL)?
        .is_some_and(|url| url.to_ascii_lowercase().contains("korvexor")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn claude_code_apply_rotate_and_restore_preserve_unrelated_settings() {
        let dir = tempdir().unwrap();
        let file = dir.path().join(SETTINGS_FILE);
        fs::write(
            &file,
            r#"{"permissions":{"allow":["Read"]},"env":{"CUSTOM_FLAG":"yes","ANTHROPIC_BASE_URL":"https://old.example"}}"#,
        )
        .unwrap();

        apply_claude_code(dir.path(), "https://api.korvexor.cn/", "kvx_live_1111").unwrap();
        assert!(claude_code_configured(dir.path()).unwrap());
        let applied: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(applied["env"]["ANTHROPIC_BASE_URL"], "https://api.korvexor.cn");
        assert_eq!(applied["env"]["ANTHROPIC_AUTH_TOKEN"], "kvx_live_1111");
        assert_eq!(applied["env"]["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"], "1");
        assert_eq!(applied["env"]["API_TIMEOUT_MS"], "3000000");
        assert_eq!(applied["env"]["CUSTOM_FLAG"], "yes");
        assert_eq!(applied["permissions"]["allow"][0], "Read");

        // Rotate key preserves original restore point
        apply_claude_code(dir.path(), "https://api.korvexor.cn", "kvx_live_2222").unwrap();
        assert!(claude_code_configured(dir.path()).unwrap());

        restore_claude_code(dir.path()).unwrap();
        assert!(!claude_code_configured(dir.path()).unwrap());
        let restored: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(restored["env"]["ANTHROPIC_BASE_URL"], "https://old.example");
        assert!(restored["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
        assert_eq!(restored["env"]["CUSTOM_FLAG"], "yes");
        assert_eq!(restored["permissions"]["allow"][0], "Read");
    }

    #[test]
    fn claude_code_fresh_apply_and_restore_deletes_created_file() {
        let dir = tempdir().unwrap();
        apply_claude_code(dir.path(), "https://api.korvexor.cn", "kvx_live_fresh").unwrap();
        assert!(dir.path().join(SETTINGS_FILE).exists());
        restore_claude_code(dir.path()).unwrap();
        assert!(!dir.path().join(SETTINGS_FILE).exists());
        assert!(!dir.path().join(JOURNAL_FILE).exists());
    }

    #[test]
    fn claude_code_detects_external_edit_and_preserves_it_on_restore() {
        let dir = tempdir().unwrap();
        apply_claude_code(dir.path(), "https://api.korvexor.cn", "kvx_live_1111").unwrap();
        let file = dir.path().join(SETTINGS_FILE);
        let mut edited: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        edited["env"]["ANTHROPIC_BASE_URL"] = Value::String("https://custom.local".into());
        fs::write(&file, edited.to_string()).unwrap();

        assert!(claude_code_configured(dir.path()).is_err());
        restore_claude_code(dir.path()).unwrap();
        let after: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after["env"]["ANTHROPIC_BASE_URL"], "https://custom.local");
        assert!(after["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    }

    #[test]
    fn claude_code_writes_and_restores_onboarding_json_and_empty_api_key() {
        // Case 1: Fresh PC (no ~/.claude.json) -> creates it, then removes it on restore.
        let home = tempdir().unwrap();
        let claude_dir = home.path().join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        let onboarding = home.path().join(ONBOARDING_FILE);

        apply_claude_code(&claude_dir, "https://api.korvexor.cn", "kvx_live_fresh").unwrap();
        let settings: Value =
            serde_json::from_str(&fs::read_to_string(claude_dir.join(SETTINGS_FILE)).unwrap())
                .unwrap();
        assert_eq!(settings["env"]["ANTHROPIC_API_KEY"], "");
        let onboarding_val: Value =
            serde_json::from_str(&fs::read_to_string(&onboarding).unwrap()).unwrap();
        assert_eq!(onboarding_val["hasCompletedOnboarding"], Value::Bool(true));

        restore_claude_code(&claude_dir).unwrap();
        assert!(!onboarding.exists());

        // Case 2: Existing ~/.claude.json with unrelated keys -> preserves them on apply and restore.
        fs::write(&onboarding, r#"{"theme":"dark","numStartups":4}"#).unwrap();
        apply_claude_code(&claude_dir, "https://api.korvexor.cn", "kvx_live_existing").unwrap();
        let merged: Value =
            serde_json::from_str(&fs::read_to_string(&onboarding).unwrap()).unwrap();
        assert_eq!(merged["theme"], "dark");
        assert_eq!(merged["numStartups"], 4);
        assert_eq!(merged["hasCompletedOnboarding"], Value::Bool(true));

        restore_claude_code(&claude_dir).unwrap();
        let restored: Value =
            serde_json::from_str(&fs::read_to_string(&onboarding).unwrap()).unwrap();
        assert_eq!(restored["theme"], "dark");
        assert_eq!(restored["numStartups"], 4);
        assert!(restored.get("hasCompletedOnboarding").is_none());
    }
}
