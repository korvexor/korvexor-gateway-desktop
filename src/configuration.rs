use crate::gateway::AUTO_MODEL;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table, value};

const PROVIDER: &str = "korvexor";
const CONFIG: &str = "config.toml";
const JOURNAL: &str = ".korvexor-desktop.json";

#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Provider {
    base_url: String,
    model: String,
    helper: String,
}

#[derive(Deserialize, Serialize)]
struct Journal {
    original_model: Option<String>,
    original_provider: Option<String>,
    had_file: bool,
    had_providers: bool,
    applied: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_model: Option<String>,
}

impl Journal {
    fn owned_model(&self, doc: &DocumentMut) -> Option<&str> {
        std::iter::once(self.applied.model.as_str())
            .chain(self.pending_model.as_deref())
            .find(|model| matches_applied(doc, &self.applied, model))
    }
}

pub fn apply_codex(dir: &Path, root: &str, model: &str, helper: &Path) -> Result<(), String> {
    let _lock = lock(dir)?;
    let config = checked_path(dir, CONFIG)?;
    let journal_path = checked_path(dir, JOURNAL)?;
    let source = read(&config)?;
    let mut doc = parse(source.as_deref())?;
    let requested = Provider {
        base_url: format!("{}/v1", root.trim_end_matches('/')),
        model: model.to_owned(),
        helper: helper.to_str().ok_or("凭据助手路径无法编码")?.to_owned(),
    };

    let mut journal = match read_journal(&journal_path)? {
        Some(mut journal) => {
            if journal.owned_model(&doc).is_none() && !matches_original(&doc, &journal)? {
                return Err("Codex 配置存在外部改动".into());
            }
            if journal.applied != requested {
                if requested.model != AUTO_MODEL
                    || journal.applied.base_url != requested.base_url
                    || journal.applied.helper != requested.helper
                {
                    return Err("模型或助手路径已改变，请先恢复原配置".into());
                }
                if journal.pending_model.as_deref() != Some(AUTO_MODEL) {
                    journal.pending_model = Some(requested.model.clone());
                    write_journal(&journal_path, &journal)?;
                }
            } else if journal.pending_model.is_some() {
                return Err("Codex 自动选型配置尚未完成，请重试配置".into());
            }
            journal
        }
        None => {
            if configured_provider(&doc)?.is_some() {
                return Err("Codex 已有同名 Korvexor provider".into());
            }
            let journal = Journal {
                original_model: capture(&doc, "model")?,
                original_provider: capture(&doc, "model_provider")?,
                had_file: source.is_some(),
                had_providers: doc.contains_key("model_providers"),
                applied: requested.clone(),
                pending_model: None,
            };
            write_journal(&journal_path, &journal)?;
            journal
        }
    };

    if !matches_applied(&doc, &requested, &requested.model) {
        write_codex_configuration(&config, &source, &mut doc, &requested)?;
    }
    if journal.pending_model.take().is_some() {
        journal.applied = requested;
        write_journal(&journal_path, &journal)?;
    }
    Ok(())
}

fn write_codex_configuration(
    config: &Path,
    source: &Option<String>,
    doc: &mut DocumentMut,
    requested: &Provider,
) -> Result<(), String> {
    replace_string(doc, "model", &requested.model);
    replace_string(doc, "model_provider", PROVIDER);
    if !doc.contains_key("model_providers") {
        doc["model_providers"] = Item::Table(Table::new());
        doc["model_providers"]
            .as_table_mut()
            .unwrap()
            .set_implicit(true);
    }
    let mut provider = Table::new();
    provider["name"] = value("Korvexor");
    provider["base_url"] = value(&requested.base_url);
    provider["wire_api"] = value("responses");
    let mut auth = Table::new();
    auth["command"] = value(&requested.helper);
    auth["args"] = value(
        ["--credential", "codex"]
            .into_iter()
            .collect::<toml_edit::Array>(),
    );
    provider["auth"] = Item::Table(auth);
    doc["model_providers"]
        .as_table_mut()
        .ok_or("Codex model_providers 格式不受支持")?
        .insert(PROVIDER, Item::Table(provider));

    check_unchanged(config, source)?;
    atomic_write(config, doc.to_string().as_bytes())?;
    if !matches_applied(
        &parse(read(config)?.as_deref())?,
        requested,
        &requested.model,
    ) {
        return Err("Codex 配置写入后读回不一致".into());
    }
    Ok(())
}

