use super::{
    atomic_write, atomic_write_when, checked_path, durable_remove, operation_lock, read,
};
use crate::gateway::{AUTO_MODEL, CODEX_CATALOG_PATH};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value, value};

const PROVIDER: &str = "korvexor";
const CONFIG: &str = "config.toml";
const JOURNAL: &str = ".korvexor-desktop.json";
const MODELS_CACHE: &str = "models_cache.json";
const PROVIDER_NAME: &str = "Korvexor";
const WIRE_API: &str = "responses";
const CATALOG_URL: &str = "model_catalog_url";
const CATALOG_JSON: &str = "model_catalog_json";
const HELPER_ARGS: [&str; 2] = ["--credential", "codex"];
const HELPER_TIMEOUT_MS: i64 = 10_000;

#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Provider {
    base_url: String,
    model: String,
    helper: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_url: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    clears_catalog_json: bool,
}

#[derive(Deserialize, Serialize)]
struct Journal {
    original_model: Option<String>,
    original_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_catalog_json: Option<String>,
    had_file: bool,
    had_providers: bool,
    applied: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<PendingBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_model: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct PendingBinding {
    before: [u8; 32],
    // Keep the original binding digest valid for interrupted transactions from older versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before_catalog: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before_catalog_json: Option<[u8; 32]>,
    requested: Provider,
}

impl Journal {
    fn applied_binding(&self, doc: &DocumentMut) -> Result<Provider, String> {
        if let Some(pending) = &self.pending {
            if matches_applied(doc, &pending.requested) {
                return Ok(pending.requested.clone());
            }
            if binding_digest(doc)? != pending.before {
                return Err("Codex 的待恢复配置与当前内容冲突，已保留现有文件".into());
            }
            if let Some(before_catalog) = pending.before_catalog
                && catalog_digest(doc)? != before_catalog
            {
                return Err("Codex 的待恢复模型目录与当前内容冲突，已保留现有文件".into());
            }
            if let Some(before_catalog_json) = pending.before_catalog_json
                && catalog_json_digest(doc)? != before_catalog_json
            {
                return Err("Codex 的待恢复模型目录与当前内容冲突，已保留现有文件".into());
            }
        } else if let Some(model) = &self.pending_model {
            let newer = Provider {
                model: model.clone(),
                ..self.applied.clone()
            };
            if matches_applied(doc, &newer) {
                return Ok(newer);
            }
            if !matches_applied(doc, &self.applied) && !matches_original(doc, self)? {
                return Err("Codex 的待恢复模型与当前内容冲突，已保留现有文件".into());
            }
        }
        Ok(self.applied.clone())
    }
}

pub fn apply_codex(dir: &Path, root: &str, model: &str, helper: &Path) -> Result<(), String> {
    apply_codex_with_catalog(dir, root, model, helper, false)
}

pub(crate) fn apply_codex_with_catalog(
    dir: &Path,
    root: &str,
    model: &str,
    helper: &Path,
    catalog_available: bool,
) -> Result<(), String> {
    let _lock = lock(dir)?;
    apply_codex_locked(dir, root, model, helper, catalog_available)
}

fn apply_codex_locked(
    dir: &Path,
    root: &str,
    model: &str,
    helper: &Path,
    catalog_available: bool,
) -> Result<(), String> {
    let config = checked_path(dir, CONFIG)?;
    let journal_path = checked_path(dir, JOURNAL)?;
    let source = read(&config)?;
    let current = parse(source.as_deref())?;
    let existing = read_journal(&journal_path)?;
    let current_provider = configured_provider(&current)?;
    if existing.is_none() && current_provider.is_some() {
        return Err("Codex 已有同名 Korvexor provider".into());
    }
    let applied = existing
        .as_ref()
        .map(|journal| journal.applied_binding(&current))
        .transpose()?;
    let current_catalog = current_provider.and_then(|provider| provider.get(CATALOG_URL));
    let managed_catalog = applied
        .as_ref()
        .and_then(|provider| provider.catalog_url.as_deref());
    let catalog_url = match current_catalog {
        Some(item) if item.as_str() != managed_catalog || managed_catalog.is_none() => None,
        _ if catalog_available && model == AUTO_MODEL => Some(format!(
            "{}{CODEX_CATALOG_PATH}",
            root.trim_end_matches('/')
        )),
        Some(_) => managed_catalog.map(str::to_owned),
        None => None,
    };
    // A top-level `model_catalog_json` forces Codex into a static local catalog and bypasses
    // `model_providers.korvexor.model_catalog_url`. Stash and clear it while remote catalog is active.
    let captured_catalog_json = if catalog_url.is_some() {
        capture(&current, CATALOG_JSON)?
    } else {
        None
    };
    let clears_catalog_json = catalog_url.is_some()
        && (captured_catalog_json.is_some()
            || existing
                .as_ref()
                .is_some_and(|journal| journal.original_catalog_json.is_some())
            || applied
                .as_ref()
                .is_some_and(|provider| provider.clears_catalog_json));
    let requested = Provider {
        base_url: format!("{}/v1", root.trim_end_matches('/')),
        model: model.to_owned(),
        helper: helper.to_str().ok_or("凭据助手路径无法编码")?.to_owned(),
        catalog_url,
        clears_catalog_json,
    };

    let mut merged = current.clone();
    merge_codex_configuration(&mut merged, &requested)?;
    let creating = existing.is_none();
    let mut write_tracking = creating;
    let mut journal = match existing.zip(applied) {
        Some((mut journal, last)) => {
            write_tracking |= journal.pending.is_some() || journal.pending_model.is_some();
            if journal.original_catalog_json.is_none() && captured_catalog_json.is_some() {
                journal.original_catalog_json = captured_catalog_json;
                write_tracking = true;
            }
            journal.applied = last;
            journal.pending = None;
            journal.pending_model = None;
            journal
        }
        None => Journal {
            original_model: capture(&current, "model")?,
            original_provider: capture(&current, "model_provider")?,
            original_catalog_json: captured_catalog_json,
            had_file: source.is_some(),
            had_providers: current.contains_key("model_providers"),
            applied: requested.clone(),
            pending: None,
            pending_model: None,
        },
    };
    if creating || journal.applied != requested {
        journal.pending = Some(PendingBinding {
            before: binding_digest(&current)?,
            before_catalog: requested
                .catalog_url
                .as_ref()
                .map(|_| catalog_digest(&current))
                .transpose()?,
            before_catalog_json: requested
                .clears_catalog_json
                .then(|| catalog_json_digest(&current))
                .transpose()?,
            requested: requested.clone(),
        });
        write_tracking = true;
    }
    if write_tracking {
        write_journal(&journal_path, &journal)?;
    }
    write_codex_config(&config, &source, Some(&merged.to_string()))?;
    if journal.pending.take().is_some() {
        journal.applied = requested;
        write_journal(&journal_path, &journal)?;
    }
    clear_models_cache(dir);
    Ok(())
}

pub(crate) fn is_same_dir_legacy_helper_rename(
    previous_helper: &str,
    current_helper: &Path,
) -> bool {
    let prev = Path::new(previous_helper);
    let (Some(prev_dir), Some(next_dir)) = (prev.parent(), current_helper.parent()) else {
        return false;
    };
    let (Some(prev_name), Some(next_name)) = (
        prev.file_name().and_then(|n| n.to_str()),
        current_helper.file_name().and_then(|n| n.to_str()),
    ) else {
        return false;
    };
    let same_dir = if prev_dir == next_dir {
        true
    } else if cfg!(windows) {
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        };
        let a = norm(prev_dir);
        let b = norm(next_dir);
        !a.is_empty() && a == b
    } else {
        false
    };
    if !same_dir {
        return false;
    }
    (prev_name.eq_ignore_ascii_case("korvexor-gateway-desktop.exe")
        && next_name.eq_ignore_ascii_case("korvexor-gateway.exe"))
        || (prev_name == "korvexor-gateway-desktop" && next_name == "korvexor-gateway")
}

