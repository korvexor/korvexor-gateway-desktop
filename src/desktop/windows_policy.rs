use crate::configuration::{
    atomic_write, checked_path, claude_policy_values, durable_remove, read,
};
use crate::gateway::GATEWAY_ROOT;
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingPolicy {
    previous: Values,
    desired: Values,
}

#[derive(Clone, Debug, PartialEq)]
struct PolicyRecord {
    desired: Values,
    previous: Option<Values>,
}

fn same_directory_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let na = norm(a);
    let nb = norm(b);
    !na.is_empty() && na == nb
}

fn is_same_dir_legacy_helper_rename(previous_helper: &str, desired_helper: &str) -> bool {
    let prev = Path::new(previous_helper);
    let next = Path::new(desired_helper);
    let (Some(prev_dir), Some(next_dir)) = (prev.parent(), next.parent()) else {
        return false;
    };
    let (Some(prev_name), Some(next_name)) = (
        prev.file_name().and_then(|n| n.to_str()),
        next.file_name().and_then(|n| n.to_str()),
    ) else {
        return false;
    };
    same_directory_path(prev_dir, next_dir)
        && prev_name.eq_ignore_ascii_case("korvexor-gateway-desktop.exe")
        && next_name.eq_ignore_ascii_case("korvexor-gateway.exe")
}

fn known_upgrade(previous: &Values, desired: &Values) -> bool {
    let Some(desired_helper) = desired.get(HELPER) else {
        return false;
    };
    if desired != &claude_policy_values(GATEWAY_ROOT, Path::new(desired_helper)) {
        return false;
    }
    let Some(previous_helper) = previous.get(HELPER) else {
        return false;
    };
    let is_rename = is_same_dir_legacy_helper_rename(previous_helper, desired_helper);
    if previous_helper != desired_helper && !is_rename {
        return false;
    }
    let base = claude_policy_values(GATEWAY_ROOT, Path::new(previous_helper));
    if is_rename && previous == &base {
        return true;
    }
    let mut legacy = base;
    legacy.remove(MODELS);
    if previous == &legacy {
        return true;
    }
    legacy.insert(
        MODELS.into(),
        serde_json::json!([
            {"name": "korvexor/auto", "labelOverride": "Korvexor Auto"}
        ])
        .to_string(),
    );
    previous == &legacy
}

fn recorded_policy(path: &Path) -> Result<Option<PolicyRecord>, String> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Tracking {
        Pending(PendingPolicy),
        Values(Values),
        LegacyHelper(String),
    }
    let Some(source) = read(path)? else {
        return Ok(None);
    };
    let tracked = match serde_json::from_str(&source).map_err(|_| "Claude 配置记录无效")? {
        Tracking::Pending(pending) => {
            if !known_upgrade(&pending.previous, &pending.desired) {
                return Err("Claude 配置迁移记录无效".into());
            }
            PolicyRecord {
                desired: pending.desired,
                previous: Some(pending.previous),
            }
        }
        Tracking::Values(desired) => PolicyRecord {
            desired,
            previous: None,
        },
        Tracking::LegacyHelper(helper) => {
            let mut desired = claude_policy_values(GATEWAY_ROOT, Path::new(&helper));
            desired.remove(MODELS);
            PolicyRecord {
                desired,
                previous: None,
            }
        }
    };
    if !tracked.desired.contains_key(MODE) || !tracked.desired.contains_key(HELPER) {
        return Err("Claude 配置记录缺少必要的策略值".into());
    }
    Ok(Some(tracked))
}

impl PolicyRecord {
    fn complete(&self, actual: &Values) -> bool {
        actual.len() == self.desired.len()
            || self
                .previous
                .as_ref()
                .is_some_and(|previous| actual == previous)
    }

    fn owns(&self, name: &str, actual: &str) -> bool {
        self.desired.get(name).is_some_and(|value| value == actual)
            || self
                .previous
                .as_ref()
                .and_then(|values| values.get(name))
                .is_some_and(|value| value == actual)
    }

    fn verify_values(&self, actual: &Values) -> Result<(), String> {
        for name in self.desired.keys() {
            if actual
                .get(name)
                .is_some_and(|value| !self.owns(name, value))
            {
                return Err("Claude Desktop 的同名策略已被修改，当前设置已保留".into());
            }
        }
        Ok(())
    }
}