pub fn restore_codex(dir: &Path) -> Result<(), String> {
    let _lock = lock(dir)?;
    let config = checked_path(dir, CONFIG)?;
    let journal_path = checked_path(dir, JOURNAL)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(());
    };
    let source = read(&config)?;
    let mut doc = parse(source.as_deref())?;
    if !matches_original(&doc, &journal)? {
        if journal.owned_model(&doc).is_none() {
            return Err("用户已修改相同的 Codex 设置，当前内容已保留".into());
        }
        restore_item(&mut doc, "model", journal.original_model.as_deref())?;
        restore_item(
            &mut doc,
            "model_provider",
            journal.original_provider.as_deref(),
        )?;
        let providers = doc["model_providers"]
            .as_table_mut()
            .ok_or("Codex provider 格式无效")?;
        providers.remove(PROVIDER);
        if !journal.had_providers && providers.is_empty() {
            doc.remove("model_providers");
        }
        check_unchanged(&config, &source)?;
        let restored = doc.to_string();
        if !journal.had_file && restored.trim().is_empty() {
            durable_remove(&config)?;
        } else {
            atomic_write(&config, restored.as_bytes())?;
        }
    }
    if !matches_original(&parse(read(&config)?.as_deref())?, &journal)? {
        return Err("Codex 原配置恢复后读回不一致".into());
    }
    durable_remove(&journal_path)
}

pub fn codex_is_configured(dir: &Path) -> Result<bool, String> {
    codex_configured_model(dir).map(|model| model.is_some())
}

pub(crate) fn codex_record_exists(dir: &Path) -> Result<bool, String> {
    Ok(read_journal(&checked_path(dir, JOURNAL)?)?.is_some())
}

pub(crate) fn codex_configured_model(dir: &Path) -> Result<Option<String>, String> {
    let journal_path = checked_path(dir, JOURNAL)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(None);
    };
    let config = checked_path(dir, CONFIG)?;
    let source = read(&config)?;
    let doc = parse(source.as_deref())?;
    if let Some(model) = journal.owned_model(&doc) {
        return Ok(Some(model.to_owned()));
    }
    if matches_original(&doc, &journal)? {
        return Ok(None);
    }
    Err("Codex 配置存在外部改动".into())
}

pub(crate) fn codex_credential_referenced(dir: &Path) -> Result<bool, String> {
    let path = checked_path(dir, CONFIG)?;
    let source = read(&path)?;
    let doc = parse(source.as_deref())?;
    Ok(configured_provider(&doc)?.is_some())
}

pub fn claude_profile(root: &str, helper: &Path) -> String {
    claude_profile_settings(root, helper).to_string()
}

pub(crate) fn claude_profile_settings(root: &str, helper: &Path) -> serde_json::Value {
    serde_json::json!({
        "inferenceProvider": "gateway",
        "inferenceCredentialKind": "helper-script",
        "inferenceGatewayBaseUrl": root.trim_end_matches('/'),
        "inferenceGatewayAuthScheme": "bearer",
        "inferenceCredentialHelper": helper,
        "inferenceCredentialHelperArgs": ["--credential", "claude"],
        "inferenceCustomHeaders": {"X-Korvexor-Protocol": "anthropic"},
        "inferenceModels": [{"name": AUTO_MODEL, "labelOverride": "Korvexor Auto"}]
    })
}

pub fn claude_policy_values(root: &str, helper: &Path) -> BTreeMap<String, String> {
    let profile: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&claude_profile(root, helper))
            .expect("generated profile is an object");
    let mut values = profile
        .into_iter()
        .map(|(name, value)| {
            let setting = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            (name, setting)
        })
        .collect::<BTreeMap<_, _>>();
    values.insert("deploymentMode".into(), "3p".into());
    values
}

fn parse(text: Option<&str>) -> Result<DocumentMut, String> {
    text.unwrap_or_default()
        .parse()
        .map_err(|_| "Codex 配置 TOML 无法解析".into())
}

fn configured_provider(doc: &DocumentMut) -> Result<Option<&Table>, String> {
    let Some(providers) = doc.get("model_providers") else {
        return Ok(None);
    };
    let providers = providers
        .as_table()
        .ok_or("Codex model_providers 格式不受支持")?;
    providers
        .get(PROVIDER)
        .map(|provider| {
            provider
                .as_table()
                .ok_or_else(|| "现有 Korvexor provider 格式不受支持".into())
        })
        .transpose()
}

fn capture(doc: &DocumentMut, name: &str) -> Result<Option<String>, String> {
    doc.get(name)
        .map(|item| {
            item.as_str()
                .ok_or("Codex 模型或 provider 字段格式不受支持")?;
            Ok(item.to_string())
        })
        .transpose()
}

fn captured_item(name: &str, raw: &str) -> Result<Item, String> {
    let mut recorded = parse(Some(&format!("{name} ={raw}")))?;
    if recorded.len() != 1 {
        return Err("配置记录格式无效".into());
    }
    recorded
        .remove(name)
        .filter(|item| item.as_str().is_some())
        .ok_or_else(|| "配置记录格式无效".into())
}