pub(crate) fn codex_needs_catalog_reconcile(dir: &Path) -> Result<bool, String> {
    if !dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
        return Ok(false);
    }
    let journal_path = checked_path(dir, JOURNAL)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(false);
    };
    if journal.pending.is_some() || journal.pending_model.is_some() {
        return Ok(false);
    }
    if journal.applied.model != AUTO_MODEL {
        return Ok(false);
    }
    let config = checked_path(dir, CONFIG)?;
    let source = read(&config)?;
    let doc = parse(source.as_deref())?;
    if !matches_applied(&doc, &journal.applied) {
        return Ok(false);
    }
    let Some(provider) = configured_provider(&doc)? else {
        return Ok(false);
    };
    Ok(provider.get(CATALOG_URL).is_none())
}

pub(crate) fn reconcile_codex_managed_config(
    dir: &Path,
    root: &str,
    current_helper: &Path,
    catalog_available: bool,
) -> Result<bool, String> {
    if !dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
        return Ok(false);
    }
    let _lock = lock(dir)?;
    let journal_path = checked_path(dir, JOURNAL)?;
    let Some(journal) = read_journal(&journal_path)? else {
        return Ok(false);
    };
    if journal.pending.is_some() || journal.pending_model.is_some() {
        return Ok(false);
    }
    let config = checked_path(dir, CONFIG)?;
    let source = read(&config)?;
    let doc = parse(source.as_deref())?;
    if !matches_applied(&doc, &journal.applied) {
        return Ok(false);
    }
    let Some(provider) = configured_provider(&doc)? else {
        return Ok(false);
    };
    let needs_helper_migration =
        is_same_dir_legacy_helper_rename(&journal.applied.helper, current_helper);
    let needs_requires_openai_auth = provider
        .get("requires_openai_auth")
        .and_then(Item::as_bool)
        != Some(false);
    let needs_catalog_url = catalog_available
        && journal.applied.model == AUTO_MODEL
        && provider.get(CATALOG_URL).is_none();
    let needs_timeout = provider
        .get("auth")
        .and_then(Item::as_table_like)
        .is_some_and(|auth| auth.get("timeout_ms").is_none());
    if !needs_helper_migration
        && !needs_requires_openai_auth
        && !needs_catalog_url
        && !needs_timeout
    {
        return Ok(false);
    }
    let target_helper = if needs_helper_migration {
        current_helper
    } else {
        Path::new(&journal.applied.helper)
    };
    apply_codex_locked(
        dir,
        root,
        &journal.applied.model,
        target_helper,
        catalog_available,
    )?;
    Ok(true)
}

fn clear_models_cache(dir: &Path) {
    if let Ok(path) = checked_path(dir, MODELS_CACHE) {
        let _ = durable_remove(&path);
    }
}

