use super::{
    atomic_write_secret_when, atomic_write_when, checked_path, durable_remove, operation_lock,
    read,
};
use crate::gateway::AUTO_MODEL;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const CONFIG_FILE: &str = "opencode.json";
const CONFIG_JSONC: &str = "opencode.jsonc";
const AUTH_FILE: &str = "auth.json";
const JOURNAL_FILE: &str = ".korvexor-opencode.json";
const LOCK_FILE: &str = ".korvexor-opencode.lock";
const PROVIDER_KEY: &str = "korvexor";
const SCHEMA_URL: &str = "https://opencode.ai/config.json";
const NPM_PACKAGE: &str = "@ai-sdk/openai-compatible";

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Applied {
    base_url: String,
    model: String,
    key_digest: [u8; 32],
}

#[derive(Clone, Deserialize, Serialize)]
struct Journal {
    had_config_file: bool,
    had_schema: bool,
    had_provider_map: bool,
    original_model: Option<String>,
    had_auth_file: bool,
    original_auth_entry: Option<Value>,
    applied: Applied,
}

fn digest(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

fn parse_object(source: Option<&str>, label: &str) -> Result<Map<String, Value>, String> {
    let Some(raw) = source.filter(|text| !text.trim().is_empty()) else {
        return Ok(Map::new());
    };
    let parsed: Value =
        serde_json::from_str(raw).map_err(|_| format!("OpenCode {label} 无法解析"))?;
    parsed
        .as_object()
        .cloned()
        .ok_or_else(|| format!("OpenCode {label} 根节点必须是 JSON 对象"))
}

fn read_journal(path: &Path) -> Result<Option<Journal>, String> {
    read(path)?
        .map(|text| serde_json::from_str(&text).map_err(|_| "OpenCode 配置记录无法解析".into()))
        .transpose()
}

fn write_journal(dir: &Path, path: &Path, journal: &Journal) -> Result<(), String> {
    let bytes = serde_json::to_vec(journal).map_err(|_| "无法记录 OpenCode 配置事务")?;
    atomic_write_secret_when(path, &bytes, || {
        checked_path(dir, JOURNAL_FILE)?;
        Ok(())
    })
}

fn korvexor_provider_object(base_url: &str) -> Value {
    serde_json::json!({
        "npm": NPM_PACKAGE,
        "name": "Korvexor",
        "options": {
            "baseURL": base_url
        },
        "models": {
            "auto": {
                "name": "Korvexor Auto Router"
            }
        },
        "discoverModels": true
    })
}

fn auth_entry_object(key: &str) -> Value {
    serde_json::json!({
        "type": "api",
        "key": key
    })
}

fn matches_config(root: &Map<String, Value>, applied: &Applied) -> bool {
    let Some(model) = root.get("model").and_then(Value::as_str) else {
        return false;
    };
    let Some(provider) = root
        .get("provider")
        .and_then(Value::as_object)
        .and_then(|providers| providers.get(PROVIDER_KEY))
        .and_then(Value::as_object)
    else {
        return false;
    };
    let base_ok = provider
        .get("options")
        .and_then(Value::as_object)
        .and_then(|opts| opts.get("baseURL"))
        .and_then(Value::as_str)
        == Some(applied.base_url.as_str());
    let npm_ok = provider.get("npm").and_then(Value::as_str) == Some(NPM_PACKAGE);
    model == applied.model && base_ok && npm_ok
}

fn matches_auth(auth_root: &Map<String, Value>, applied: &Applied) -> bool {
    let Some(entry) = auth_root.get(PROVIDER_KEY).and_then(Value::as_object) else {
        return false;
    };
    entry.get("type").and_then(Value::as_str) == Some("api")
        && entry
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| digest(k) == applied.key_digest)
}

