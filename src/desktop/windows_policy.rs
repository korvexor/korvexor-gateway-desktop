use crate::configuration::{atomic_write, checked_path, claude_policy_values};
use crate::gateway::GATEWAY_ROOT;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use winreg::{RegKey, enums::*};

const POLICY: &str = r"SOFTWARE\Policies\Claude";
const RECORD: &str = "claude-windows-policy.json";
const VIEW: u32 = KEY_WOW64_64KEY;
type Values = BTreeMap<String, String>;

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
    let helper = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<String>(&text).map_err(|_| "Claude 配置记录无效")?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法读取 Claude 配置记录".into()),
    };
    Ok(Some(claude_policy_values(GATEWAY_ROOT, Path::new(&helper))))
}

fn verify_owned(key: &Option<RegKey>, expected: &Values) -> Result<usize, String> {
    let Some(key) = key else { return Ok(0) };
    let mut matched = 0;
    for (name, value) in expected {
        match key.get_value::<String, _>(name) {
            Ok(actual) if actual.eq(value) => matched += 1,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err("Claude Desktop 的同名策略已被修改，当前设置已保留".into()),
        }
    }
    Ok(matched)
}

pub(super) fn is_configured(data: &Path) -> Result<bool, String> {
    let Some(expected) = recorded_policy(&record_path(data)?)? else {
        return Ok(false);
    };
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    if !registry_names(&registry_view(&RegKey::predef(HKEY_LOCAL_MACHINE))?)?.is_empty() {
        return Err("计算机策略优先于工具配置，仍可恢复工具写入的设置".into());
    }
    let matched = verify_owned(&current, &expected)?;
    if matched > 0 && matched < expected.len() {
        return Err("检测到未完成的 Claude 配置，可重新应用或恢复原配置".into());
    }
    Ok(matched == expected.len())
}

pub(super) fn apply(data: &Path, helper: &Path) -> Result<(), String> {
    if !registry_names(&registry_view(&RegKey::predef(HKEY_LOCAL_MACHINE))?)?.is_empty() {
        return Err("Claude Desktop 由计算机策略管理，请联系管理员".into());
    }
    let path = record_path(data)?;
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    let current_names = registry_names(&current)?;
    let expected = claude_policy_values(GATEWAY_ROOT, helper);
    let existing = recorded_policy(&path)?;
    if let Some(ref previous) = existing {
        if previous != &expected
            || current_names
                .iter()
                .any(|name| !expected.contains_key(name))
        {
            return Err("Claude Desktop 策略已有外部设置，请先恢复原配置".into());
        }
        verify_owned(&current, previous)?;
    } else {
        if !current_names.is_empty() {
            return Err("Claude Desktop 已有用户策略，请由现有管理方式配置".into());
        }
        let source = helper.to_str().ok_or("凭据助手路径无法编码")?;
        let tracking = serde_json::to_vec(source).map_err(|_| "无法记录 Claude 配置")?;
        atomic_write(&path, &tracking)?;
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(POLICY, KEY_READ | KEY_WRITE | VIEW)
        .map_err(|_| "无法打开 Claude 用户策略")?;
    let mut written: Vec<&str> = Vec::new();
    for (name, value) in &expected {
        if key.get_value::<String, _>(name).ok().as_ref() == Some(value) {
            continue;
        }
        if key.set_value(name, value).is_err() {
            for name in written {
                let _ = key.delete_value(name);
            }
            return Err("无法写入 Claude Desktop 策略，请重试或恢复原配置".into());
        }
        written.push(name);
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
        for (name, value) in expected {
            match key.get_value::<String, _>(&name) {
                Ok(ref actual) if actual == &value => key
                    .delete_value(&name)
                    .map_err(|_| "暂时无法清理 Claude 策略，可重试恢复")?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                _ => return Err("Claude 策略已被修改，当前设置已保留".into()),
            }
        }
    }
    fs::remove_file(path).map_err(|_| "无法移除 Claude 配置记录".into())
}