fn verify_owned(key: &Option<RegKey>, expected: &PolicyRecord) -> Result<Values, String> {
    let mut actual = Values::new();
    if let Some(key) = key {
        for name in expected.desired.keys() {
            if let Some(value) = policy_value(key, name)? {
                actual.insert(name.clone(), value);
            }
        }
    }
    expected.verify_values(&actual)?;
    Ok(actual)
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
    Ok(configured_policy(data)?.is_some_and(|values| uses_current_auto(&values)))
}

fn uses_current_auto(values: &Values) -> bool {
    values.get(MODELS) == claude_policy_values(GATEWAY_ROOT, Path::new("unused")).get(MODELS)
}

fn configured_policy(data: &Path) -> Result<Option<Values>, String> {
    let Some(expected) = recorded_policy(&record_path(data)?)? else {
        return Ok(None);
    };
    let current = registry_view(&RegKey::predef(HKEY_CURRENT_USER))?;
    if !registry_names(&registry_view(&RegKey::predef(HKEY_LOCAL_MACHINE))?)?.is_empty() {
        return Err("计算机策略优先于工具配置，仍可恢复工具写入的设置".into());
    }
    let actual = verify_owned(&current, &expected)?;
    Ok(expected.complete(&actual).then_some(actual))
}

pub(super) fn record_exists(data: &Path) -> Result<bool, String> {
    Ok(recorded_policy(&record_path(data)?)?.is_some())
}

pub(super) fn credential_referenced(helper: &Path) -> Result<bool, String> {
    let filename = helper
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("凭据助手路径无法编码")?;
    let is_renamed_exe = filename.eq_ignore_ascii_case("korvexor-gateway.exe");
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Some(key) = registry_view(&RegKey::predef(hive))? else {
            continue;
        };
        for name in [HELPER, "inferenceCredentialHelperWindows"] {
            if policy_value(&key, name)?.is_some_and(|path| {
                Path::new(&path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.eq_ignore_ascii_case(filename)
                            || (is_renamed_exe
                                && name.eq_ignore_ascii_case("korvexor-gateway-desktop.exe"))
                    })
            }) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn reconcile_helper_rename(data: &Path, helper: &Path) -> Result<bool, String> {
    let path = record_path(data)?;
    let Some(existing) = recorded_policy(&path)? else {
        return Ok(false);
    };
    if existing.previous.is_some() {
        return Ok(false);
    }
    let Some(desired_helper) = helper.to_str() else {
        return Ok(false);
    };
    let Some(previous_helper) = existing.desired.get(HELPER) else {
        return Ok(false);
    };
    if !is_same_dir_legacy_helper_rename(previous_helper, desired_helper) {
        return Ok(false);
    }
    apply(data, helper)?;
    Ok(true)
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
    let tracking = if let Some(previous) = existing {
        verify_owned(&current, &previous)?;
        if previous.desired == expected {
            previous
        } else {
            if previous.previous.is_some() || !known_upgrade(&previous.desired, &expected) {
                return Err("Claude Desktop 策略已有外部设置，请先恢复原配置".into());
            }
            // A missing Models entry in the old record does not own an existing registry value.
            if !previous.desired.contains_key(MODELS)
                && current
                    .as_ref()
                    .map(|key| policy_value(key, MODELS))
                    .transpose()?
                    .flatten()
                    .is_some()
            {
                return Err("Claude Desktop 策略已有外部设置，请先恢复原配置".into());
            }
            let pending = PolicyRecord {
                desired: expected.clone(),
                previous: Some(previous.desired),
            };
            store_policy(&path, &pending)?;
            pending
        }
    } else {
        if !registry_names(&current)?.is_empty() {
            return Err("Claude Desktop 已有用户策略，请由现有管理方式配置".into());
        }
        let tracking = PolicyRecord {
            desired: expected.clone(),
            previous: None,
        };
        store_policy(&path, &tracking)?;
        tracking
    };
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
            Some(actual) if tracking.owns(name, &actual) => {}
            None => {}
            _ => return Err("Claude Desktop 的同名策略已被修改，当前设置已保留".into()),
        }
        key.set_value(name, value)
            .map_err(|_| "无法写入 Claude Desktop 策略")?;
    }
    flush(&key)?;
    if configured_policy(data)?.as_ref() != Some(&expected) {
        return Err("Claude Desktop 策略写入后读回不一致".into());
    }
    store_policy(
        &path,
        &PolicyRecord {
            desired: expected,
            previous: None,
        },
    )
}