/// Apply OpenCode configuration using secret-free `opencode.json` + `~/.local/share/opencode/auth.json`
/// (verified live against OpenCode 1.15.13).
pub fn apply_opencode(
    config_dir: &Path,
    data_dir: &Path,
    gateway_root: &str,
    key: &str,
) -> Result<(), String> {
    let _lock = operation_lock(config_dir, LOCK_FILE)?;
    let config_path = checked_path(config_dir, CONFIG_FILE)?;
    let jsonc_path = checked_path(config_dir, CONFIG_JSONC)?;
    let journal_path = checked_path(config_dir, JOURNAL_FILE)?;
    let auth_path = checked_path(data_dir, AUTH_FILE)?;

    let config_source = read(&config_path)?;
    if config_source.is_none() && jsonc_path.exists() {
        return Err(
            "检测到 opencode.jsonc（带注释配置），为避免覆盖原有注释请先迁移为 opencode.json 后再自动配置"
                .into(),
        );
    }
    let mut config_root = parse_object(config_source.as_deref(), CONFIG_FILE)?;
    let auth_source = read(&auth_path)?;
    let mut auth_root = parse_object(auth_source.as_deref(), AUTH_FILE)?;
    let existing = read_journal(&journal_path)?;

    let has_existing_provider = config_root
        .get("provider")
        .and_then(Value::as_object)
        .is_some_and(|providers| providers.contains_key(PROVIDER_KEY));
    if existing.is_none() && has_existing_provider {
        return Err("OpenCode 已有同名 Korvexor provider，已保留现有配置".into());
    }

    let base_url = format!("{}/v1", gateway_root.trim_end_matches('/'));
    let applied = Applied {
        base_url: base_url.clone(),
        model: AUTO_MODEL.to_owned(),
        key_digest: digest(key),
    };

    let journal = match existing {
        Some(mut previous) => {
            previous.applied = applied;
            previous
        }
        None => {
            let original_model = match config_root.get("model") {
                None => None,
                Some(Value::String(s)) => Some(s.clone()),
                Some(_) => return Err("OpenCode 配置项 model 必须是字符串".into()),
            };
            Journal {
                had_config_file: config_source.is_some(),
                had_schema: config_root.contains_key("$schema"),
                had_provider_map: config_root.contains_key("provider"),
                original_model,
                had_auth_file: auth_source.is_some(),
                original_auth_entry: auth_root.get(PROVIDER_KEY).cloned(),
                applied,
            }
        }
    };

    if !config_root.contains_key("$schema") {
        config_root.insert("$schema".into(), Value::String(SCHEMA_URL.into()));
    }
    let providers = config_root
        .entry("provider".to_owned())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| "OpenCode 配置项 provider 必须是 JSON 对象".to_string())?;
    providers.insert(PROVIDER_KEY.into(), korvexor_provider_object(&base_url));
    config_root.insert("model".into(), Value::String(AUTO_MODEL.into()));

    auth_root.insert(PROVIDER_KEY.into(), auth_entry_object(key));

    write_journal(config_dir, &journal_path, &journal)?;

    let rendered_auth = serde_json::to_string_pretty(&Value::Object(auth_root))
        .map_err(|_| "无法序列化 OpenCode auth.json")?
        + "\n";
    atomic_write_secret_when(&auth_path, rendered_auth.as_bytes(), || {
        checked_path(data_dir, AUTH_FILE)?;
        Ok(())
    })?;

    let rendered_config = serde_json::to_string_pretty(&Value::Object(config_root))
        .map_err(|_| "无法序列化 OpenCode opencode.json")?
        + "\n";
    atomic_write_when(&config_path, rendered_config.as_bytes(), || {
        checked_path(config_dir, CONFIG_FILE)?;
        Ok(())
    })?;
    Ok(())
}