fn merge_codex_configuration(doc: &mut DocumentMut, requested: &Provider) -> Result<(), String> {
    require_strings(doc.as_table(), &["model", "model_provider"])?;
    if requested.clears_catalog_json {
        require_strings(doc.as_table(), &[CATALOG_JSON])?;
    }
    if !doc.contains_key("model_providers") {
        let mut providers = Table::new();
        providers.set_implicit(true);
        doc["model_providers"] = Item::Table(providers);
    }
    let providers = doc["model_providers"]
        .as_table_like_mut()
        .ok_or("Codex model_providers 格式不受支持")?;
    let provider = table_entry(providers, PROVIDER)?;
    require_strings(provider, &["name", "base_url", "wire_api"])?;
    if !supports_helper_auth(provider) {
        return Err("Codex 的 Korvexor provider 已有不兼容的认证设置，当前内容已保留".into());
    }
    if !provider.contains_key("name") {
        provider.insert("name", value(PROVIDER_NAME));
    }
    set_value(provider, "base_url", Value::from(&requested.base_url));
    set_value(provider, "wire_api", Value::from(WIRE_API));
    set_value(provider, "requires_openai_auth", Value::from(false));
    if let Some(url) = &requested.catalog_url {
        set_value(provider, CATALOG_URL, Value::from(url));
    }
    let auth = table_entry(provider, "auth")?;
    require_strings(auth, &["command"])?;
    if auth.get("args").is_some_and(|item| {
        !item
            .as_array()
            .is_some_and(|args| args.iter().all(|arg| arg.as_str().is_some()))
    }) {
        return Err("Codex auth.args 必须是字符串数组".into());
    }
    if auth
        .get("timeout_ms")
        .is_some_and(|item| item.as_integer().is_none())
    {
        return Err("Codex auth.timeout_ms 必须是整数".into());
    }
    set_value(auth, "command", Value::from(&requested.helper));
    set_value(
        auth,
        "args",
        Value::Array(HELPER_ARGS.into_iter().collect()),
    );
    if !auth.contains_key("timeout_ms") {
        auth.insert("timeout_ms", value(HELPER_TIMEOUT_MS));
    }
    set_value(doc.as_table_mut(), "model", Value::from(&requested.model));
    set_value(doc.as_table_mut(), "model_provider", Value::from(PROVIDER));
    if requested.clears_catalog_json {
        doc.remove(CATALOG_JSON);
    }
    Ok(())
}

pub fn restore_codex(dir: &Path) -> Result<(), String> {
    let _lock = lock(dir)?;
    let config = checked_path(dir, CONFIG)?;
    let journal_path = checked_path(dir, JOURNAL)?;
    let Some(mut journal) = read_journal(&journal_path)? else {
        return Ok(());
    };
    let source = read(&config)?;
    let mut doc = parse(source.as_deref())?;
    let applied = journal.applied_binding(&doc)?;
    if doc.get("model").and_then(Item::as_str) == Some(&applied.model) {
        restore_item(&mut doc, "model", journal.original_model.as_deref())?;
    }
    if doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER) {
        restore_item(
            &mut doc,
            "model_provider",
            journal.original_provider.as_deref(),
        )?;
    }
    if applied.clears_catalog_json
        && doc.get(CATALOG_JSON).is_none()
        && journal.original_catalog_json.is_some()
    {
        restore_item(
            &mut doc,
            CATALOG_JSON,
            journal.original_catalog_json.as_deref(),
        )?;
    }
    restore_managed_provider(&mut doc, &applied, journal.had_providers)?;
    if journal.pending.is_some() || journal.pending_model.is_some() {
        journal.applied = applied;
        journal.pending = None;
        journal.pending_model = None;
        write_journal(&journal_path, &journal)?;
    }
    let restored = doc.to_string();
    let keep_file = source.is_some() && (journal.had_file || !restored.trim().is_empty());
    write_codex_config(&config, &source, keep_file.then_some(restored.as_str()))?;
    clear_models_cache(dir);
    durable_remove(&journal_path)
}

