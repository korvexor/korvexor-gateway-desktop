use crate::configuration::{
    atomic_write, checked_path, claude_policy_values, durable_remove, read,
};
use crate::gateway::GATEWAY_ROOT;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use winreg::{RegKey, enums::*, types::FromRegValue};

const POLICY: &str = r"SOFTWARE\Policies\Claude";
const RECORD: &str = "claude-windows-policy.json";
const VIEW: u32 = KEY_WOW64_64KEY;
const MODE: &str = "deploymentMode";
const HELPER: &str = "inferenceCredentialHelper";
const MODELS: &str = "inferenceModels";
type Values = BTreeMap<String, String>;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegFlushKey(key: std::os::windows::io::RawHandle) -> i32;
}

fn flush(key: &RegKey) -> Result<(), String> {
    // RegKey owns the live handle throughout this call.
    if unsafe { RegFlushKey(key.raw_handle()) } == 0 {
        Ok(())
    } else {
        Err("无法持久化 Claude Desktop 用户策略".into())
    }
}

fn registry_view(root: &RegKey) -> Result<Option<RegKey>, String> {
    match root.open_subkey_with_flags(POLICY, KEY_READ | VIEW) {
        Ok(key) => Ok(Some(key)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取 Claude Desktop 系统策略".into()),
    }
}

fn registry_names(key: &Option<RegKey>) -> Result<Vec<String>, String> {
    key.as_ref()
        .map(|key| {
            key.enum_values()
                .map(|value| value.map(|(name, _)| name))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|_| "无法读取 Claude Desktop 策略值".into())
}

fn record_path(data: &Path) -> Result<PathBuf, String> {
    checked_path(data, RECORD)
}

fn recorded_policy(path: &Path) -> Result<Option<Values>, String> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Tracking {
        Values(Values),
        LegacyHelper(String),
    }
    let Some(source) = read(path)? else {
        return Ok(None);
    };
    let tracked = match serde_json::from_str(&source).map_err(|_| "Claude 配置记录无效")? {
        Tracking::Values(values) => values,
        Tracking::LegacyHelper(helper) => {
            let mut legacy = claude_policy_values(GATEWAY_ROOT, Path::new(&helper));
            legacy.remove(MODELS);
            legacy
        }
    };
    if !tracked.contains_key(MODE) || !tracked.contains_key(HELPER) {
        return Err("Claude 配置记录缺少必要的策略值".into());
    }
    Ok(Some(tracked))
}

fn verify_owned(key: &Option<RegKey>, expected: &Values) -> Result<usize, String> {
    let Some(key) = key else { return Ok(0) };
    let mut matched = 0;
    for (name, value) in expected {
        match policy_value(key, name)? {
            Some(actual) if actual.eq(value) => matched += 1,
            None => {}
            _ => return Err("Claude Desktop 的同名策略已被修改，当前设置已保留".into()),
        }
    }
    Ok(matched)
}

fn policy_value(key: &RegKey, name: &str) -> Result<Option<String>, String> {
    match key.get_raw_value(name) {
        Ok(raw) if raw.vtype == REG_SZ => String::from_reg_value(&raw)
            .map(Some)
            .map_err(|_| "无法读取 Claude Desktop 策略值".into()),
        Ok(_) => Err("Claude Desktop 的同名策略类型已被修改，当前设置已保留".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取 Claude Desktop 策略值".into()),
    }
}

pub(super) fn is_configured(data: &Path) -> Result<bool, String> {
    Ok(configured_policy(data)?.is_some())
}

pub(super) fn is_auto_configured(data: &Path) -> Result<bool, String> {
    Ok(configured_policy(data)?.is_some_and(|values| values.contains_key(MODELS)))
}

fn configured_policy(data: &Path) -> Result<Option<Values>, String> {
    let Some(expected) = recorded_policy(&record_path(data)?)? else {
        return Ok(None);
    };
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    if !registry_names(&registry_view(&RegKey::predef(HKEY_LOCAL_MACHINE))?)?.is_empty() {
        return Err("计算机策略优先于工具配置，仍可恢复工具写入的设置".into());
    }
    let matched = verify_owned(&current, &expected)?;
    Ok((matched == expected.len()).then_some(expected))
}

pub(super) fn record_exists(data: &Path) -> Result<bool, String> {
    Ok(recorded_policy(&record_path(data)?)?.is_some())
}

pub(super) fn credential_referenced(helper: &Path) -> Result<bool, String> {
    let filename = helper
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("凭据助手路径无法编码")?;
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Some(key) = registry_view(&RegKey::predef(hive))? else {
            continue;
        };
        for name in [HELPER, "inferenceCredentialHelperWindows"] {
            if policy_value(&key, name)?.is_some_and(|path| {
                Path::new(&path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(filename))
            }) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn apply(data: &Path, helper: &Path) -> Result<(), String> {
    if !registry_names(&registry_view(&RegKey::predef(HKEY_LOCAL_MACHINE))?)?.is_empty() {
        return Err("Claude Desktop 由计算机策略管理，请联系管理员".into());
    }
    let path = record_path(data)?;
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    let helper = helper.to_str().ok_or("凭据助手路径无法编码")?;
    let expected = claude_policy_values(GATEWAY_ROOT, Path::new(helper));
    let existing = recorded_policy(&path)?;
    if let Some(ref previous) = existing {
        verify_owned(&current, previous)?;
        if previous != &expected {
            let mut legacy = expected.clone();
            legacy.remove(MODELS);
            if previous != &legacy
                || current
                    .as_ref()
                    .map(|key| policy_value(key, MODELS))
                    .transpose()?
                    .flatten()
                    .is_some()
            {
                return Err("Claude Desktop 策略已有外部设置，请先恢复原配置".into());
            }
            // Persist ownership of the additional value before touching the registry.
            store_policy(&path, &expected)?;
        }
    } else {
        if !registry_names(&current)?.is_empty() {
            return Err("Claude Desktop 已有用户策略，请由现有管理方式配置".into());
        }
        store_policy(&path, &expected)?;
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(POLICY, KEY_READ | KEY_WRITE | VIEW)
        .map_err(|_| "无法打开 Claude 用户策略")?;
    for (name, value) in expected
        .iter()
        .filter(|(name, _)| *name != MODE)
        .chain(expected.get_key_value(MODE))
    {
        match policy_value(&key, name)? {
            Some(actual) if &actual == value => continue,
            None => {}
            _ => return Err("Claude Desktop 的同名策略已被修改，当前设置已保留".into()),
        }
        key.set_value(name, value)
            .map_err(|_| "无法写入 Claude Desktop 策略")?;
    }
    flush(&key)?;
    if !is_configured(data)? {
        return Err("Claude Desktop 策略写入后读回不一致".into());
    }
    Ok(())
}

fn store_policy(path: &Path, expected: &Values) -> Result<(), String> {
    let tracking = serde_json::to_vec(expected).map_err(|_| "无法记录 Claude 配置")?;
    atomic_write(path, &tracking)?;
    if recorded_policy(path)?.as_ref() != Some(expected) {
        return Err("Claude 配置记录写入后读回不一致".into());
    }
    Ok(())
}

pub(super) fn restore(data: &Path) -> Result<(), String> {
    let path = record_path(data)?;
    let Some(expected) = recorded_policy(&path)? else {
        return Ok(());
    };
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    if verify_owned(&current, &expected)? > 0 {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(POLICY, KEY_READ | KEY_WRITE | VIEW)
            .map_err(|_| "无法打开 Claude 用户策略")?;
        for (name, value) in expected
            .get_key_value(MODE)
            .into_iter()
            .chain(expected.iter().filter(|(name, _)| *name != MODE))
        {
            match policy_value(&key, name)? {
                Some(ref actual) if actual == value => key
                    .delete_value(name)
                    .map_err(|_| "暂时无法清理 Claude 策略，可重试恢复")?,
                None => {}
                _ => return Err("Claude 策略已被修改，当前设置已保留".into()),
            }
        }
    }
    let restored = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    if let Some(key) = &restored {
        flush(key)?;
    }
    if verify_owned(&restored, &expected)? != 0 {
        return Err("Claude Desktop 策略恢复后读回不一致".into());
    }
    durable_remove(&path)
}