pub fn restore_opencode(config_dir: &Path, data_dir: &Path) -> Result<(), String> {
    let _lock = operation_lock(config_dir, LOCK_FILE)?;
    let config_path = checked_path(config_dir, CONFIG_FILE)?;
    let journal_path = checked_path(config_dir, JOURNAL_FILE)?;
    let auth_path = checked_path(data_dir, AUTH_FILE)?;

    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(());
    };

    let config_source = read(&config_path)?;
    let mut config_root = parse_object(config_source.as_deref(), CONFIG_FILE)?;
    if config_root.get("model").and_then(Value::as_str) == Some(journal.applied.model.as_str()) {
        match &journal.original_model {
            Some(orig) => {
                config_root.insert("model".into(), Value::String(orig.clone()));
            }
            None => {
                config_root.remove("model");
            }
        }
    }
    if let Some(providers) = config_root.get_mut("provider").and_then(Value::as_object_mut) {
        let managed = providers
            .get(PROVIDER_KEY)
            .and_then(Value::as_object)
            .is_some_and(|p| {
                p.get("options")
                    .and_then(Value::as_object)
                    .and_then(|opts| opts.get("baseURL"))
                    .and_then(Value::as_str)
                    == Some(journal.applied.base_url.as_str())
            });
        if managed {
            providers.remove(PROVIDER_KEY);
        }
        if !journal.had_provider_map && providers.is_empty() {
            config_root.remove("provider");
        }
    }
    if !journal.had_schema
        && config_root.len() == 1
        && config_root.get("$schema").and_then(Value::as_str) == Some(SCHEMA_URL)
    {
        config_root.remove("$schema");
    }

    let keep_config = config_source.is_some() && (journal.had_config_file || !config_root.is_empty());
    if keep_config {
        let rendered = serde_json::to_string_pretty(&Value::Object(config_root))
            .map_err(|_| "无法序列化 OpenCode opencode.json")?
            + "\n";
        atomic_write_when(&config_path, rendered.as_bytes(), || {
            checked_path(config_dir, CONFIG_FILE)?;
            Ok(())
        })?;
    } else if config_source.is_some() {
        durable_remove(&config_path)?;
    }

    let auth_source = read(&auth_path)?;
    if auth_source.is_some() {
        let mut auth_root = parse_object(auth_source.as_deref(), AUTH_FILE)?;
        if matches_auth(&auth_root, &journal.applied) {
            match &journal.original_auth_entry {
                Some(orig) => {
                    auth_root.insert(PROVIDER_KEY.into(), orig.clone());
                }
                None => {
                    auth_root.remove(PROVIDER_KEY);
                }
            }
        }
        let keep_auth = journal.had_auth_file || !auth_root.is_empty();
        if keep_auth {
            let rendered = serde_json::to_string_pretty(&Value::Object(auth_root))
                .map_err(|_| "无法序列化 OpenCode auth.json")?
                + "\n";
            atomic_write_secret_when(&auth_path, rendered.as_bytes(), || {
                checked_path(data_dir, AUTH_FILE)?;
                Ok(())
            })?;
        } else {
            durable_remove(&auth_path)?;
        }
    }

    durable_remove(&journal_path)
}

pub fn opencode_configured(config_dir: &Path, data_dir: &Path) -> Result<bool, String> {
    let journal_path = checked_path(config_dir, JOURNAL_FILE)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(false);
    };
    let config_path = checked_path(config_dir, CONFIG_FILE)?;
    let auth_path = checked_path(data_dir, AUTH_FILE)?;
    let config_source = read(&config_path)?;
    let auth_source = read(&auth_path)?;
    let config_root = parse_object(config_source.as_deref(), CONFIG_FILE)?;
    let auth_root = parse_object(auth_source.as_deref(), AUTH_FILE)?;
    if matches_config(&config_root, &journal.applied) && matches_auth(&auth_root, &journal.applied)
    {
        return Ok(true);
    }
    if config_source.is_none() && !journal.had_config_file {
        return Ok(false);
    }
    Err("OpenCode 配置存在外部改动".into())
}

pub fn opencode_record_exists(config_dir: &Path) -> Result<bool, String> {
    Ok(read_journal(&checked_path(config_dir, JOURNAL_FILE)?)?.is_some())
}