fn restore_managed_provider(
    doc: &mut DocumentMut,
    applied: &Provider,
    had_providers: bool,
) -> Result<(), String> {
    if configured_provider(doc)?.is_none() {
        return Ok(());
    }
    let providers = doc["model_providers"].as_table_like_mut().unwrap();
    let provider = providers
        .get_mut(PROVIDER)
        .and_then(Item::as_table_like_mut)
        .unwrap();
    if let Some(auth) = provider.get("auth") {
        if !auth
            .as_table_like()
            .is_some_and(|auth| matches_managed_auth(auth, applied))
        {
            return Err("Codex 的凭据助手设置已被修改，当前内容已保留".into());
        }
        provider.remove("auth");
    }
    if provider.get("base_url").and_then(Item::as_str) == Some(&applied.base_url) {
        provider.remove("base_url");
    }
    if provider.get("wire_api").and_then(Item::as_str) == Some(WIRE_API) {
        provider.remove("wire_api");
    }
    if provider
        .get("requires_openai_auth")
        .and_then(Item::as_bool)
        == Some(false)
    {
        provider.remove("requires_openai_auth");
    }
    if let Some(url) = &applied.catalog_url
        && provider.get(CATALOG_URL).and_then(Item::as_str) == Some(url)
    {
        provider.remove(CATALOG_URL);
    }
    if provider.is_empty()
        || (provider.len() == 1
            && provider.get("name").and_then(Item::as_str) == Some(PROVIDER_NAME))
    {
        providers.remove(PROVIDER);
    } else if !provider.contains_key("name") {
        // Codex requires a name even when only user-added provider settings remain.
        provider.insert("name", value(PROVIDER_NAME));
    }
    if !had_providers && providers.is_empty() {
        doc.remove("model_providers");
    }
    Ok(())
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
    let applied = journal.applied_binding(&doc)?;
    if matches_applied(&doc, &applied) {
        return Ok(Some(applied.model));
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
    Ok(configured_provider(&doc)?.is_some_and(|provider| provider.contains_key("auth")))
}

fn parse(text: Option<&str>) -> Result<DocumentMut, String> {
    text.unwrap_or_default()
        .parse()
        .map_err(|_| "Codex 配置 TOML 无法解析".into())
}

fn configured_provider(doc: &DocumentMut) -> Result<Option<&dyn TableLike>, String> {
    let Some(providers) = doc.get("model_providers") else {
        return Ok(None);
    };
    let providers = providers
        .as_table_like()
        .ok_or("Codex model_providers 格式不受支持")?;
    providers
        .get(PROVIDER)
        .map(|provider| {
            provider
                .as_table_like()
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
    let catalog_json = journal
        .original_catalog_json
        .as_deref()
        .map(|raw| captured_item(CATALOG_JSON, raw))
        .transpose()?;
    Ok(configured_provider(doc)?.is_none()
        && same_value(doc, "model", model.as_ref())
        && same_value(doc, "model_provider", provider.as_ref())
        && (journal.original_catalog_json.is_none()
            || same_value(doc, CATALOG_JSON, catalog_json.as_ref())))
}

fn same_value(doc: &DocumentMut, name: &str, expected: Option<&Item>) -> bool {
    match (doc.get(name), expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => actual.as_str() == expected.as_str(),
        _ => false,
    }
}

fn supports_helper_auth(provider: &dyn TableLike) -> bool {
    !provider.contains_key("env_key")
        && !provider.contains_key("experimental_bearer_token")
        && provider
            .get("requires_openai_auth")
            .is_none_or(|value| value.as_bool() == Some(false))
}

fn matches_applied(doc: &DocumentMut, expected: &Provider) -> bool {
    let Ok(Some(provider)) = configured_provider(doc) else {
        return false;
    };
    let Some(auth) = provider.get("auth").and_then(Item::as_table_like) else {
        return false;
    };
    doc.get("model").and_then(Item::as_str) == Some(&expected.model)
        && doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER)
        && provider.get("name").and_then(Item::as_str).is_some()
        && provider.get("wire_api").and_then(Item::as_str) == Some(WIRE_API)
        && provider.get("base_url").and_then(Item::as_str) == Some(&expected.base_url)
        && expected
            .catalog_url
            .as_ref()
            .is_none_or(|url| provider.get(CATALOG_URL).and_then(Item::as_str) == Some(url))
        && (!expected.clears_catalog_json || doc.get(CATALOG_JSON).is_none())
        && supports_helper_auth(provider)
        && matches_helper(auth, expected)
}

fn matches_helper(auth: &dyn TableLike, expected: &Provider) -> bool {
    auth.get("command").and_then(Item::as_str) == Some(&expected.helper)
        && auth
            .get("args")
            .and_then(Item::as_array)
            .is_some_and(|args| {
                args.len() == HELPER_ARGS.len()
                    && args.iter().map(Value::as_str).eq(HELPER_ARGS.map(Some))
            })
}

fn matches_managed_auth(auth: &dyn TableLike, expected: &Provider) -> bool {
    if !matches_helper(auth, expected) {
        return false;
    }
    match auth.len() {
        2 => true,
        3 => auth
            .get("timeout_ms")
            .and_then(Item::as_integer)
            .is_some_and(|ms| ms == HELPER_TIMEOUT_MS),
        _ => false,
    }
}

fn binding_digest(doc: &DocumentMut) -> Result<[u8; 32], String> {
    let provider = configured_provider(doc)?;
    let auth = provider
        .and_then(|table| table.get("auth"))
        .and_then(Item::as_table_like);
    let fields = [
        doc.get("model"),
        doc.get("model_provider"),
        provider.and_then(|table| table.get("base_url")),
        provider.and_then(|table| table.get("wire_api")),
        auth.and_then(|table| table.get("command")),
        auth.and_then(|table| table.get("args")),
    ];
    let tracked = (
        provider.is_some(),
        auth.is_some(),
        fields.map(|item| item.map(ToString::to_string)),
    );
    let serialized = serde_json::to_vec(&tracked).map_err(|_| "无法记录 Codex 连接状态")?;
    Ok(Sha256::digest(serialized).into())
}

fn catalog_digest(doc: &DocumentMut) -> Result<[u8; 32], String> {
    let field = configured_provider(doc)?.and_then(|provider| provider.get(CATALOG_URL));
    let serialized = serde_json::to_vec(&field.map(ToString::to_string))
        .map_err(|_| "无法记录 Codex 模型目录状态")?;
    Ok(Sha256::digest(serialized).into())
}

fn catalog_json_digest(doc: &DocumentMut) -> Result<[u8; 32], String> {
    let serialized = serde_json::to_vec(&doc.get(CATALOG_JSON).map(ToString::to_string))
        .map_err(|_| "无法记录 Codex 本地模型目录状态")?;
    Ok(Sha256::digest(serialized).into())
}

fn require_strings(table: &dyn TableLike, fields: &[&str]) -> Result<(), String> {
    for name in fields {
        if table.get(name).is_some_and(|item| item.as_str().is_none()) {
            return Err(format!("Codex 配置项 {name} 必须是字符串"));
        }
    }
    Ok(())
}

fn table_entry<'a>(
    table: &'a mut dyn TableLike,
    name: &str,
) -> Result<&'a mut dyn TableLike, String> {
    if !table.contains_key(name) {
        table.insert(name, Item::Table(Table::new()));
    }
    table
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| format!("Codex 配置项 {name} 必须是 TOML 表"))
}