fn matches_original(doc: &DocumentMut, journal: &Journal) -> Result<bool, String> {
    let model = journal
        .original_model
        .as_deref()
        .map(|raw| captured_item("model", raw))
        .transpose()?;
    let provider = journal
        .original_provider
        .as_deref()
        .map(|raw| captured_item("model_provider", raw))
        .transpose()?;
    Ok(configured_provider(doc)?.is_none()
        && same_value(doc, "model", model.as_ref())
        && same_value(doc, "model_provider", provider.as_ref()))
}

fn same_value(doc: &DocumentMut, name: &str, expected: Option<&Item>) -> bool {
    match (doc.get(name), expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => actual.as_str() == expected.as_str(),
        _ => false,
    }
}

fn matches_applied(doc: &DocumentMut, expected: &Provider, model: &str) -> bool {
    let Ok(Some(table)) = configured_provider(doc) else {
        return false;
    };
    let Some(auth) = table.get("auth").and_then(Item::as_table) else {
        return false;
    };
    doc.get("model").and_then(Item::as_str) == Some(model)
        && doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER)
        && table.len() == 4
        && table.get("name").and_then(Item::as_str) == Some("Korvexor")
        && table.get("wire_api").and_then(Item::as_str) == Some("responses")
        && table.get("base_url").and_then(Item::as_str) == Some(&expected.base_url)
        && auth.len() == 2
        && auth.get("command").and_then(Item::as_str) == Some(&expected.helper)
        && auth
            .get("args")
            .and_then(Item::as_array)
            .is_some_and(|args| {
                args.len() == 2
                    && args.get(0).and_then(toml_edit::Value::as_str) == Some("--credential")
                    && args.get(1).and_then(toml_edit::Value::as_str) == Some("codex")
            })
}

fn replace_string(doc: &mut DocumentMut, name: &str, replacement: &str) {
    let mut new_value = toml_edit::Value::from(replacement);
    if let Some(old) = doc.get(name).and_then(Item::as_value) {
        *new_value.decor_mut() = old.decor().clone();
    }
    doc[name] = Item::Value(new_value);
}

fn restore_item(doc: &mut DocumentMut, name: &str, original: Option<&str>) -> Result<(), String> {
    match original {
        Some(raw) => {
            let original = captured_item(name, raw)?;
            replace_string(doc, name, original.as_str().ok_or("配置记录格式无效")?);
        }
        None => {
            doc.remove(name);
        }
    }
    Ok(())
}

fn lock(dir: &Path) -> Result<File, String> {
    operation_lock(dir, ".korvexor-desktop.lock")
}

pub(crate) fn operation_lock(dir: &Path, name: &str) -> Result<File, String> {
    let path = checked_path(dir, name)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io_error)?;
    fs2::FileExt::try_lock_exclusive(&file).map_err(|_| "另一个配置操作正在运行")?;
    Ok(file)
}

pub(crate) fn checked_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let metadata = fs::symlink_metadata(dir).map_err(io_error)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err("配置目录不是普通目录".into());
    }
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if is_link(&metadata) || !metadata.is_file() => {
            Err("配置路径不是普通文件".into())
        }
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(io_error(error)),
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(error)),
    }
}

fn read_journal(path: &Path) -> Result<Option<Journal>, String> {
    read(path)?
        .map(|text| serde_json::from_str(&text).map_err(|_| "配置记录无法解析".into()))
        .transpose()
}

fn write_journal(path: &Path, journal: &Journal) -> Result<(), String> {
    let data = serde_json::to_vec(journal).map_err(|_| "无法记录配置事务")?;
    atomic_write(path, &data)
}

fn check_unchanged(path: &Path, before: &Option<String>) -> Result<(), String> {
    if &read(path)? != before {
        return Err("配置在写入前发生变化，请重试".into());
    }
    Ok(())
}

pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("配置路径缺少目录")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    staged.write_all(data).map_err(io_error)?;
    staged.as_file().sync_all().map_err(io_error)?;
    staged
        .persist(path)
        .map_err(|error| io_error(error.error))?;
    sync_directory(parent)
}

pub(crate) fn durable_remove(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or("配置路径缺少目录")?;
    match fs::remove_file(path) {
        Ok(()) => sync_directory(parent),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

fn sync_directory(_parent: &Path) -> Result<(), String> {
    #[cfg(unix)]
    File::open(_parent)
        .and_then(|dir| dir.sync_all())
        .map_err(io_error)?;
    Ok(())
}

fn io_error(error: io::Error) -> String {
    format!("配置文件访问失败（{}）", error.kind())
}