pub fn opencode_credential_referenced(config_dir: &Path, data_dir: &Path) -> Result<bool, String> {
    let config_path = checked_path(config_dir, CONFIG_FILE)?;
    let auth_path = checked_path(data_dir, AUTH_FILE)?;
    let config_root = parse_object(read(&config_path)?.as_deref(), CONFIG_FILE)?;
    let auth_root = parse_object(read(&auth_path)?.as_deref(), AUTH_FILE)?;
    let in_config = config_root
        .get("provider")
        .and_then(Value::as_object)
        .is_some_and(|p| p.contains_key(PROVIDER_KEY));
    let in_auth = auth_root.contains_key(PROVIDER_KEY);
    Ok(in_config || in_auth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn opencode_apply_writes_secret_free_config_plus_auth_json_and_restores_cleanly() {
        let cfg = tempdir().unwrap();
        let data = tempdir().unwrap();
        let config_file = cfg.path().join(CONFIG_FILE);
        let auth_file = data.path().join(AUTH_FILE);

        fs::write(
            &config_file,
            r#"{"theme":"dark","model":"anthropic/claude-sonnet-4","provider":{"other":{"name":"Other"}}}"#,
        )
        .unwrap();
        fs::write(&auth_file, r#"{"other":{"type":"api","key":"keep-me"}}"#).unwrap();

        apply_opencode(cfg.path(), data.path(), "https://api.korvexor.cn", "kvx_live_oc_1234")
            .unwrap();
        assert!(opencode_configured(cfg.path(), data.path()).unwrap());

        let cfg_text = fs::read_to_string(&config_file).unwrap();
        assert!(!cfg_text.contains("kvx_live_oc_1234"), "opencode.json must not store plaintext key");
        let cfg_json: Value = serde_json::from_str(&cfg_text).unwrap();
        assert_eq!(cfg_json["model"], "korvexor/auto");
        assert_eq!(
            cfg_json["provider"]["korvexor"]["options"]["baseURL"],
            "https://api.korvexor.cn/v1"
        );
        assert_eq!(cfg_json["provider"]["korvexor"]["npm"], "@ai-sdk/openai-compatible");
        assert_eq!(cfg_json["provider"]["other"]["name"], "Other");
        assert_eq!(cfg_json["theme"], "dark");

        let auth_json: Value = serde_json::from_str(&fs::read_to_string(&auth_file).unwrap()).unwrap();
        assert_eq!(auth_json["korvexor"]["type"], "api");
        assert_eq!(auth_json["korvexor"]["key"], "kvx_live_oc_1234");
        assert_eq!(auth_json["other"]["key"], "keep-me");

        restore_opencode(cfg.path(), data.path()).unwrap();
        assert!(!opencode_configured(cfg.path(), data.path()).unwrap());
        let restored_cfg: Value =
            serde_json::from_str(&fs::read_to_string(&config_file).unwrap()).unwrap();
        assert_eq!(restored_cfg["model"], "anthropic/claude-sonnet-4");
        assert!(restored_cfg["provider"].get("korvexor").is_none());
        assert_eq!(restored_cfg["provider"]["other"]["name"], "Other");
        let restored_auth: Value =
            serde_json::from_str(&fs::read_to_string(&auth_file).unwrap()).unwrap();
        assert!(restored_auth.get("korvexor").is_none());
        assert_eq!(restored_auth["other"]["key"], "keep-me");
    }

    #[test]
    fn opencode_refuses_to_overwrite_unmanaged_korvexor_provider_or_jsonc() {
        let cfg = tempdir().unwrap();
        let data = tempdir().unwrap();
        fs::write(cfg.path().join(CONFIG_JSONC), "{ /* comment */ }\n").unwrap();
        assert!(
            apply_opencode(cfg.path(), data.path(), "https://api.korvexor.cn", "kvx_key").is_err()
        );

        let cfg2 = tempdir().unwrap();
        let data2 = tempdir().unwrap();
        fs::write(
            cfg2.path().join(CONFIG_FILE),
            r#"{"provider":{"korvexor":{"name":"User Custom"}}}"#,
        )
        .unwrap();
        assert!(
            apply_opencode(cfg2.path(), data2.path(), "https://api.korvexor.cn", "kvx_key")
                .is_err()
        );
    }

    #[test]
    fn opencode_fresh_apply_and_restore_deletes_created_files() {
        let cfg = tempdir().unwrap();
        let data = tempdir().unwrap();
        apply_opencode(cfg.path(), data.path(), "https://api.korvexor.cn", "kvx_fresh").unwrap();
        assert!(cfg.path().join(CONFIG_FILE).exists());
        assert!(data.path().join(AUTH_FILE).exists());

        restore_opencode(cfg.path(), data.path()).unwrap();
        assert!(!cfg.path().join(CONFIG_FILE).exists());
        assert!(!data.path().join(AUTH_FILE).exists());
        assert!(!cfg.path().join(JOURNAL_FILE).exists());
    }
}