fn set_value(table: &mut dyn TableLike, name: &str, mut replacement: Value) {
    if let Some(item) = table.get_mut(name) {
        if let Some(old) = item.as_value() {
            *replacement.decor_mut() = old.decor().clone();
        }
        *item = Item::Value(replacement);
    } else {
        table.insert(name, Item::Value(replacement));
    }
}

fn restore_item(doc: &mut DocumentMut, name: &str, original: Option<&str>) -> Result<(), String> {
    match original {
        Some(raw) => {
            let original = captured_item(name, raw)?;
            let value = original.as_str().ok_or("配置记录格式无效")?;
            set_value(doc.as_table_mut(), name, Value::from(value));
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

fn read_journal(path: &Path) -> Result<Option<Journal>, String> {
    read(path)?
        .map(|text| serde_json::from_str(&text).map_err(|_| "配置记录无法解析".into()))
        .transpose()
}

fn write_journal(path: &Path, journal: &Journal) -> Result<(), String> {
    let data = serde_json::to_vec(journal).map_err(|_| "无法记录配置事务")?;
    atomic_write(path, &data)
}

fn write_codex_config(
    path: &Path,
    before: &Option<String>,
    next: Option<&str>,
) -> Result<(), String> {
    let parent = path.parent().ok_or("配置路径缺少目录")?;
    let check_current = || {
        checked_path(parent, CONFIG)?;
        if &read(path)? != before {
            return Err("配置在写入前发生变化，请重试".into());
        }
        Ok(())
    };
    if before.as_deref() != next {
        match next {
            Some(text) => atomic_write_when(path, text.as_bytes(), check_current)?,
            None => {
                check_current()?;
                durable_remove(path)?;
            }
        }
    }
    checked_path(parent, CONFIG)?;
    if read(path)?.as_deref() != next {
        return Err("Codex 配置写入后发生外部改动，请重试".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn catalogue_is_opted_into_after_legacy_setup_and_removed_on_restore() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CONFIG);
        let helper = dir.path().join("credential-helper");
        let original = "model = \"original\"\nmodel_catalog_json = \"user-models.json\"\n[model_providers.other]\nname = \"Other\"\n";
        fs::write(&file, original).unwrap();
        apply_codex(dir.path(), "https://example.com", AUTO_MODEL, &helper).unwrap();
        assert!(
            !fs::read_to_string(&file)
                .unwrap()
                .contains("model_catalog_url")
        );

        apply_codex_with_catalog(dir.path(), "https://example.com", AUTO_MODEL, &helper, true)
            .unwrap();
        let expected = "https://example.com/v1/codex-models";
        let configured = || {
            let doc = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
            assert_eq!(doc["model"].as_str(), Some(AUTO_MODEL));
            assert!(doc.get(CATALOG_JSON).is_none());
            assert_eq!(
                doc["model_providers"]["korvexor"]["model_catalog_url"].as_str(),
                Some(expected)
            );
            assert_eq!(
                doc["model_providers"]["other"]["name"].as_str(),
                Some("Other")
            );
        };
        configured();
        apply_codex_with_catalog(
            dir.path(),
            "https://example.com",
            AUTO_MODEL,
            &helper,
            false,
        )
        .unwrap();
        configured();
        restore_codex(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), original);
    }

    #[test]
    fn user_edited_catalogue_survives_reconfiguration_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CONFIG);
        let helper = dir.path().join("credential-helper");
        let ancestor = "https://example.com";
        apply_codex_with_catalog(dir.path(), ancestor, AUTO_MODEL, &helper, true).unwrap();
        let original = fs::read_to_string(&file).unwrap();
        let custom = "https://example.com/custom-catalogue";
        fs::write(
            &file,
            original.replace("https://example.com/v1/codex-models", custom),
        )
        .unwrap();
        apply_codex_with_catalog(dir.path(), ancestor, AUTO_MODEL, &helper, true).unwrap();
        restore_codex(dir.path()).unwrap();
        assert!(fs::read_to_string(file).unwrap().contains(custom));
    }

    #[test]
    fn interrupted_catalogue_change_recovers_only_if_the_binding_is_intact() {
        for write_state in ["pending", "committed", "external"] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(CONFIG);
            let journal_path = dir.path().join(JOURNAL);
            let helper = dir.path().join("credential-helper");
            let original = "model = \"original\"\n";
            fs::write(&file, original).unwrap();
            apply_codex(dir.path(), "https://example.com", AUTO_MODEL, &helper).unwrap();
            let mut config = parse(read(&file).unwrap().as_deref()).unwrap();
            let mut journal = read_journal(&journal_path).unwrap().unwrap();
            let requested = Provider {
                catalog_url: Some("https://example.com/v1/codex-models".into()),
                ..journal.applied.clone()
            };
            journal.pending = Some(PendingBinding {
                before: binding_digest(&config).unwrap(),
                before_catalog: Some(catalog_digest(&config).unwrap()),
                before_catalog_json: None,
                requested: requested.clone(),
            });
            write_journal(&journal_path, &journal).unwrap();
            match write_state {
                "committed" => merge_codex_configuration(&mut config, &requested).unwrap(),
                "external" => {
                    config["model_providers"][PROVIDER][CATALOG_URL] =
                        value("https://example.com/custom");
                }
                _ => {}
            }
            fs::write(&file, config.to_string()).unwrap();
            if write_state == "external" {
                assert!(restore_codex(dir.path()).is_err());
                assert_eq!(fs::read_to_string(file).unwrap(), config.to_string());
            } else {
                restore_codex(dir.path()).unwrap();
                assert_eq!(fs::read_to_string(file).unwrap(), original);
            }
        }
    }

    #[test]
    fn interrupted_rebind_keeps_the_original_restore_point_and_unrelated_edits() {
        for config_written in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(CONFIG);
            let journal_path = dir.path().join(JOURNAL);
            let old_helper = dir.path().join("old-helper");
            let original = "model = \"original\"\n[features]\nwork = false\n";
            fs::write(&file, original).unwrap();
            apply_codex(dir.path(), "https://example.com", "old-model", &old_helper).unwrap();

            let before = fs::read_to_string(&file)
                .unwrap()
                .replace("old-model", "user-model");
            let mut doc = parse(Some(&before)).unwrap();
            fs::write(&file, &before).unwrap();
            let mut journal = read_journal(&journal_path).unwrap().unwrap();
            let requested = Provider {
                helper: dir.path().join("new-helper").to_str().unwrap().to_owned(),
                base_url: journal.applied.base_url.clone(),
                model: AUTO_MODEL.to_owned(),
                catalog_url: None,
                clears_catalog_json: false,
            };
            journal.pending = Some(PendingBinding {
                before: binding_digest(&doc).unwrap(),
                before_catalog: None,
                before_catalog_json: None,
                requested: requested.clone(),
            });
            write_journal(&journal_path, &journal).unwrap();
            if config_written {
                merge_codex_configuration(&mut doc, &requested).unwrap();
            }
            doc["features"]["work"] = value(true);
            fs::write(&file, doc.to_string()).unwrap();

            restore_codex(dir.path()).unwrap();
            let restored = fs::read_to_string(&file).unwrap();
            let expected = original.replace("false", "true");
            assert_eq!(
                restored,
                if config_written {
                    expected
                } else {
                    expected.replace("original", "user-model")
                }
            );
            assert!(!journal_path.exists());
        }
    }

    #[test]
    fn interrupted_first_apply_does_not_claim_a_concurrently_created_provider() {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("helper");
        let journal_path = dir.path().join(JOURNAL);
        let requested = Provider {
            helper: helper.to_str().unwrap().to_owned(),
            base_url: "https://example.com/v1".into(),
            model: AUTO_MODEL.into(),
            catalog_url: None,
            clears_catalog_json: false,
        };
        let journal = Journal {
            original_model: None,
            original_provider: None,
            original_catalog_json: None,
            had_file: false,
            had_providers: false,
            applied: requested.clone(),
            pending: Some(PendingBinding {
                before: binding_digest(&DocumentMut::new()).unwrap(),
                before_catalog: None,
                before_catalog_json: None,
                requested,
            }),
            pending_model: None,
        };
        write_journal(&journal_path, &journal).unwrap();
        let file = dir.path().join(CONFIG);
        let foreign = "[model_providers.korvexor]\nname = \"user-owned\"\n";
        fs::write(&file, foreign).unwrap();
        assert!(apply_codex(dir.path(), "https://example.com", AUTO_MODEL, &helper).is_err());
        assert!(restore_codex(dir.path()).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), foreign);
    }

    #[test]
    fn clears_cc_switch_model_catalog_json_on_fresh_apply_and_migrates_v0_1_12_journal() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CONFIG);
        let journal_path = dir.path().join(JOURNAL);
        let helper = dir.path().join("korvexor-gateway.exe");
        let original = concat!(
            "model_provider = \"custom\"\n",
            "model = \"MiniMax-M3\"\n",
            "model_reasoning_effort = \"high\"\n",
            "model_catalog_json = \"cc-switch-model-catalog.json\"\n",
            "[model_providers.custom]\n",
            "name = \"minimax\"\n",
            "base_url = \"https://api.minimaxi.com/v1\"\n",
            "wire_api = \"responses\"\n",
        );
        fs::write(&file, original).unwrap();

        // Fresh apply removes conflicting model_catalog_json and restores it cleanly on restore.
        apply_codex_with_catalog(dir.path(), "https://api.korvexor.cn", AUTO_MODEL, &helper, true)
            .unwrap();
        let applied_doc = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(applied_doc["model"].as_str(), Some(AUTO_MODEL));
        assert_eq!(applied_doc["model_provider"].as_str(), Some(PROVIDER));
        assert!(applied_doc.get(CATALOG_JSON).is_none());
        assert_eq!(
            applied_doc["model_providers"]["korvexor"][CATALOG_URL].as_str(),
            Some("https://api.korvexor.cn/v1/codex-models")
        );
        assert_eq!(
            codex_configured_model(dir.path()).unwrap().as_deref(),
            Some(AUTO_MODEL)
        );
        restore_codex(dir.path()).unwrap();
        let restored = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(restored["model"].as_str(), Some("MiniMax-M3"));
        assert_eq!(restored["model_provider"].as_str(), Some("custom"));
        assert_eq!(
            restored[CATALOG_JSON].as_str(),
            Some("cc-switch-model-catalog.json")
        );

        // Simulate a v0.1.12 upgrade where model_catalog_url was written but model_catalog_json was left behind.
        let v0112_config = concat!(
            "model_provider = \"korvexor\"\n",
            "model = \"korvexor/auto\"\n",
            "model_catalog_json = \"cc-switch-model-catalog.json\"\n",
            "[model_providers.custom]\n",
            "name = \"minimax\"\n",
            "[model_providers.korvexor]\n",
            "name = \"Korvexor\"\n",
            "base_url = \"https://api.korvexor.cn/v1\"\n",
            "wire_api = \"responses\"\n",
            "model_catalog_url = \"https://api.korvexor.cn/v1/codex-models\"\n",
            "[model_providers.korvexor.auth]\n",
            "command = \"",
        )
        .to_owned()
            + &helper.to_str().unwrap().replace('\\', "\\\\")
            + "\"\nargs = [\"--credential\", \"codex\"]\n";
        fs::write(&file, &v0112_config).unwrap();
        let v0112_journal = serde_json::json!({
            "original_model": " \"MiniMax-M3\"",
            "original_provider": " \"custom\"",
            "had_file": true,
            "had_providers": true,
            "applied": {
                "base_url": "https://api.korvexor.cn/v1",
                "model": "korvexor/auto",
                "helper": helper.to_str().unwrap(),
                "catalog_url": "https://api.korvexor.cn/v1/codex-models"
            }
        });
        fs::write(&journal_path, v0112_journal.to_string()).unwrap();

        // Reading v0.1.12 status stays backwards-compatible (no spurious conflict error).
        assert_eq!(
            codex_configured_model(dir.path()).unwrap().as_deref(),
            Some(AUTO_MODEL)
        );
        // Re-applying migrates the config, stashes original_catalog_json, and clears model_catalog_json.
        apply_codex_with_catalog(dir.path(), "https://api.korvexor.cn", AUTO_MODEL, &helper, true)
            .unwrap();
        let migrated = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert!(migrated.get(CATALOG_JSON).is_none());
        assert_eq!(
            migrated["model_providers"]["korvexor"][CATALOG_URL].as_str(),
            Some("https://api.korvexor.cn/v1/codex-models")
        );
        // Restoring recovers cc-switch-model-catalog.json along with original provider/model.
        restore_codex(dir.path()).unwrap();
        let restored = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(restored["model"].as_str(), Some("MiniMax-M3"));
        assert_eq!(restored["model_provider"].as_str(), Some("custom"));
        assert_eq!(
            restored[CATALOG_JSON].as_str(),
            Some("cc-switch-model-catalog.json")
        );
    }

    #[test]
    fn restore_preserves_later_manual_model_catalog_json() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CONFIG);
        let helper = dir.path().join("credential-helper");
        fs::write(
            &file,
            "model = \"original\"\nmodel_catalog_json = \"old.json\"\n",
        )
        .unwrap();
        apply_codex_with_catalog(dir.path(), "https://example.com", AUTO_MODEL, &helper, true)
            .unwrap();
        let mut edited = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        edited[CATALOG_JSON] = value("manual-later.json");
        fs::write(&file, edited.to_string()).unwrap();

        restore_codex(dir.path()).unwrap();
        let restored = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(restored["model"].as_str(), Some("original"));
        assert_eq!(restored[CATALOG_JSON].as_str(), Some("manual-later.json"));
    }

    #[test]
    fn interrupted_catalog_json_clear_recovers_or_flags_external_edit() {
        for write_state in ["pending", "committed", "external"] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(CONFIG);
            let journal_path = dir.path().join(JOURNAL);
            let helper = dir.path().join("credential-helper");
            let original = "model = \"original\"\nmodel_catalog_json = \"cc-switch.json\"\n";
            fs::write(&file, original).unwrap();
            apply_codex(dir.path(), "https://example.com", AUTO_MODEL, &helper).unwrap();
            let mut config = parse(read(&file).unwrap().as_deref()).unwrap();
            let mut journal = read_journal(&journal_path).unwrap().unwrap();
            journal.original_catalog_json = capture(&config, CATALOG_JSON).unwrap();
            let requested = Provider {
                catalog_url: Some("https://example.com/v1/codex-models".into()),
                clears_catalog_json: true,
                ..journal.applied.clone()
            };
            journal.pending = Some(PendingBinding {
                before: binding_digest(&config).unwrap(),
                before_catalog: Some(catalog_digest(&config).unwrap()),
                before_catalog_json: Some(catalog_json_digest(&config).unwrap()),
                requested: requested.clone(),
            });
            write_journal(&journal_path, &journal).unwrap();
            match write_state {
                "committed" => merge_codex_configuration(&mut config, &requested).unwrap(),
                "external" => {
                    config[CATALOG_JSON] = value("externally-changed.json");
                }
                _ => {}
            }
            fs::write(&file, config.to_string()).unwrap();
            if write_state == "external" {
                assert!(restore_codex(dir.path()).is_err());
                assert_eq!(fs::read_to_string(file).unwrap(), config.to_string());
            } else {
                restore_codex(dir.path()).unwrap();
                let restored = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
                assert_eq!(restored["model"].as_str(), Some("original"));
                assert_eq!(restored[CATALOG_JSON].as_str(), Some("cc-switch.json"));
            }
        }
    }

    #[test]
    fn codex_sets_requires_openai_auth_false_and_restores_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CONFIG);
        let helper = dir.path().join("credential-helper");
        apply_codex(dir.path(), "https://api.korvexor.cn", AUTO_MODEL, &helper).unwrap();
        let doc = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(
            doc["model_providers"]["korvexor"]["requires_openai_auth"].as_bool(),
            Some(false)
        );
        assert_eq!(
            doc["model_providers"]["korvexor"]["auth"]["timeout_ms"].as_integer(),
            Some(HELPER_TIMEOUT_MS)
        );
        assert!(codex_is_configured(dir.path()).unwrap());

        restore_codex(dir.path()).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn apply_and_restore_clear_stale_models_cache_json() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join(MODELS_CACHE);
        let helper = dir.path().join("korvexor-gateway.exe");

        fs::write(&cache, r#"{"models":[{"slug":"gpt-6-luna"}]}"#).unwrap();
        apply_codex_with_catalog(
            dir.path(),
            "https://api.korvexor.cn",
            AUTO_MODEL,
            &helper,
            true,
        )
        .unwrap();
        assert!(
            !cache.exists(),
            "apply_codex_with_catalog must delete stale models_cache.json"
        );

        fs::write(&cache, r#"{"models":[{"slug":"korvexor/auto"}]}"#).unwrap();
        restore_codex(dir.path()).unwrap();
        assert!(
            !cache.exists(),
            "restore_codex must delete stale models_cache.json"
        );
    }

    #[test]
    fn reconcile_migrates_legacy_exe_adds_missing_fields_and_clears_models_cache() {
        let dir = tempfile::tempdir().unwrap();
        let install_dir = dir.path().join("install");
        fs::create_dir_all(&install_dir).unwrap();
        let old_helper = install_dir.join("korvexor-gateway-desktop.exe");
        let new_helper = install_dir.join("korvexor-gateway.exe");
        let file = dir.path().join(CONFIG);
        let journal_path = dir.path().join(JOURNAL);
        let cache = dir.path().join(MODELS_CACHE);

        // Simulate a v0.6.0-era config missing requires_openai_auth, model_catalog_url, and timeout_ms,
        // still pointing to korvexor-gateway-desktop.exe, with a stale models_cache.json.
        let legacy_config = format!(
            "model_provider = \"korvexor\"\nmodel = \"korvexor/auto\"\n\n[model_providers.korvexor]\nname = \"Korvexor\"\nbase_url = \"https://api.korvexor.cn/v1\"\nwire_api = \"responses\"\n\n[model_providers.korvexor.auth]\ncommand = \"{}\"\nargs = [\"--credential\", \"codex\"]\n",
            old_helper.to_str().unwrap().replace('\\', "\\\\")
        );
        fs::write(&file, &legacy_config).unwrap();
        let legacy_journal = serde_json::json!({
            "original_model": " \"gpt-5\"",
            "original_provider": null,
            "had_file": true,
            "had_providers": false,
            "applied": {
                "base_url": "https://api.korvexor.cn/v1",
                "model": "korvexor/auto",
                "helper": old_helper.to_str().unwrap()
            }
        });
        fs::write(&journal_path, legacy_journal.to_string()).unwrap();
        fs::write(&cache, r#"{"models":[{"slug":"gpt-5.6-luna"}]}"#).unwrap();

        assert!(codex_needs_catalog_reconcile(dir.path()).unwrap());
        assert!(
            reconcile_codex_managed_config(
                dir.path(),
                "https://api.korvexor.cn",
                &new_helper,
                true,
            )
            .unwrap()
        );
        assert!(!cache.exists());
        assert!(!codex_needs_catalog_reconcile(dir.path()).unwrap());

        let doc = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(
            doc["model_providers"]["korvexor"]["requires_openai_auth"].as_bool(),
            Some(false)
        );
        assert_eq!(
            doc["model_providers"]["korvexor"][CATALOG_URL].as_str(),
            Some("https://api.korvexor.cn/v1/codex-models")
        );
        assert_eq!(
            doc["model_providers"]["korvexor"]["auth"]["command"].as_str(),
            new_helper.to_str()
        );
        assert_eq!(
            doc["model_providers"]["korvexor"]["auth"]["timeout_ms"].as_integer(),
            Some(HELPER_TIMEOUT_MS)
        );

        // Second reconciliation is a no-op.
        assert!(
            !reconcile_codex_managed_config(
                dir.path(),
                "https://api.korvexor.cn",
                &new_helper,
                true,
            )
            .unwrap()
        );

        // Restoring recovers original model and removes managed provider cleanly.
        restore_codex(dir.path()).unwrap();
        let restored = parse(Some(&fs::read_to_string(&file).unwrap())).unwrap();
        assert_eq!(restored["model"].as_str(), Some("gpt-5"));
        assert!(restored.get("model_provider").is_none());
        assert!(restored.get("model_providers").is_none());
    }

    #[test]
    fn same_dir_legacy_helper_rename_rejects_different_directory_and_other_names() {
        #[cfg(windows)]
        {
            assert!(is_same_dir_legacy_helper_rename(
                r"D:\Program Files\Korvexor Gateway\korvexor-gateway-desktop.exe",
                Path::new(r"D:\Program Files\Korvexor Gateway\korvexor-gateway.exe")
            ));
            assert!(!is_same_dir_legacy_helper_rename(
                r"D:\Program Files\Korvexor Gateway\korvexor-gateway-desktop.exe",
                Path::new(r"C:\Other\korvexor-gateway.exe")
            ));
            assert!(!is_same_dir_legacy_helper_rename(
                r"D:\Program Files\Korvexor Gateway\custom.exe",
                Path::new(r"D:\Program Files\Korvexor Gateway\korvexor-gateway.exe")
            ));
        }
        assert!(is_same_dir_legacy_helper_rename(
            "/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway-desktop",
            Path::new("/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway")
        ));
        assert!(!is_same_dir_legacy_helper_rename(
            "/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway-desktop",
            Path::new("/Other/korvexor-gateway")
        ));
        assert!(!is_same_dir_legacy_helper_rename(
            "/Applications/Korvexor Gateway.app/Contents/MacOS/custom",
            Path::new("/Applications/Korvexor Gateway.app/Contents/MacOS/korvexor-gateway")
        ));
    }
}