fn store_policy(path: &Path, expected: &PolicyRecord) -> Result<(), String> {
    let tracking = match &expected.previous {
        Some(previous) => serde_json::to_vec(&PendingPolicy {
            previous: previous.clone(),
            desired: expected.desired.clone(),
        }),
        None => serde_json::to_vec(&expected.desired),
    }
    .map_err(|_| "无法记录 Claude 配置")?;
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
    if !verify_owned(&current, &expected)?.is_empty() {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(POLICY, KEY_READ | KEY_WRITE | VIEW)
            .map_err(|_| "无法打开 Claude 用户策略")?;
        for (name, _) in expected
            .desired
            .get_key_value(MODE)
            .into_iter()
            .chain(expected.desired.iter().filter(|(name, _)| *name != MODE))
        {
            match policy_value(&key, name)? {
                Some(ref actual) if expected.owns(name, actual) => key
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
    if !verify_owned(&restored, &expected)?.is_empty() {
        return Err("Claude Desktop 策略恢复后读回不一致".into());
    }
    durable_remove(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desired() -> Values {
        claude_policy_values(GATEWAY_ROOT, Path::new("C:/test/helper.exe"))
    }

    #[test]
    fn only_actual_current_models_report_auto_configured() {
        for with_models in [false, true] {
            let previous = previous(with_models);
            let pending = PolicyRecord {
                desired: desired(),
                previous: Some(previous.clone()),
            };
            assert!(pending.complete(&previous));
            assert!(!uses_current_auto(&previous));
            assert!(pending.complete(&desired()));
            assert!(uses_current_auto(&desired()));
            let mut incomplete = desired();
            incomplete.remove(MODE);
            assert!(!pending.complete(&incomplete));
            assert!(!pending.complete(&Values::new()));
        }
    }

    fn previous(with_models: bool) -> Values {
        let mut previous = desired();
        previous.remove(MODELS);
        if with_models {
            previous.insert(
                MODELS.into(),
                serde_json::json!([
                    {"name": "korvexor/auto", "labelOverride": "Korvexor Auto"}
                ])
                .to_string(),
            );
        }
        previous
    }

    #[test]
    fn only_known_old_profiles_can_migrate_without_helper_relocation() {
        for with_models in [false, true] {
            let previous = previous(with_models);
            assert!(known_upgrade(&previous, &desired()));
            for name in previous.keys() {
                let mut edited = previous.clone();
                edited.insert(name.clone(), "user edit".into());
                assert!(!known_upgrade(&edited, &desired()), "{name}");
            }
            let mut relocated = desired();
            relocated.insert(HELPER.into(), "C:/another/helper.exe".into());
            assert!(!known_upgrade(&previous, &relocated));
        }
    }

    #[test]
    fn pending_ownership_accepts_every_partial_apply_and_restore_state() {
        for with_models in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(RECORD);
            let pending = PolicyRecord {
                desired: desired(),
                previous: Some(previous(with_models)),
            };
            store_policy(&path, &pending).unwrap();
            let pending = recorded_policy(&path).unwrap().unwrap();
            let mut actual = pending.previous.clone().unwrap();
            pending.verify_values(&actual).unwrap();
            // Applying can stop after any individual write; the persisted journal owns both sides.
            for (name, value) in &pending.desired {
                actual.insert(name.clone(), value.clone());
                pending.verify_values(&actual).unwrap();
            }
            for before_upgrade in [true, false] {
                let mut actual = if before_upgrade {
                    pending.previous.clone().unwrap()
                } else {
                    actual.clone()
                };
                for name in pending.desired.keys() {
                    if let Some(value) = actual.get(name) {
                        assert!(pending.owns(name, value));
                    }
                    actual.remove(name);
                    pending.verify_values(&actual).unwrap();
                }
                assert!(actual.is_empty());
            }
            // A completed journal no longer grants ownership of the old model value.
            let completed = PolicyRecord {
                desired: desired(),
                previous: None,
            };
            store_policy(&path, &completed).unwrap();
            assert_eq!(recorded_policy(&path).unwrap(), Some(completed.clone()));
            assert!(completed.verify_values(&previous(true)).is_err());
        }
    }

    #[test]
    fn pending_ownership_rejects_user_changes_and_does_not_own_unrelated_values() {
        let pending = PolicyRecord {
            desired: desired(),
            previous: Some(previous(true)),
        };
        for name in pending.desired.keys() {
            let mut edited = desired();
            edited.insert(name.clone(), "user edit".into());
            assert!(pending.verify_values(&edited).is_err(), "{name}");
        }
        let mut actual = desired();
        actual.insert("unrelatedPolicy".into(), "keep".into());
        pending.verify_values(&actual).unwrap();
        assert!(!pending.owns("unrelatedPolicy", "keep"));
    }

    #[test]
    fn legacy_helper_and_map_records_remain_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD);
        std::fs::write(&path, serde_json::to_vec("C:/test/helper.exe").unwrap()).unwrap();
        assert_eq!(
            recorded_policy(&path).unwrap().unwrap().desired,
            previous(false)
        );
        for values in [previous(false), previous(true), desired()] {
            std::fs::write(&path, serde_json::to_vec(&values).unwrap()).unwrap();
            assert_eq!(
                recorded_policy(&path).unwrap(),
                Some(PolicyRecord {
                    desired: values,
                    previous: None
                })
            );
        }
    }

    #[test]
    fn pending_record_cannot_claim_arbitrary_previous_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD);
        let mut previous = previous(true);
        previous.insert(HELPER.into(), "C:/user/helper.exe".into());
        std::fs::write(
            &path,
            serde_json::to_vec(&PendingPolicy {
                previous,
                desired: desired(),
            })
            .unwrap(),
        )
        .unwrap();
        assert!(recorded_policy(&path).is_err());
    }

    #[test]
    fn pending_migration_record_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD);
        let desired = claude_policy_values(GATEWAY_ROOT, Path::new("C:/test/helper.exe"));
        let mut previous = desired.clone();
        previous.remove(MODELS);
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "previous": previous, "desired": desired
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(recorded_policy(&path).unwrap().is_some());
    }

    #[test]
    fn known_upgrade_allows_same_dir_binary_rename_and_rejects_relocation() {
        let old_same_dir = claude_policy_values(
            GATEWAY_ROOT,
            Path::new(r"C:\Program Files\Korvexor Gateway\korvexor-gateway-desktop.exe"),
        );
        let new_same_dir = claude_policy_values(
            GATEWAY_ROOT,
            Path::new(r"C:\Program Files\Korvexor Gateway\korvexor-gateway.exe"),
        );
        assert!(known_upgrade(&old_same_dir, &new_same_dir));

        let mut old_without_models = old_same_dir.clone();
        old_without_models.remove(MODELS);
        assert!(known_upgrade(&old_without_models, &new_same_dir));

        let mut old_legacy_auto = old_same_dir.clone();
        old_legacy_auto.insert(
            MODELS.into(),
            serde_json::json!([
                {"name": "korvexor/auto", "labelOverride": "Korvexor Auto"}
            ])
            .to_string(),
        );
        assert!(known_upgrade(&old_legacy_auto, &new_same_dir));

        // Different directory must be rejected even with the old/new filenames.
        let other_dir = claude_policy_values(
            GATEWAY_ROOT,
            Path::new(r"D:\Other\Korvexor Gateway\korvexor-gateway.exe"),
        );
        assert!(!known_upgrade(&old_same_dir, &other_dir));

        // Reverse rename or arbitrary helper rename must be rejected.
        assert!(!known_upgrade(&new_same_dir, &old_same_dir));
        let arbitrary = claude_policy_values(
            GATEWAY_ROOT,
            Path::new(r"C:\Program Files\Korvexor Gateway\other.exe"),
        );
        assert!(!known_upgrade(&old_same_dir, &arbitrary));
    }
}
