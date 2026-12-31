use crate::configuration::{
    apply_claude_code, apply_codex_with_catalog, apply_opencode, atomic_write, checked_path,
    claude_code_configured, claude_code_credential_referenced, claude_code_record_exists,
    claude_profile, claude_profile_settings, codex_configured_model, codex_credential_referenced,
    codex_needs_catalog_reconcile, cursor, durable_remove, is_same_dir_legacy_helper_rename,
    opencode_configured, opencode_credential_referenced, opencode_record_exists, operation_lock,
    read, reconcile_codex_managed_config, restore_claude_code, restore_codex, restore_opencode,
};
use crate::gateway::{
    AUTO_MODEL, CLAUDE_AUTO_MODEL, GATEWAY_ROOT, KeyCheck, Protocol, evaluate_model_catalog,
    validate_key,
};
#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
use crate::storage::NewDiagnosticEvent;
use crate::storage::StateStore;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub mod account_service;
pub mod autostart;
#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
mod credentials;
pub mod installer_jobs;
pub mod paths;
#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
#[path = "desktop/macos.rs"]
mod platform;
#[cfg(all(feature = "live", windows, not(debug_assertions)))]
#[path = "desktop/windows.rs"]
mod platform;
pub mod settings;
#[cfg(feature = "desktop")]
pub mod single_instance;
#[cfg(feature = "desktop")]
pub mod tray;
#[cfg(all(feature = "live", windows, not(debug_assertions)))]
mod windows_policy;
pub mod update_policy;
pub mod updater;
#[cfg(feature = "desktop")]
pub mod worker;

const CLAUDE_PROFILE: &str = "Korvexor-Claude-3P.json";
const TRANSACTION_LOCK: &str = "desktop-operation.lock";
const SANDBOX_CATALOG: &[u8] =
    br#"{"data":[{"id":"korvexor/auto"},{"id":"gpt-5.4"},{"id":"claude-sonnet-4-6"}]}"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Codex,
    Claude,
    #[serde(rename = "claude-code")]
    ClaudeCode,
    Cursor,
    OpenCode,
}

impl Client {
    pub const COUNT: usize = 5;
    pub const ALL: [Client; Self::COUNT] = [
        Self::Codex,
        Self::Claude,
        Self::ClaudeCode,
        Self::Cursor,
        Self::OpenCode,
    ];
    /// Primary 4 developer coding clients featured in the vNext 2×2 Client Hub.
    pub const PRIMARY_CODING: [Client; 4] = [
        Self::Codex,
        Self::ClaudeCode,
        Self::Cursor,
        Self::OpenCode,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::ClaudeCode => "claude-code",
            Self::Cursor => "cursor",
            Self::OpenCode => "opencode",
        }
    }

    pub fn download(self) -> &'static str {
        match self {
            Self::Codex if cfg!(windows) => "https://apps.microsoft.com/detail/9plm9xgg6vks",
            Self::Codex => "https://chatgpt.com/download/",
            Self::Claude => "https://claude.com/download",
            Self::ClaudeCode => "https://claude.ai/code",
            Self::Cursor => "https://cursor.com/downloads",
            Self::OpenCode => "https://opencode.ai/download",
        }
    }

    pub fn install_hint(self) -> Option<&'static str> {
        match self {
            Self::Codex => Some("npm i -g @openai/codex"),
            Self::Claude => None,
            Self::ClaudeCode => Some("npm i -g @anthropic-ai/claude-code"),
            Self::Cursor => None,
            Self::OpenCode => Some("npm i -g opencode-ai"),
        }
    }

    pub fn protocol(self) -> Protocol {
        match self {
            Self::Codex => Protocol::Responses,
            Self::Claude | Self::ClaudeCode => Protocol::Messages,
            Self::Cursor | Self::OpenCode => Protocol::ChatCompletions,
        }
    }

    pub fn supports_restart(self) -> bool {
        matches!(self, Self::Codex | Self::Claude)
    }

    pub fn supports_relay_installer(self) -> bool {
        matches!(self, Self::Codex | Self::Claude)
    }

    pub fn is_guided_setup(self) -> bool {
        matches!(self, Self::Cursor)
    }

    pub fn index(self) -> usize {
        match self {
            Self::Codex => 0,
            Self::Claude => 1,
            Self::ClaudeCode => 2,
            Self::Cursor => 3,
            Self::OpenCode => 4,
        }
    }
}

#[derive(Serialize)]
pub struct Action {
    pub state: &'static str,
    pub message: String,
    pub profile_path: Option<String>,
    pub latency_ms: Option<u64>,
    pub model: Option<String>,
}

impl Action {
    fn new(state: &'static str, message: impl Into<String>) -> Self {
        Self {
            state,
            message: message.into(),
            profile_path: None,
            latency_ms: None,
            model: None,
        }
    }
}

#[derive(Serialize)]
pub struct ClientState {
    pub client: Client,
    pub installed: bool,
    pub desktop_app_installed: bool,
    pub configured: bool,
    pub automatic: bool,
    pub guided_setup: bool,
    pub supports_restart: bool,
    pub supports_relay_installer: bool,
    pub profile_path: Option<String>,
    pub config_path: Option<String>,
    pub install_hint: Option<&'static str>,
    pub error: Option<String>,
    pub version: Option<String>,
    pub configuration_state: &'static str,
    pub restart_state: &'static str,
    pub key_mask: Option<String>,
    pub key_validation: String,
    pub key_verified_at: Option<u64>,
    pub last_latency_ms: Option<u64>,
    pub model: Option<String>,
    pub authentication: String,
    pub validation_message: Option<String>,
}

#[derive(Serialize)]
pub struct Status {
    pub sandbox: bool,
    pub clients: Vec<ClientState>,
}

#[derive(Clone, Copy)]
enum KeySlot {
    Active,
    Backup,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    #[default]
    Idle,
    SavingBackup,
    Applying {
        revert_configuration: bool,
    },
    Publishing {
        revert_configuration: bool,
        had_key: bool,
    },
    CleaningBackup,
    RestoreConfiguration,
    RestoreRestart,
    RestoreCredential,
    ManualRestore,
    ManualRestoreConfirmed,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Restart {
    #[default]
    NotRequired,
    Pending,
    Completed,
}

impl Restart {
    fn label(self) -> &'static str {
        match self {
            Self::NotRequired => "not_required",
            Self::Pending => "pending",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Deserialize, PartialEq, Eq, Serialize)]
struct Verification {
    at: u64,
    result: KeyCheck,
}

#[derive(Clone, Default, Deserialize, PartialEq, Eq, Serialize)]
struct Record {
    phase: Phase,
    restart: Restart,
    manual_import_confirmed: bool,
    verification: Option<Verification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_latency_ms: Option<u64>,
}

#[derive(Default)]
struct SandboxVault {
    active: [Option<String>; Client::COUNT],
    backup: [Option<String>; Client::COUNT],
}

impl SandboxVault {
    fn keys(&mut self, slot: KeySlot) -> &mut [Option<String>; Client::COUNT] {
        match slot {
            KeySlot::Active => &mut self.active,
            KeySlot::Backup => &mut self.backup,
        }
    }
}

#[allow(clippy::large_enum_variant)]
enum Location {
    Sandbox {
        directory: tempfile::TempDir,
        vault: RefCell<SandboxVault>,
    },
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    Live { home: PathBuf, data: PathBuf },
}

pub struct Desktop {
    location: Location,
    helper: PathBuf,
    state: Arc<StateStore>,
    codex_catalog_reconcile_probed: Cell<bool>,
    #[cfg(test)]
    faults: RefCell<TestFaults>,
}

impl Desktop {
    pub fn sandbox() -> Result<Self, String> {
        let directory = tempfile::Builder::new()
            .prefix("korvexor-desktop-test-")
            .tempdir()
            .map_err(|_| "无法创建隔离开发目录")?;
        let helper = directory.path().join("credential-helper");
        let state = Arc::new(StateStore::open_in_memory()?);
        Ok(Self {
            location: Location::Sandbox {
                directory,
                vault: RefCell::default(),
            },
            helper,
            state,
            codex_catalog_reconcile_probed: Cell::new(false),
            #[cfg(test)]
            faults: RefCell::default(),
        })
    }

    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    pub fn installed(home: PathBuf, data: PathBuf, helper: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&data).map_err(|_| "无法创建应用数据目录")?;
        let state = Arc::new(StateStore::open(&data.join(crate::storage::STATE_DB_FILENAME))?);
        let desktop = Self {
            location: Location::Live { home, data },
            helper,
            state,
            codex_catalog_reconcile_probed: Cell::new(false),
            #[cfg(test)]
            faults: RefCell::default(),
        };
        desktop.reconcile_startup_local();
        Ok(desktop)
    }

    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    fn reconcile_startup_local(&self) {
        let Ok(_lock) = operation_lock(self.data(), TRANSACTION_LOCK) else {
            return;
        };
        self.reconcile_codex_locked(false);
        #[cfg(windows)]
        if self.read_record(Client::Claude).is_ok_and(|r| r.phase == Phase::Idle) {
            let _ = windows_policy::reconcile_helper_rename(self.data(), &self.helper);
        }
    }

    fn reconcile_codex_locked(&self, allow_network_catalog: bool) {
        if !self
            .read_record(Client::Codex)
            .is_ok_and(|record| record.phase == Phase::Idle)
        {
            return;
        }
        let Ok(dir) = self.codex_directory(false) else {
            return;
        };
        let catalog_available = if allow_network_catalog
            && !self.codex_catalog_reconcile_probed.get()
            && codex_needs_catalog_reconcile(&dir).unwrap_or(false)
        {
            match self.read_key(Client::Codex, KeySlot::Active) {
                Ok(Some(key)) => {
                    self.codex_catalog_reconcile_probed.set(true);
                    self.supports_codex_catalog(&key)
                }
                _ => false,
            }
        } else {
            false
        };
        let _ = reconcile_codex_managed_config(&dir, GATEWAY_ROOT, &self.helper, catalog_available);
    }

    pub fn state_store(&self) -> Arc<StateStore> {
        Arc::clone(&self.state)
    }

    pub fn any_saved_api_key(&self) -> Option<String> {
        for client in Client::ALL {
            if let Ok(Some(key)) = self.read_key(client, KeySlot::Active)
                && !key.trim().is_empty()
            {
                return Some(key);
            }
        }
        None
    }

    pub fn is_sandbox(&self) -> bool {
        matches!(self.location, Location::Sandbox { .. })
    }

    pub fn data_dir(&self) -> &Path {
        self.data()
    }

    /// Fast, subprocess-free read of the cached `AccountSummary` from local SQLite3 so Frame 1
    /// immediately shows the signed-in user's tier/plan even when offline.
    pub fn cached_account_summary(&self) -> Option<crate::account::AccountSummary> {
        if self.is_sandbox() {
            return None;
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            read_account_session().ok().flatten()?;
            if let Ok(Some(summary)) = self.state.read_account_summary()
                && summary.signed_in
            {
                return Some(summary);
            }
            if let Ok(store) = crate::storage::live_state_store()
                && let Ok(Some(summary)) = store.read_account_summary()
                && summary.signed_in
            {
                return Some(summary);
            }
        }
        None
    }

    /// Fast, subprocess-free read of the cached signed-in account email (if any) from local OS
    /// credential storage so Frame 1 can hydrate account state with zero layout flash.
    pub fn cached_account_email(&self) -> Option<String> {
        if let Some(email) = self
            .cached_account_summary()
            .and_then(|summary| summary.email)
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
        {
            return Some(email);
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        if !self.is_sandbox() {
            return read_account_session()
                .ok()
                .flatten()
                .map(|s| s.email.trim().to_owned())
                .filter(|email| !email.is_empty());
        }
        None
    }

    /// Fast, subprocess-free check used during startup to detect whether the user already has
    /// persisted local client lifecycle state or an active saved account session.
    pub fn has_local_workspace_hint(&self) -> bool {
        let has_lifecycle = Client::ALL.into_iter().any(|client| {
            self.data()
                .join(format!("{}-lifecycle.json", client.id()))
                .is_file()
        });
        if has_lifecycle {
            return true;
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        if !self.is_sandbox() && read_account_session().ok().flatten().is_some() {
            return true;
        }
        false
    }

    pub fn ensure_update_safe(&self) -> Result<(), String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        for client in Client::ALL {
            let record = self.read_record(client)?;
            if record.phase != Phase::Idle {
                return Err("有尚未完成的客户端配置或恢复事务，请先处理后再升级桌面工具".into());
            }
        }
        Ok(())
    }

    pub fn installed_version(&self, client: Client) -> Result<String, String> {
        self.detect_client(client).map(|(version, _)| version)
    }

    fn detect_client(&self, _client: Client) -> Result<(String, bool), String> {
        match &self.location {
            Location::Sandbox { .. } => Err("隔离环境不读取已安装版本".into()),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => {
                let detected = platform::detect(home, _client)?;
                Ok((detected.version, detected.desktop_app_installed))
            }
        }
    }

    pub fn active_key_for_guided_setup(&self, client: Client) -> Result<Option<String>, String> {
        if !client.is_guided_setup() {
            return Err("仅引导配置客户端允许读取复制用 Key".into());
        }
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        self.recover(client)?;
        self.read_key(client, KeySlot::Active)
    }

    pub fn config_dir_for_client(&self, client: Client) -> Result<PathBuf, String> {
        match client {
            Client::Codex => self.codex_directory(false),
            Client::Claude => Ok(self.data().to_path_buf()),
            Client::ClaudeCode => self.claude_code_directory(false),
            Client::Cursor => self.cursor_user_directory(),
            Client::OpenCode => self.opencode_config_directory(false),
        }
    }

    pub fn launch_client(&self, _client: Client) -> Result<(), String> {
        if self.is_sandbox() {
            return Ok(());
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        if let Location::Live { home, .. } = &self.location {
            return platform::launch_client(home, _client);
        }
        Err("仅安装版支持启动外部客户端".into())
    }

    pub fn status(&self) -> Status {
        let lock = operation_lock(self.data(), TRANSACTION_LOCK);
        let clients = Client::ALL
            .into_iter()
            .map(|client| {
                let detected = self.detect_client(client).ok();
                let version = detected.as_ref().map(|(v, _)| v.clone());
                let desktop_app_installed = if self.is_sandbox() {
                    matches!(client, Client::Codex | Client::Claude | Client::Cursor)
                } else {
                    detected.as_ref().is_some_and(|(_, desktop)| *desktop)
                };
                let supports_restart = client.supports_restart() && desktop_app_installed;
                let config_path = self
                    .display_config_path(client)
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned());
                let mut state = ClientState {
                    client,
                    installed: self.is_sandbox() || version.is_some(),
                    desktop_app_installed,
                    configured: false,
                    automatic: self.automatic(client),
                    guided_setup: !self.automatic(client),
                    supports_restart,
                    supports_relay_installer: client.supports_relay_installer(),
                    profile_path: None,
                    config_path,
                    install_hint: client.install_hint(),
                    error: None,
                    version,
                    configuration_state: "unconfigured",
                    restart_state: "not_required",
                    key_mask: None,
                    key_validation: "unchecked".into(),
                    key_verified_at: None,
                    last_latency_ms: None,
                    model: None,
                    authentication: "unchecked".into(),
                    validation_message: None,
                };
                if let Err(error) = &lock {
                    state.configuration_state = "configuration_pending";
                    state.error = Some(error.clone());
                } else {
                    if matches!(client, Client::Codex) {
                        self.reconcile_codex_locked(true);
                    }
                    if let Err(error) = self.read_status(client, &mut state) {
                        state.error = Some(error);
                    }
                }
                state
            })
            .collect();
        Status {
            sandbox: self.is_sandbox(),
            clients,
        }
    }

    pub fn apply(&mut self, client: Client, key: &str) -> Result<Action, String> {
        let key = key.trim();
        validate_key(key)?;
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let record = self.idle_record(client)?;
        self.apply_locked(client, key, record)
    }

    pub fn apply_using_saved_key(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let record = self.idle_record(client)?;
        let key = self
            .read_key(client, KeySlot::Active)?
            .ok_or("请输入 Gateway API Key")?;
        validate_key(&key)?;
        self.apply_locked(client, &key, record)
    }

    fn apply_locked(
        &self,
        client: Client,
        key: &str,
        mut record: Record,
    ) -> Result<Action, String> {
        self.require_installed(client)?;
        let tracked = self.configuration_record_exists(client)?;
        let (existing, configured) = match client {
            // For explicit file-based merges, the configuration merge validates the current file.
            Client::Codex | Client::ClaudeCode | Client::OpenCode => {
                (self.configured_model(client).unwrap_or(None), tracked)
            }
            Client::Claude => (
                self.configured_model(client)?,
                self.configuration_written(client)?,
            ),
            Client::Cursor => (
                self.configured_model(client)?,
                record.manual_import_confirmed && self.read_key(client, KeySlot::Active)?.is_some(),
            ),
        };
        let check = self.probe(client, key, Some(AUTO_MODEL));
        if check.model.is_none() {
            return Err(check.message);
        }
        let codex_catalog = matches!(client, Client::Codex) && self.supports_codex_catalog(key);
        let requested_model = check.model.clone().ok_or("Gateway 未提供自动选型")?;

        let needs_gui_restart = self.needs_gui_restart(client);
        if configured && existing.as_deref() != Some(requested_model.as_str()) {
            // If the key transaction is interrupted, the client may still need to reload the new model.
            if needs_gui_restart {
                record.restart = Restart::Pending;
            }
            if !self.automatic(client) {
                record.manual_import_confirmed = false;
            }
        }
        let mut committed = record.clone();
        committed.verification = Some(verification(check));
        if self.automatic(client) {
            committed.restart = if needs_gui_restart {
                Restart::Pending
            } else {
                Restart::NotRequired
            };
        } else if record.manual_import_confirmed {
            committed.restart = if matches!(client, Client::Claude) {
                Restart::Pending
            } else {
                Restart::NotRequired
            };
        } else {
            committed.manual_import_confirmed = false;
            committed.restart = Restart::NotRequired;
        }
        let already_imported = committed.manual_import_confirmed;
        let revert_configuration = !configured && !tracked;
        self.change_key(client, record, committed, key, revert_configuration, || {
            self.apply_configuration(client, key, &requested_model, codex_catalog)
        })?;
        if self.automatic(client) {
            if needs_gui_restart {
                self.restart_locked(client, "客户端配置已应用")
            } else {
                let hint = match client {
                    Client::ClaudeCode => "Claude Code 配置已写入 ~/.claude/settings.json，新开终端运行 claude 即可使用。",
                    Client::OpenCode => "OpenCode 配置已写入 opencode.json 与 auth.json，新开 opencode 会话即可使用。",
                    Client::Codex => "Codex CLI 配置已写入 ~/.codex/config.toml，新开终端运行 codex 即可使用。",
                    _ => "客户端配置已应用。",
                };
                Ok(Action::new("configured", hint))
            }
        } else if matches!(client, Client::Cursor) {
            if already_imported {
                Ok(Action::new(
                    "cursor_setup",
                    "Cursor API Key 已更新，请在 Cursor Settings → Models 中同步粘贴新 Key。",
                ))
            } else {
                Ok(Action::new(
                    "cursor_setup",
                    "请按引导在 Cursor Settings → Models 添加 korvexor/auto 并填入 Base URL 与 API Key。",
                ))
            }
        } else if already_imported {
            Ok(Action::new(
                "key_updated",
                "配置已保存，请重启 Claude Desktop。",
            ))
        } else {
            let mut action = Action::new(
                "import",
                "在 Claude Desktop 启用开发者模式，打开「配置第三方推理」，从右上角导入 JSON，然后应用更改并重新启动。",
            );
            action.profile_path = Some(self.profile_path()?.to_string_lossy().into_owned());
            Ok(action)
        }
    }

    pub fn test_key(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let mut record = self.idle_record(client)?;
        let key = self
            .read_key(client, KeySlot::Active)?
            .ok_or("未保存 Gateway API Key")?;
        let model = self.configured_model(client).unwrap_or(None);
        let check = self.probe(client, &key, model.as_deref());
        let message = check.message.clone();
        let state = match check.state.as_str() {
            "verified" => "verified",
            "model_unavailable" => "model_unavailable",
            "rejected" => "rejected",
            _ => "error",
        };
        record.verification = Some(verification(check));
        self.write_record(client, &record)?;
        Ok(Action::new(state, message))
    }

    pub fn test_inference(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let mut record = self.idle_record(client)?;
        let key = self
            .read_key(client, KeySlot::Active)?
            .ok_or("未保存 Gateway API Key")?;
        let required = self.configured_model(client)?;
        let mut check = self.probe(client, &key, required.as_deref());
        let result = match check.model.as_deref() {
            Some(model) => self.test_connection(client, &key, model),
            None => Err(check.message.clone()),
        };
        if let Ok(action) = &result {
            record.last_latency_ms = action.latency_ms;
        }
        if let Err(message) = &result
            && check.state == "verified"
        {
            check.state = "error".into();
            check.message = message.clone();
        }
        record.verification = Some(verification(check));
        self.write_record(client, &record)?;
        result
    }

    fn test_connection(&self, _client: Client, _key: &str, model: &str) -> Result<Action, String> {
        if self.is_sandbox() {
            let mut action = Action::new("simulated", "测试连接正常。");
            action.latency_ms = Some(42);
            action.model = Some(model.to_owned());
            return Ok(action);
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            let report = crate::gateway::test_inference(_client.protocol(), _key, model)?;
            let mut action = Action::new(
                "inference_verified",
                format!("连接正常（{} · {}ms）。", report.model, report.latency_ms),
            );
            action.latency_ms = Some(report.latency_ms);
            action.model = Some(report.model);
            Ok(action)
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        Err("实际推理验证仅在安装版可用".into())
    }

    pub fn update_key(&mut self, client: Client, key: &str) -> Result<Action, String> {
        let key = key.trim();
        validate_key(key)?;
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let record = self.idle_record(client)?;
        if self.read_key(client, KeySlot::Active)?.is_none() {
            return Err("请先为客户端应用配置并保存 Gateway Key".into());
        }
        let existing = self.configured_model(client)?;
        let check = self.probe(client, key, existing.as_deref());
        if check.model.is_none() {
            return Err(check.message);
        }
        let mut committed = record.clone();
        committed.verification = Some(verification(check));
        let restart_needed = (matches!(client, Client::Claude) && record.manual_import_confirmed)
            || (self.needs_gui_restart(client) && self.configuration_written(client)?);
        if restart_needed {
            committed.restart = Restart::Pending;
        }
        self.change_key(client, record, committed, key, false, || {
            match client {
                Client::ClaudeCode | Client::OpenCode => {
                    let target_model = existing.as_deref().unwrap_or(AUTO_MODEL);
                    self.apply_configuration(client, key, target_model, false)
                }
                _ => Ok(()),
            }
        })?;
        Ok(Action::new(
            "key_updated",
            if restart_needed {
                "Gateway Key 已验证并更新。请重启客户端以重新读取凭据。"
            } else {
                "Gateway Key 已验证并更新。"
            },
        ))
    }

    pub fn saved_download_key(
        &self,
        client: Client,
        supplied: Option<&str>,
    ) -> Result<Option<String>, String> {
        if let Some(key) = supplied.map(str::trim).filter(|key| !key.is_empty()) {
            validate_key(key)?;
            return Ok(Some(key.to_owned()));
        }
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        self.recover(client)?;
        let Some(key) = self.read_key(client, KeySlot::Active)? else {
            return Ok(None);
        };
        validate_key(&key)?;
        Ok(Some(key))
    }

    pub fn download_key(&self, client: Client, supplied: Option<&str>) -> Result<String, String> {
        self.saved_download_key(client, supplied)?
            .ok_or_else(|| "请输入 Gateway API Key".into())
    }

    pub fn cache_key_if_absent(&self, client: Client, key: &str) -> Result<(), String> {
        let key = key.trim();
        validate_key(key)?;
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let _record = self.idle_record(client)?;
        if self.read_key(client, KeySlot::Active)?.is_none() {
            self.write_key(client, KeySlot::Active, Some(key))?;
        }
        Ok(())
    }

    pub fn restart(&mut self, client: Client) -> Action {
        let result = operation_lock(self.data(), TRANSACTION_LOCK)
            .and_then(|_lock| self.restart_locked(client, "客户端"));
        result.unwrap_or_else(|error| Action::new("restart_pending", error))
    }

    pub fn restore(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let mut record = self.recover(client)?;
        if !self.automatic(client) {
            let has_state = record.phase == Phase::ManualRestore
                || self.read_key(client, KeySlot::Active)?.is_some()
                || (matches!(client, Client::Claude) && self.profile_source()?.is_some());
            if has_state {
                record.phase = Phase::ManualRestore;
                self.write_record(client, &record)?;
                let prompt = if matches!(client, Client::Cursor) {
                    "请在 Cursor Settings → Models 中关闭 Override OpenAI Base URL 与 OpenAI API Key。确认后会清理保存在系统中的 Cursor Gateway Key。"
                } else {
                    "请在 Claude Desktop 的第三方推理配置中切回此前使用的配置或 Claude 登录，应用更改并重启。确认后会清理本工具生成的文件及保存在系统中的 Gateway Key。"
                };
                return Ok(Action::new("restore_confirmation", prompt));
            }
            let done_msg = if matches!(client, Client::Cursor) {
                "Cursor 恢复已完成。"
            } else {
                "Claude Desktop 恢复已完成。"
            };
            return Ok(Action::new("restored", done_msg));
        }
        if record.phase != Phase::RestoreRestart {
            let has_work = record.restart == Restart::Pending
                || self.configuration_written(client).unwrap_or(true)
                || self.read_key(client, KeySlot::Active)?.is_some();
            if !has_work && !self.configuration_record_exists(client)? {
                return Ok(Action::new("restored", "客户端原配置已恢复。"));
            }
            let needs_restart = has_work && self.needs_gui_restart(client);
            record.phase = Phase::RestoreConfiguration;
            record.restart = if needs_restart {
                Restart::Pending
            } else {
                Restart::NotRequired
            };
            self.write_record(client, &record)?;
            record = self.recover(client)?;
        }
        if record.phase == Phase::RestoreRestart {
            return self.restart_locked(client, "客户端原配置已恢复");
        }
        Ok(Action::new("restored", "客户端原配置已恢复。"))
    }

    pub fn confirm_manual_import(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let mut record = self.idle_record(client)?;
        if self.automatic(client) {
            return Err("该客户端使用自动配置，无需手动确认".into());
        }
        if matches!(client, Client::Claude) && !self.configuration_written(client)? {
            return Err("没有可确认的 Claude 手动导入".into());
        }
        if self.read_key(client, KeySlot::Active)?.is_none() {
            return Err("未保存 Gateway API Key，请先重新应用配置".into());
        }
        record.manual_import_confirmed = true;
        record.restart = Restart::Completed;
        self.write_record(client, &record)?;
        let msg = if matches!(client, Client::Cursor) {
            "已记录 Cursor 配置完成，可随时点击「连接测试」验证。"
        } else {
            "已记录 Claude 导入和重启确认。"
        };
        Ok(Action::new("configured", msg))
    }

    pub fn confirm_manual_restore(&mut self, client: Client) -> Result<Action, String> {
        let _lock = operation_lock(self.data(), TRANSACTION_LOCK)?;
        let mut record = self.read_record(client)?;
        if self.automatic(client)
            || !matches!(
                record.phase,
                Phase::ManualRestore | Phase::ManualRestoreConfirmed
            )
        {
            return Err("没有等待确认的手动恢复".into());
        }
        if record.phase == Phase::ManualRestore {
            record.phase = Phase::ManualRestoreConfirmed;
            self.write_record(client, &record)?;
        }
        self.recover(client)?;
        let msg = if matches!(client, Client::Cursor) {
            "已清理保存在系统中的 Cursor Gateway Key。"
        } else {
            "已清理 Claude 导入文件和对应的 Gateway Key。"
        };
        Ok(Action::new("restored", msg))
    }

    fn idle_record(&self, client: Client) -> Result<Record, String> {
        let record = self.recover(client)?;
        if record.phase != Phase::Idle {
            return Err("客户端配置恢复仍在进行，请先完成恢复".into());
        }
        Ok(record)
    }

    fn change_key(
        &self,
        client: Client,
        mut prior: Record,
        mut committed: Record,
        candidate: &str,
        revert_configuration: bool,
        configure: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let original = self.read_key(client, KeySlot::Active)?;
        let result = (|| {
            prior.phase = Phase::SavingBackup;
            self.write_record(client, &prior)?;
            self.write_key(client, KeySlot::Backup, original.as_deref())?;
            prior.phase = Phase::Applying {
                revert_configuration,
            };
            self.write_record(client, &prior)?;
            configure()?;
            prior.phase = Phase::Publishing {
                revert_configuration,
                had_key: original.is_some(),
            };
            self.write_record(client, &prior)?;
            self.write_key(client, KeySlot::Active, Some(candidate))?;
            committed.phase = Phase::CleaningBackup;
            self.write_record(client, &committed)
        })();
        if let Err(error) = result {
            return match self.recover(client) {
                Ok(_) => Err(error),
                Err(recovery) => Err(format!("{error}。待恢复事务已保留。{recovery}")),
            };
        }
        // The active key and committed record are verified. Backup cleanup is retryable.
        let _ = self.recover(client);
        Ok(())
    }

    fn recover(&self, client: Client) -> Result<Record, String> {
        let mut record = self.read_record(client)?;
        match record.phase {
            Phase::Publishing {
                revert_configuration,
                had_key,
            } => {
                let backup = self.read_key(client, KeySlot::Backup)?;
                if backup.is_some() != had_key {
                    return Err("系统凭据库中的事务备份无法核对".into());
                }
                if !had_key
                    && revert_configuration
                    && self.read_key(client, KeySlot::Active)?.is_some()
                {
                    if self.automatic(client) {
                        self.restore_configuration(client)?;
                        record.phase = Phase::RestoreRestart;
                        record.restart = Restart::Pending;
                    } else {
                        record.phase = Phase::ManualRestore;
                    }
                    self.write_record(client, &record)?;
                    return Ok(record);
                }
                self.write_key(client, KeySlot::Active, backup.as_deref())?;
                if revert_configuration {
                    self.restore_configuration(client)?;
                }
                record.phase = Phase::CleaningBackup;
                self.write_record(client, &record)?;
            }
            Phase::Applying {
                revert_configuration,
            } => {
                if revert_configuration {
                    self.restore_configuration(client)?;
                }
                record.phase = Phase::CleaningBackup;
                self.write_record(client, &record)?;
            }
            Phase::SavingBackup => {
                record.phase = Phase::CleaningBackup;
                self.write_record(client, &record)?;
            }
            Phase::RestoreConfiguration => {
                self.restore_configuration(client)?;
                record.phase = if record.restart == Restart::Pending {
                    Phase::RestoreRestart
                } else {
                    Phase::RestoreCredential
                };
                self.write_record(client, &record)?;
            }
            _ => {}
        }

        match record.phase {
            Phase::CleaningBackup => {
                self.write_key(client, KeySlot::Backup, None)?;
                record.phase = Phase::Idle;
                self.write_record(client, &record)?;
            }
            Phase::RestoreCredential | Phase::ManualRestoreConfirmed => {
                if record.phase == Phase::ManualRestoreConfirmed {
                    if matches!(client, Client::Claude) {
                        self.remove_profile()?;
                    }
                } else if self.credential_referenced(client)? {
                    return Err("客户端配置仍引用 Gateway 凭据，暂时保留已保存的 Key".into());
                }
                self.write_key(client, KeySlot::Active, None)?;
                self.write_key(client, KeySlot::Backup, None)?;
                record.phase = Phase::Idle;
                record.manual_import_confirmed = false;
                record.verification = None;
                record.last_latency_ms = None;
                self.write_record(client, &record)?;
            }
            _ => {}
        }
        Ok(record)
    }

    fn read_status(&self, client: Client, state: &mut ClientState) -> Result<(), String> {
        let recovery = self.recover(client);
        let current;
        let record = match &recovery {
            Ok(record) => record,
            Err(_) => {
                state.configuration_state = "configuration_pending";
                current = self.read_record(client)?;
                &current
            }
        };
        state.restart_state = record.restart.label();
        state.configuration_state = match record.phase {
            Phase::ManualRestore | Phase::ManualRestoreConfirmed => "restore_confirmation",
            Phase::RestoreConfiguration | Phase::RestoreRestart | Phase::RestoreCredential => {
                "restore_pending"
            }
            Phase::Idle | Phase::CleaningBackup => "unconfigured",
            _ => "configuration_pending",
        };
        state.last_latency_ms = record.last_latency_ms;
        let configuration = self.read_configuration_status(client, state, record);
        let read_key = self.read_key(client, KeySlot::Active);
        if let Ok(Some(key)) = &read_key {
            state.key_mask = Some(mask_key(key));
        }
        if matches!(client, Client::Cursor)
            && matches!(record.phase, Phase::Idle | Phase::CleaningBackup)
            && state.key_mask.is_some()
        {
            if record.manual_import_confirmed {
                state.configuration_state = "configured";
                state.configured = true;
                if state.model.is_none() {
                    state.model = Some(AUTO_MODEL.to_owned());
                }
            } else {
                state.configuration_state = "import_pending";
            }
        }
        if let Some(verification) = record.verification.as_ref().filter(|_| {
            state.key_mask.is_some() && !matches!(record.phase, Phase::Publishing { .. })
        }) {
            let result = &verification.result;
            state.key_validation = result.state.clone();
            state.key_verified_at = Some(verification.at);
            if state.model.is_none() {
                state.model = result.model.clone();
            }
            state.authentication = result.authentication.clone();
            state.validation_message = Some(result.message.clone());
        }
        if let Err(error) = &read_key {
            state.key_validation = "error".into();
            state.authentication = "unknown".into();
            state.validation_message = Some(error.clone());
        }
        recovery.and(configuration).and(read_key).map(|_| ())
    }

    fn read_configuration_status(
        &self,
        client: Client,
        state: &mut ClientState,
        record: &Record,
    ) -> Result<(), String> {
        if matches!(client, Client::Claude) && !state.automatic && self.profile_source()?.is_some() {
            state.profile_path = Some(self.profile_path()?.to_string_lossy().into_owned());
        }
        if matches!(client, Client::Cursor) {
            return Ok(());
        }
        if record.phase == Phase::Idle || record.phase == Phase::CleaningBackup {
            match self.configuration_written(client) {
                Ok(true) if state.automatic || record.manual_import_confirmed => {
                    state.configuration_state = "configured";
                    state.configured = true;
                    state.model = self.configured_model(client)?;
                }
                Ok(true) => state.configuration_state = "import_pending",
                Ok(false) => {}
                Err(error) => {
                    state.configuration_state = "conflict";
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn restart_locked(&self, client: Client, context: &str) -> Result<Action, String> {
        let completing_restore = self.read_record(client)?.phase == Phase::RestoreCredential;
        let mut record = self.recover(client)?;
        if completing_restore {
            return Ok(Action::new(
                "restored",
                "客户端原配置已恢复，Gateway Key 已清理。",
            ));
        }
        if record.phase == Phase::ManualRestore {
            return Ok(Action::new(
                "restore_confirmation",
                "请在 Claude Desktop 恢复原配置并重启，然后确认清理。",
            ));
        }
        if !self.automatic(client)
            && self.configuration_written(client)?
            && !record.manual_import_confirmed
        {
            return Ok(Action::new(
                "import",
                "请在 Claude Desktop 导入配置，应用更改并重新启动。",
            ));
        }
        let restoring = record.phase == Phase::RestoreRestart;
        if !restoring && !matches!(record.phase, Phase::Idle | Phase::CleaningBackup) {
            return Err("当前配置事务等待恢复".into());
        }
        if restoring && self.credential_referenced(client)? {
            return Err("客户端重新引用了 Gateway 凭据，请核对当前设置".into());
        }
        record.restart = Restart::Pending;
        self.write_record(client, &record)?;
        if let Err(error) = self.reopen(client) {
            return Ok(Action::new(
                "restart_pending",
                format!("{context}。{error}"),
            ));
        }
        record.restart = Restart::Completed;
        if restoring {
            record.phase = Phase::RestoreCredential;
        }
        self.write_record(client, &record)?;
        if restoring {
            self.recover(client)?;
            return Ok(Action::new(
                "restored",
                "客户端原配置已恢复，重启已确认，Gateway Key 已清理。",
            ));
        }
        Ok(if self.is_sandbox() {
            Action::new("simulated", format!("{context}。已模拟重启。"))
        } else {
            Action::new(
                "restarted",
                format!("{context}。已确认客户端重启，请开启新会话验证运行效果。"),
            )
        })
    }

    fn data(&self) -> &Path {
        match &self.location {
            Location::Sandbox { directory, .. } => directory.path(),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { data, .. } => data,
        }
    }

    fn automatic(&self, client: Client) -> bool {
        match client {
            Client::Codex | Client::ClaudeCode | Client::OpenCode => true,
            Client::Claude => cfg!(windows) && !self.is_sandbox(),
            Client::Cursor => false,
        }
    }

    fn needs_gui_restart(&self, client: Client) -> bool {
        if !client.supports_restart() {
            return false;
        }
        if self.is_sandbox() {
            return matches!(client, Client::Codex);
        }
        self.detect_client(client)
            .is_ok_and(|(_, desktop)| desktop)
    }

    fn require_installed(&self, client: Client) -> Result<(), String> {
        if self.is_sandbox() {
            return Ok(());
        }
        // Allow pre-configuring OpenCode & Claude Code even if CLI isn't on Desktop's inherited PATH.
        if matches!(client, Client::OpenCode | Client::ClaudeCode) {
            return Ok(());
        }
        self.installed_version(client).map(|_| ())
    }

    fn record_path(&self, client: Client) -> Result<PathBuf, String> {
        checked_path(self.data(), &format!("{}-lifecycle.json", client.id()))
    }

    fn read_record(&self, client: Client) -> Result<Record, String> {
        read(&self.record_path(client)?)?
            .map(|source| {
                serde_json::from_str(&source).map_err(|_| "客户端事务记录无法解析".into())
            })
            .unwrap_or_else(|| Ok(Record::default()))
    }

    fn write_record(&self, client: Client, record: &Record) -> Result<(), String> {
        let encoded = serde_json::to_vec(record).map_err(|_| "无法编码客户端事务状态")?;
        atomic_write(&self.record_path(client)?, &encoded)?;
        if self.read_record(client)? != *record {
            return Err("客户端事务状态写入后读回不一致".into());
        }
        Ok(())
    }

    fn codex_directory(&self, create: bool) -> Result<PathBuf, String> {
        let dir = match &self.location {
            Location::Sandbox { directory, .. } => directory.path().join("codex"),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => home.join(".codex"),
        };
        if create {
            match fs::create_dir(&dir) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("无法创建 Codex 配置目录".into()),
            }
        }
        Ok(dir)
    }

    fn claude_code_directory(&self, create: bool) -> Result<PathBuf, String> {
        let dir = match &self.location {
            Location::Sandbox { directory, .. } => directory.path().join("claude-code"),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => home.join(".claude"),
        };
        if create {
            fs::create_dir_all(&dir).map_err(|_| "无法创建 Claude Code 配置目录")?;
        }
        Ok(dir)
    }

    fn opencode_config_directory(&self, create: bool) -> Result<PathBuf, String> {
        let dir = match &self.location {
            Location::Sandbox { directory, .. } => directory.path().join("opencode-config"),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => {
                let base = std::env::var_os("XDG_CONFIG_HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .unwrap_or_else(|| home.join(".config"));
                base.join("opencode")
            }
        };
        if create {
            fs::create_dir_all(&dir).map_err(|_| "无法创建 OpenCode 配置目录")?;
        }
        Ok(dir)
    }

    fn opencode_data_directory(&self, create: bool) -> Result<PathBuf, String> {
        let dir = match &self.location {
            Location::Sandbox { directory, .. } => directory.path().join("opencode-data"),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => {
                let base = std::env::var_os("XDG_DATA_HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .unwrap_or_else(|| home.join(".local").join("share"));
                base.join("opencode")
            }
        };
        if create {
            fs::create_dir_all(&dir).map_err(|_| "无法创建 OpenCode 数据目录")?;
        }
        Ok(dir)
    }

    fn cursor_user_directory(&self) -> Result<PathBuf, String> {
        match &self.location {
            Location::Sandbox { directory, .. } => Ok(directory.path().join("cursor-user")),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => Ok(cursor::cursor_user_dir(home)),
        }
    }

    fn display_config_path(&self, client: Client) -> Result<PathBuf, String> {
        match client {
            Client::Codex => Ok(self.codex_directory(false)?.join("config.toml")),
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return Ok(PathBuf::from(r"HKCU\SOFTWARE\Policies\Claude"));
                }
                self.profile_path()
            }
            Client::ClaudeCode => Ok(self.claude_code_directory(false)?.join("settings.json")),
            Client::Cursor => Ok(cursor::cursor_state_db_path(&self.cursor_user_directory()?)),
            Client::OpenCode => Ok(self.opencode_config_directory(false)?.join("opencode.json")),
        }
    }

    fn configured_model(&self, client: Client) -> Result<Option<String>, String> {
        match client {
            Client::Codex => {
                let dir = self.codex_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
                    codex_configured_model(&dir)
                } else {
                    Ok(None)
                }
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return Ok(windows_policy::is_auto_configured(self.data())?
                        .then(|| CLAUDE_AUTO_MODEL.to_owned()));
                }
                Ok((self.profile_uses_auto()? == Some(true)).then(|| CLAUDE_AUTO_MODEL.to_owned()))
            }
            Client::ClaudeCode => {
                let dir = self.claude_code_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Claude Code 配置目录")? {
                    Ok(claude_code_configured(&dir)?.then(|| CLAUDE_AUTO_MODEL.to_owned()))
                } else {
                    Ok(None)
                }
            }
            Client::OpenCode => {
                let cfg = self.opencode_config_directory(false)?;
                let data = self.opencode_data_directory(false)?;
                if cfg.try_exists().map_err(|_| "无法读取 OpenCode 配置目录")?
                    && data.try_exists().map_err(|_| "无法读取 OpenCode 数据目录")?
                {
                    Ok(opencode_configured(&cfg, &data)?.then(|| AUTO_MODEL.to_owned()))
                } else {
                    Ok(None)
                }
            }
            Client::Cursor => {
                let record = self.read_record(Client::Cursor)?;
                let has_key = self.read_key(Client::Cursor, KeySlot::Active)?.is_some();
                Ok((record.manual_import_confirmed && has_key).then(|| AUTO_MODEL.to_owned()))
            }
        }
    }

    fn configuration_written(&self, client: Client) -> Result<bool, String> {
        match client {
            Client::Codex | Client::ClaudeCode | Client::OpenCode => {
                self.configured_model(client).map(|model| model.is_some())
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return windows_policy::is_configured(self.data());
                }
                self.profile_matches()
            }
            Client::Cursor => Ok(self.read_key(Client::Cursor, KeySlot::Active)?.is_some()),
        }
    }

    fn configuration_record_exists(&self, client: Client) -> Result<bool, String> {
        match client {
            Client::Codex => {
                let dir = self.codex_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
                    return crate::configuration::codex_record_exists(&dir);
                }
                Ok(false)
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return windows_policy::record_exists(self.data());
                }
                Ok(false)
            }
            Client::ClaudeCode => {
                let dir = self.claude_code_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Claude Code 配置目录")? {
                    return claude_code_record_exists(&dir);
                }
                Ok(false)
            }
            Client::OpenCode => {
                let dir = self.opencode_config_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 OpenCode 配置目录")? {
                    return opencode_record_exists(&dir);
                }
                Ok(false)
            }
            Client::Cursor => Ok(false),
        }
    }

    fn apply_configuration(
        &self,
        client: Client,
        key: &str,
        model: &str,
        codex_catalog: bool,
    ) -> Result<(), String> {
        match client {
            Client::Codex => apply_codex_with_catalog(
                &self.codex_directory(true)?,
                GATEWAY_ROOT,
                model,
                &self.helper,
                codex_catalog,
            )?,
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    windows_policy::apply(self.data(), &self.helper)?;
                    return self.verify_configuration_written(client);
                }
                if self.profile_uses_auto()? != Some(true) {
                    let profile = claude_profile(GATEWAY_ROOT, &self.helper);
                    atomic_write(&self.profile_path()?, profile.as_bytes())?;
                }
            }
            Client::ClaudeCode => {
                apply_claude_code(&self.claude_code_directory(true)?, GATEWAY_ROOT, key)?;
            }
            Client::OpenCode => {
                apply_opencode(
                    &self.opencode_config_directory(true)?,
                    &self.opencode_data_directory(true)?,
                    GATEWAY_ROOT,
                    key,
                )?;
            }
            Client::Cursor => {
                // Cursor uses safe guided setup (no live state.vscdb write); key is vaulted in keyring.
                return Ok(());
            }
        }
        self.verify_configuration_written(client)
    }

    fn verify_configuration_written(&self, client: Client) -> Result<(), String> {
        #[cfg(test)]
        if self
            .faults
            .borrow_mut()
            .fail_config_readback
            .take()
            .is_some()
        {
            return Err("客户端配置写入后读回不一致".into());
        }
        if !self.configuration_written(client)? {
            return Err("客户端配置写入后读回不一致".into());
        }
        Ok(())
    }

    fn restore_configuration(&self, client: Client) -> Result<(), String> {
        match client {
            Client::Codex => {
                let dir = self.codex_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
                    restore_codex(&dir)?;
                }
                Ok(())
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return windows_policy::restore(self.data());
                }
                self.remove_profile()
            }
            Client::ClaudeCode => {
                let dir = self.claude_code_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Claude Code 配置目录")? {
                    restore_claude_code(&dir)?;
                }
                Ok(())
            }
            Client::OpenCode => {
                let cfg = self.opencode_config_directory(false)?;
                let data = self.opencode_data_directory(false)?;
                if cfg.try_exists().map_err(|_| "无法读取 OpenCode 配置目录")? {
                    if !data.try_exists().map_err(|_| "无法读取 OpenCode 数据目录")? {
                        fs::create_dir_all(&data).map_err(|_| "无法访问 OpenCode 数据目录")?;
                    }
                    restore_opencode(&cfg, &data)?;
                }
                Ok(())
            }
            Client::Cursor => Ok(()),
        }
    }

    fn credential_referenced(&self, client: Client) -> Result<bool, String> {
        match client {
            Client::Codex => {
                let dir = self.codex_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Codex 配置目录")? {
                    return codex_credential_referenced(&dir);
                }
                Ok(false)
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if !self.is_sandbox() {
                    return windows_policy::credential_referenced(&self.helper);
                }
                self.profile_matches()
            }
            Client::ClaudeCode => {
                let dir = self.claude_code_directory(false)?;
                if dir.try_exists().map_err(|_| "无法读取 Claude Code 配置目录")? {
                    return claude_code_credential_referenced(&dir);
                }
                Ok(false)
            }
            Client::OpenCode => {
                let cfg = self.opencode_config_directory(false)?;
                let data = self.opencode_data_directory(false)?;
                if cfg.try_exists().map_err(|_| "无法读取 OpenCode 配置目录")?
                    && data.try_exists().map_err(|_| "无法读取 OpenCode 数据目录")?
                {
                    return opencode_credential_referenced(&cfg, &data);
                }
                Ok(false)
            }
            Client::Cursor => Ok(false),
        }
    }

    fn profile_path(&self) -> Result<PathBuf, String> {
        checked_path(self.data(), CLAUDE_PROFILE)
    }

    fn profile_source(&self) -> Result<Option<String>, String> {
        read(&self.profile_path()?)
    }

    fn profile_matches(&self) -> Result<bool, String> {
        Ok(self.profile_uses_auto()?.is_some())
    }

    fn profile_uses_auto(&self) -> Result<Option<bool>, String> {
        let Some(source) = self.profile_source()? else {
            return Ok(None);
        };
        let actual = serde_json::from_str::<serde_json::Value>(&source)
            .map_err(|_| "Claude 导入文件存在外部改动，当前文件已保留")?;
        let mut expected = claude_profile_settings(GATEWAY_ROOT, &self.helper);
        if actual == expected {
            return Ok(Some(true));
        }
        expected["inferenceModels"] =
            serde_json::json!([{ "name": AUTO_MODEL, "labelOverride": "Korvexor Auto" }]);
        if actual == expected {
            return Ok(Some(false));
        }
        expected.as_object_mut().unwrap().remove("inferenceModels");
        if actual == expected {
            return Ok(Some(false));
        }
        if let Some(actual_helper) = actual
            .get("inferenceCredentialHelper")
            .and_then(serde_json::Value::as_str)
            && is_same_dir_legacy_helper_rename(actual_helper, &self.helper)
        {
            let mut legacy = claude_profile_settings(GATEWAY_ROOT, Path::new(actual_helper));
            if actual == legacy {
                return Ok(Some(false));
            }
            legacy["inferenceModels"] =
                serde_json::json!([{ "name": AUTO_MODEL, "labelOverride": "Korvexor Auto" }]);
            if actual == legacy {
                return Ok(Some(false));
            }
            legacy.as_object_mut().unwrap().remove("inferenceModels");
            if actual == legacy {
                return Ok(Some(false));
            }
        }
        Err("Claude 导入文件存在外部改动，当前文件已保留".into())
    }

    fn remove_profile(&self) -> Result<(), String> {
        if self.profile_matches()? {
            durable_remove(&self.profile_path()?)?;
        }
        if self.profile_source()?.is_some() {
            return Err("Claude 导入文件清理后读回不一致".into());
        }
        Ok(())
    }

    fn probe(&self, client: Client, _key: &str, required: Option<&str>) -> KeyCheck {
        match &self.location {
            Location::Sandbox { .. } => {
                evaluate_model_catalog(client.protocol(), required, 200, SANDBOX_CATALOG)
            }
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => crate::gateway::probe(client.protocol(), _key, required),
        }
    }

    fn supports_codex_catalog(&self, _key: &str) -> bool {
        #[cfg(test)]
        if let Some((status, reason)) = self.faults.borrow().codex_catalog_failure.clone() {
            self.record_codex_catalog_warning(status, &reason);
            return false;
        }
        match &self.location {
            Location::Sandbox { .. } => true,
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => match crate::gateway::check_codex_auto_catalog(_key) {
                Ok(()) => true,
                Err((http_status, reason)) => {
                    self.record_codex_catalog_warning(http_status, &reason);
                    false
                }
            },
        }
    }

    #[cfg(any(
        test,
        all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )
    ))]
    fn record_codex_catalog_warning(&self, http_status: Option<u16>, reason: &str) {
        eprintln!("[korvexor-gateway][warn] codex catalog check failed: {reason}");
        let _ = self.state.record_diagnostic_event(&NewDiagnosticEvent {
            level: "warn".into(),
            component: "codex_catalog".into(),
            error_code: "codex_catalog_unavailable".into(),
            message: reason.to_owned(),
            client: Some(Client::Codex.id().into()),
            http_status,
            latency_ms: None,
        });
    }

    fn reopen(&self, _client: Client) -> Result<(), String> {
        #[cfg(test)]
        if self.faults.borrow().quit_timeout {
            return Err("客户端仍在运行，请结束当前任务后重试重启".into());
        }
        match &self.location {
            Location::Sandbox { .. } => Ok(()),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => platform::reopen(home, _client),
        }
    }

    fn read_key(&self, client: Client, slot: KeySlot) -> Result<Option<String>, String> {
        match &self.location {
            Location::Sandbox { vault, .. } => {
                Ok(vault.borrow_mut().keys(slot)[client.index()].clone())
            }
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => credentials::read_key(client, slot),
        }
    }

    fn write_key(&self, client: Client, slot: KeySlot, key: Option<&str>) -> Result<(), String> {
        match &self.location {
            Location::Sandbox { vault, .. } => {
                vault.borrow_mut().keys(slot)[client.index()] = key.map(str::to_owned);
            }
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => credentials::set_key(client, slot, key)?,
        }
        #[cfg(test)]
        if matches!(slot, KeySlot::Active)
            && self.faults.borrow_mut().fail_key_readback.take().is_some()
        {
            return Err("系统凭据库写入后读回不一致".into());
        }
        if self.read_key(client, slot)?.as_deref() != key {
            return Err("系统凭据库写入后读回不一致".into());
        }
        Ok(())
    }
}

fn verification(result: KeyCheck) -> Verification {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    Verification { at, result }
}

fn mask_key(key: &str) -> String {
    if key.len() <= 8 || !key.is_ascii() {
        return "••••".into();
    }
    format!("••••{}", &key[key.len() - 4..])
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub fn emit_credential(client: Client) -> Result<(), String> {
    let key = credentials::read_key(client, KeySlot::Active)?.ok_or("未配置 Gateway API Key")?;
    validate_key(&key)?;
    println!("{key}");
    Ok(())
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
fn assemble_account_session(
    access: Option<String>,
    refresh: Option<String>,
    email: Option<String>,
    origin: Option<String>,
) -> Option<crate::account::AccountSession> {
    let access_token = access
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let refresh_token = refresh
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if access_token.is_none() && refresh_token.is_none() {
        return None;
    }
    let email = email
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();
    let auth_origin = origin
        .as_deref()
        .map(crate::account::AuthOrigin::from_storage)
        .unwrap_or(crate::account::AuthOrigin::Direct);
    Some(crate::account::AccountSession {
        access_token: access_token.unwrap_or_default(),
        refresh_token: refresh_token.unwrap_or_default(),
        email,
        auth_origin,
    })
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
fn clear_all_slots<T, F, const N: usize>(slots: [T; N], mut clear: F) -> Result<(), String>
where
    F: FnMut(T) -> Result<(), String>,
{
    let mut first_error = None;
    for slot in slots {
        if let Err(error) = clear(slot)
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
fn write_account_session_atomic<T: Copy, R, W>(
    slots: [T; 4],
    session: &crate::account::AccountSession,
    mut read: R,
    mut write: W,
) -> Result<(), String>
where
    R: FnMut(T) -> Result<Option<String>, String>,
    W: FnMut(T, Option<&str>) -> Result<(), String>,
{
    let access = session.access_token.trim();
    let refresh = session.refresh_token.trim();
    if access.is_empty() || refresh.is_empty() {
        return Err("无法保存不完整的账号凭据".into());
    }
    let email = session.email.trim();
    let origin = session.auth_origin.as_storage();
    let targets: [(T, Option<&str>); 4] = [
        (slots[0], Some(refresh)),
        (slots[1], (!email.is_empty()).then_some(email)),
        (slots[2], Some(origin)),
        (slots[3], Some(access)),
    ];
    let prior: [Option<String>; 4] = [
        read(slots[0]).ok().flatten(),
        read(slots[1]).ok().flatten(),
        read(slots[2]).ok().flatten(),
        read(slots[3]).ok().flatten(),
    ];
    for (index, &(slot, value)) in targets.iter().enumerate() {
        if let Err(error) = write(slot, value) {
            for rollback in (0..index).rev() {
                let _ = write(slots[rollback], prior[rollback].as_deref());
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn read_legacy_keyring_account_session() -> Result<Option<crate::account::AccountSession>, String> {
    let access = credentials::read_account_slot(credentials::AccountSlot::Access)?;
    let refresh = credentials::read_account_slot(credentials::AccountSlot::Refresh)?;
    if access.as_deref().is_none_or(|value| value.trim().is_empty())
        && refresh
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return Ok(None);
    }
    let email = credentials::read_account_slot(credentials::AccountSlot::Email)?;
    let origin = credentials::read_account_slot(credentials::AccountSlot::AuthOrigin)?;
    Ok(assemble_account_session(access, refresh, email, origin))
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub fn read_account_session() -> Result<Option<crate::account::AccountSession>, String> {
    if let Ok(store) = crate::storage::live_state_store() {
        if let Ok(Some(session)) = store.read_session() {
            return Ok(Some(session));
        }
        // Transparent one-time migration from legacy 4-slot OS keyring entries.
        if let Ok(Some(legacy)) = read_legacy_keyring_account_session() {
            let _ = store.save_session(&legacy);
            return Ok(Some(legacy));
        }
        return Ok(None);
    }
    read_legacy_keyring_account_session()
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub fn save_account_session(session: &crate::account::AccountSession) -> Result<(), String> {
    if let Ok(store) = crate::storage::live_state_store() {
        return store.save_session(session);
    }
    write_account_session_atomic(
        [
            credentials::AccountSlot::Refresh,
            credentials::AccountSlot::Email,
            credentials::AccountSlot::AuthOrigin,
            credentials::AccountSlot::Access,
        ],
        session,
        credentials::read_account_slot,
        credentials::set_account_slot,
    )
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub fn clear_account_session() -> Result<(), String> {
    let sqlite_result = crate::storage::live_state_store().and_then(|store| store.clear_session());
    let keyring_result = clear_all_slots(
        [
            credentials::AccountSlot::Access,
            credentials::AccountSlot::Refresh,
            credentials::AccountSlot::Email,
            credentials::AccountSlot::AuthOrigin,
        ],
        |slot| credentials::set_account_slot(slot, None),
    );
    sqlite_result.or(keyring_result)
}

#[cfg(test)]
#[derive(Default)]
struct TestFaults {
    fail_config_readback: Option<()>,
    fail_key_readback: Option<()>,
    quit_timeout: bool,
    codex_catalog_failure: Option<(Option<u16>, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::configuration::apply_codex;

    #[test]
    fn failed_configuration_readback_restores_original_config_and_leaves_no_key() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        let config = desktop.codex_directory(true).unwrap().join("config.toml");
        let original = "model = \"original\"\n";
        fs::write(&config, original).unwrap();
        desktop.faults.borrow_mut().fail_config_readback = Some(());

        assert!(desktop.apply(client, "test-candidate-key").is_err());
        assert_eq!(fs::read_to_string(config).unwrap(), original);
        assert!(desktop.read_key(client, KeySlot::Active).unwrap().is_none());
        assert!(desktop.read_record(client).unwrap().phase == Phase::Idle);
    }

    #[test]
    fn failed_rotation_readback_preserves_previous_credential_and_validation() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        desktop.apply(client, "test-original-key-1283").unwrap();
        let record = desktop.read_record(client).unwrap();
        desktop.faults.borrow_mut().fail_key_readback = Some(());

        assert!(
            desktop
                .update_key(client, "test-replacement-key-9876")
                .is_err()
        );
        assert_eq!(
            desktop.download_key(client, None).unwrap(),
            "test-original-key-1283"
        );
        assert!(desktop.read_record(client).unwrap() == record);
        assert!(desktop.read_key(client, KeySlot::Backup).unwrap().is_none());
        assert!(desktop.configuration_written(client).unwrap());
    }

    #[test]
    fn failed_first_key_publication_restores_config_before_awaiting_restart() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        desktop.faults.borrow_mut().fail_key_readback = Some(());

        assert!(desktop.apply(client, "test-candidate-key").is_err());
        assert!(!desktop.configuration_written(client).unwrap());
        assert_eq!(
            desktop.status().clients[0].configuration_state,
            "restore_pending"
        );
        assert!(desktop.read_key(client, KeySlot::Active).unwrap().is_some());

        assert_eq!(desktop.restart(client).state, "restored");
        assert!(desktop.read_key(client, KeySlot::Active).unwrap().is_none());
    }

    #[test]
    fn interrupted_publication_recovers_previous_key_before_releasing_backup() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        desktop.apply(client, "test-original-key").unwrap();
        let original = desktop.read_record(client).unwrap();
        desktop
            .write_key(client, KeySlot::Backup, Some("test-original-key"))
            .unwrap();
        desktop
            .write_record(
                client,
                &Record {
                    phase: Phase::Publishing {
                        revert_configuration: false,
                        had_key: true,
                    },
                    ..original.clone()
                },
            )
            .unwrap();
        desktop
            .write_key(client, KeySlot::Active, Some("test-interrupted-key"))
            .unwrap();

        assert_eq!(
            desktop.download_key(client, None).unwrap(),
            "test-original-key"
        );
        assert!(desktop.read_record(client).unwrap() == original);
        assert!(desktop.read_key(client, KeySlot::Backup).unwrap().is_none());
    }

    #[test]
    fn restore_keeps_key_when_old_process_does_not_exit() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        desktop.apply(client, "test-original-key").unwrap();
        desktop.faults.borrow_mut().quit_timeout = true;

        assert_eq!(desktop.restore(client).unwrap().state, "restart_pending");
        assert_eq!(
            desktop.download_key(client, None).unwrap(),
            "test-original-key"
        );
        let status = desktop.status();
        assert_eq!(status.clients[0].configuration_state, "restore_pending");
        assert_eq!(status.clients[0].restart_state, "pending");
        assert!(!desktop.configuration_written(client).unwrap());

        desktop.faults.borrow_mut().quit_timeout = false;
        assert_eq!(desktop.restart(client).state, "restored");
        assert!(desktop.download_key(client, None).is_err());
    }

    #[test]
    fn manual_restore_confirmation_retries_after_vault_readback_fails() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Claude;
        desktop.apply(client, "test-original-key").unwrap();
        desktop.restore(client).unwrap();
        desktop.faults.borrow_mut().fail_key_readback = Some(());

        assert!(desktop.confirm_manual_restore(client).is_err());
        assert_eq!(
            desktop.confirm_manual_restore(client).unwrap().state,
            "restored"
        );
        assert!(desktop.download_key(client, None).is_err());
    }

    #[test]
    fn restore_conflict_preserves_manual_edit_and_stored_credential() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        desktop.apply(client, "test-original-key").unwrap();
        let path = desktop.codex_directory(false).unwrap().join("config.toml");
        let manual = fs::read_to_string(&path)
            .unwrap()
            .replace("credential-helper", "user-helper");
        fs::write(&path, &manual).unwrap();

        assert!(desktop.restore(client).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), manual);
        assert_eq!(
            desktop
                .read_key(client, KeySlot::Active)
                .unwrap()
                .as_deref(),
            Some("test-original-key")
        );
    }

    #[test]
    fn saved_key_reconfigures_legacy_codex_to_auto_and_preserves_original() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        let dir = desktop.codex_directory(true).unwrap();
        let config = dir.join("config.toml");
        let original = "model = \"original\"\nmodel_provider = \"openai\"\n";
        fs::write(&config, original).unwrap();
        apply_codex(&dir, GATEWAY_ROOT, "gpt-5.4", &desktop.helper).unwrap();
        desktop
            .write_key(client, KeySlot::Active, Some("test-original-key"))
            .unwrap();

        assert_eq!(
            desktop.status().clients[0].model.as_deref(),
            Some("gpt-5.4")
        );
        let changed = fs::read_to_string(&config)
            .unwrap()
            .replace("gpt-5.4", "user-model");
        fs::write(&config, changed).unwrap();
        desktop.helper = desktop.data().join("relocated-credential-helper");
        assert_eq!(desktop.status().clients[0].configuration_state, "conflict");
        desktop.apply_using_saved_key(client).unwrap();
        assert_eq!(
            desktop.status().clients[0].model.as_deref(),
            Some(AUTO_MODEL)
        );
        assert_eq!(
            desktop.download_key(client, None).unwrap(),
            "test-original-key"
        );
        desktop.restore(client).unwrap();
        assert_eq!(fs::read_to_string(config).unwrap(), original);
    }

    #[test]
    fn saved_key_migrates_a_legacy_claude_profile_and_requests_reimport() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Claude;
        let mut legacy = claude_profile_settings(GATEWAY_ROOT, &desktop.helper);
        legacy.as_object_mut().unwrap().remove("inferenceModels");
        let path = desktop.profile_path().unwrap();
        fs::write(&path, legacy.to_string()).unwrap();
        desktop
            .write_key(client, KeySlot::Active, Some("test-original-key"))
            .unwrap();
        desktop.confirm_manual_import(client).unwrap();

        assert_eq!(
            desktop.apply_using_saved_key(client).unwrap().state,
            "import"
        );
        assert_eq!(
            desktop.status().clients[1].configuration_state,
            "import_pending"
        );
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .contains(CLAUDE_AUTO_MODEL)
        );
        desktop.confirm_manual_import(client).unwrap();
        assert_eq!(
            desktop.status().clients[1].model.as_deref(),
            Some(CLAUDE_AUTO_MODEL)
        );
        assert_eq!(
            desktop.apply_using_saved_key(client).unwrap().state,
            "key_updated"
        );
    }

    #[test]
    fn saved_key_migrates_claude_generic_auto_and_requests_reimport() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Claude;
        let mut legacy = claude_profile_settings(GATEWAY_ROOT, &desktop.helper);
        legacy["inferenceModels"] = serde_json::json!([
            {"name": AUTO_MODEL, "labelOverride": "Korvexor Auto"}
        ]);
        let path = desktop.profile_path().unwrap();
        fs::write(&path, legacy.to_string()).unwrap();
        desktop
            .write_key(client, KeySlot::Active, Some("fixture-key"))
            .unwrap();
        desktop.confirm_manual_import(client).unwrap();
        assert_eq!(
            desktop.apply_using_saved_key(client).unwrap().state,
            "import"
        );
        let profile: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(profile["inferenceModels"][0]["name"], CLAUDE_AUTO_MODEL);
        assert_eq!(profile["inferenceModels"][0]["labelOverride"], "Auto");
        desktop.confirm_manual_import(client).unwrap();
        assert_eq!(
            desktop.status().clients[1].model.as_deref(),
            Some(CLAUDE_AUTO_MODEL)
        );
    }

    #[test]
    fn held_operation_lock_rejects_other_mutations_without_touching_the_vault() {
        let mut desktop = Desktop::sandbox().unwrap();
        let client = Client::Codex;
        let held = operation_lock(desktop.data(), TRANSACTION_LOCK).unwrap();

        assert!(desktop.apply(client, "test-key").is_err());
        assert!(desktop.read_key(client, KeySlot::Active).unwrap().is_none());
        drop(held);
        assert!(desktop.apply(client, "test-key").is_ok());
    }

    #[test]
    fn update_is_blocked_while_lock_is_held_or_client_transaction_is_incomplete() {
        let mut desktop = Desktop::sandbox().unwrap();
        assert!(desktop.ensure_update_safe().is_ok());

        let held = operation_lock(desktop.data(), TRANSACTION_LOCK).unwrap();
        assert!(desktop.ensure_update_safe().is_err());
        drop(held);
        assert!(desktop.ensure_update_safe().is_ok());

        desktop.apply(Client::Codex, "test-key").unwrap();
        desktop.faults.borrow_mut().quit_timeout = true;
        assert_eq!(
            desktop.restore(Client::Codex).unwrap().state,
            "restart_pending"
        );
        assert!(desktop.ensure_update_safe().is_err());

        desktop.faults.borrow_mut().quit_timeout = false;
        assert_eq!(desktop.restart(Client::Codex).state, "restored");
        assert!(desktop.ensure_update_safe().is_ok());
    }

    #[test]
    fn account_session_assembly_handles_absent_partial_and_complete_slots() {
        use crate::account::AuthOrigin;

        assert_eq!(assemble_account_session(None, None, None, None), None);
        assert_eq!(
            assemble_account_session(
                Some("   ".into()),
                Some("".into()),
                Some("alice@example.com".into()),
                None,
            ),
            None
        );

        let refresh_only = assemble_account_session(
            None,
            Some(" ref_tok ".into()),
            Some(" alice@example.com ".into()),
            None,
        )
        .unwrap();
        assert_eq!(refresh_only.access_token, "");
        assert_eq!(refresh_only.refresh_token, "ref_tok");
        assert_eq!(refresh_only.email, "alice@example.com");
        assert_eq!(refresh_only.auth_origin, AuthOrigin::Direct);

        let access_only =
            assemble_account_session(Some("acc_tok".into()), None, None, Some("oidc".into()))
                .unwrap();
        assert_eq!(access_only.access_token, "acc_tok");
        assert_eq!(access_only.refresh_token, "");
        assert_eq!(access_only.email, "");
        assert_eq!(access_only.auth_origin, AuthOrigin::Oidc);

        let complete = assemble_account_session(
            Some("acc_1".into()),
            Some("ref_1".into()),
            Some("bob@example.com".into()),
            Some("direct".into()),
        )
        .unwrap();
        assert_eq!(complete.access_token, "acc_1");
        assert_eq!(complete.refresh_token, "ref_1");
        assert_eq!(complete.email, "bob@example.com");
        assert_eq!(complete.auth_origin, AuthOrigin::Direct);
    }

    #[test]
    fn clear_all_slots_attempts_all_three_deletions_despite_partial_errors() {
        let mut attempted = Vec::new();
        let result = clear_all_slots(["access", "refresh", "email"], |slot| {
            attempted.push(slot);
            if slot == "access" {
                Err("first failure".into())
            } else if slot == "refresh" {
                Err("second failure".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(attempted, vec!["access", "refresh", "email"]);
        assert_eq!(result.unwrap_err(), "first failure");

        let mut ok_attempted = Vec::new();
        assert!(
            clear_all_slots(["access", "refresh", "email"], |slot| {
                ok_attempted.push(slot);
                Ok(())
            })
            .is_ok()
        );
        assert_eq!(ok_attempted, vec!["access", "refresh", "email"]);
    }

    #[test]
    fn write_account_session_atomic_writes_in_order_and_rejects_incomplete_sessions() {
        use crate::account::AuthOrigin;
        use std::collections::HashMap;

        let store: RefCell<HashMap<&str, String>> = RefCell::default();
        let mut write_order = Vec::new();

        let incomplete = crate::account::AccountSession {
            access_token: "  ".into(),
            refresh_token: "ref_1".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        };
        assert!(
            write_account_session_atomic(
                ["refresh", "email", "origin", "access"],
                &incomplete,
                |slot| Ok(store.borrow().get(slot).cloned()),
                |slot, value| {
                    write_order.push(slot);
                    match value {
                        Some(v) => {
                            store.borrow_mut().insert(slot, v.to_owned());
                        }
                        None => {
                            store.borrow_mut().remove(slot);
                        }
                    }
                    Ok(())
                },
            )
            .is_err()
        );
        assert!(write_order.is_empty());
        assert!(store.borrow().is_empty());

        let valid = crate::account::AccountSession {
            access_token: " acc_1 ".into(),
            refresh_token: " ref_1 ".into(),
            email: " alice@example.com ".into(),
            auth_origin: AuthOrigin::Oidc,
        };
        write_account_session_atomic(
            ["refresh", "email", "origin", "access"],
            &valid,
            |slot| Ok(store.borrow().get(slot).cloned()),
            |slot, value| {
                write_order.push(slot);
                match value {
                    Some(v) => {
                        store.borrow_mut().insert(slot, v.to_owned());
                    }
                    None => {
                        store.borrow_mut().remove(slot);
                    }
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(write_order, vec!["refresh", "email", "origin", "access"]);
        let snapshot = store.borrow();
        assert_eq!(snapshot.get("refresh").map(String::as_str), Some("ref_1"));
        assert_eq!(
            snapshot.get("email").map(String::as_str),
            Some("alice@example.com")
        );
        assert_eq!(snapshot.get("origin").map(String::as_str), Some("oidc"));
        assert_eq!(snapshot.get("access").map(String::as_str), Some("acc_1"));
    }

    #[test]
    fn write_account_session_atomic_rolls_back_fresh_save_on_partial_failure() {
        use crate::account::AuthOrigin;
        use std::collections::HashMap;

        for fail_on in ["email", "origin", "access"] {
            let store: RefCell<HashMap<&str, String>> = RefCell::default();
            let session = crate::account::AccountSession {
                access_token: "acc_new".into(),
                refresh_token: "ref_new".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Oidc,
            };
            let result = write_account_session_atomic(
                ["refresh", "email", "origin", "access"],
                &session,
                |slot| Ok(store.borrow().get(slot).cloned()),
                |slot, value| {
                    if slot == fail_on && value.is_some() {
                        return Err(format!("boom on {slot}"));
                    }
                    match value {
                        Some(v) => {
                            store.borrow_mut().insert(slot, v.to_owned());
                        }
                        None => {
                            store.borrow_mut().remove(slot);
                        }
                    }
                    Ok(())
                },
            );
            assert_eq!(result.unwrap_err(), format!("boom on {fail_on}"));
            assert!(
                store.borrow().is_empty(),
                "fresh save failure on {fail_on} must leave no orphan slots, got {:?}",
                store.borrow()
            );
        }
    }

    #[test]
    fn write_account_session_atomic_restores_prior_values_on_overwrite_failure() {
        use crate::account::AuthOrigin;
        use std::collections::HashMap;

        for fail_on in ["email", "origin", "access"] {
            let store = RefCell::new(HashMap::from([
                ("refresh", "ref_old".to_owned()),
                ("email", "old@example.com".to_owned()),
                ("origin", "direct".to_owned()),
                ("access", "acc_old".to_owned()),
            ]));
            let next_session = crate::account::AccountSession {
                access_token: "acc_new".into(),
                refresh_token: "ref_new".into(),
                email: "new@example.com".into(),
                auth_origin: AuthOrigin::Oidc,
            };
            let result = write_account_session_atomic(
                ["refresh", "email", "origin", "access"],
                &next_session,
                |slot| Ok(store.borrow().get(slot).cloned()),
                |slot, value| {
                    let trigger = match fail_on {
                        "email" => "new@example.com",
                        "origin" => "oidc",
                        _ => "acc_new",
                    };
                    if slot == fail_on && value == Some(trigger) {
                        return Err(format!("boom on {slot}"));
                    }
                    match value {
                        Some(v) => {
                            store.borrow_mut().insert(slot, v.to_owned());
                        }
                        None => {
                            store.borrow_mut().remove(slot);
                        }
                    }
                    Ok(())
                },
            );
            assert_eq!(result.unwrap_err(), format!("boom on {fail_on}"));
            let snapshot = store.borrow();
            assert_eq!(snapshot.get("refresh").map(String::as_str), Some("ref_old"));
            assert_eq!(
                snapshot.get("email").map(String::as_str),
                Some("old@example.com")
            );
            assert_eq!(snapshot.get("origin").map(String::as_str), Some("direct"));
            assert_eq!(snapshot.get("access").map(String::as_str), Some("acc_old"));
        }
    }

    #[test]
    fn sandbox_claude_code_opencode_and_cursor_full_lifecycle() {
        let mut desktop = Desktop::sandbox().unwrap();

        // Claude Code CLI (automatic, no GUI restart)
        let cc = desktop.apply(Client::ClaudeCode, "kvx_live_cc_1234").unwrap();
        assert_eq!(cc.state, "configured");
        let status = desktop.status();
        let cc_state = &status.clients[Client::ClaudeCode.index()];
        assert!(cc_state.configured);
        assert_eq!(cc_state.model.as_deref(), Some(CLAUDE_AUTO_MODEL));
        assert!(!cc_state.supports_restart);
        desktop.restore(Client::ClaudeCode).unwrap();
        assert!(!desktop.status().clients[Client::ClaudeCode.index()].configured);

        // OpenCode (automatic, secret-free opencode.json + auth.json)
        let oc = desktop.apply(Client::OpenCode, "kvx_live_oc_5678").unwrap();
        assert_eq!(oc.state, "configured");
        let oc_state = &desktop.status().clients[Client::OpenCode.index()];
        assert!(oc_state.configured);
        assert_eq!(oc_state.model.as_deref(), Some(AUTO_MODEL));
        desktop.restore(Client::OpenCode).unwrap();
        assert!(!desktop.status().clients[Client::OpenCode.index()].configured);

        // Cursor (safe guided setup + manual confirm + manual restore)
        let cur = desktop.apply(Client::Cursor, "kvx_live_cur_9999").unwrap();
        assert_eq!(cur.state, "cursor_setup");
        assert_eq!(
            desktop.status().clients[Client::Cursor.index()].configuration_state,
            "import_pending"
        );
        assert_eq!(
            desktop
                .active_key_for_guided_setup(Client::Cursor)
                .unwrap()
                .as_deref(),
            Some("kvx_live_cur_9999")
        );
        desktop.confirm_manual_import(Client::Cursor).unwrap();
        assert!(desktop.status().clients[Client::Cursor.index()].configured);
        let test = desktop.test_inference(Client::Cursor).unwrap();
        assert_eq!(test.latency_ms, Some(42));
        let restore = desktop.restore(Client::Cursor).unwrap();
        assert_eq!(restore.state, "restore_confirmation");
        desktop.confirm_manual_restore(Client::Cursor).unwrap();
        assert!(!desktop.status().clients[Client::Cursor.index()].configured);
        assert!(
            desktop
                .active_key_for_guided_setup(Client::Cursor)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn status_auto_reconciles_legacy_codex_config_exe_rename_and_clears_models_cache() {
        let mut desktop = Desktop::sandbox().unwrap();
        let install_dir = desktop.data().join("install");
        fs::create_dir_all(&install_dir).unwrap();
        let old_helper = install_dir.join("korvexor-gateway-desktop.exe");
        let new_helper = install_dir.join("korvexor-gateway.exe");
        desktop.helper = new_helper.clone();

        let dir = desktop.codex_directory(true).unwrap();
        let config = dir.join("config.toml");
        let journal = dir.join(".korvexor-desktop.json");
        let cache = dir.join("models_cache.json");

        let legacy_config = format!(
            "model_provider = \"korvexor\"\nmodel = \"korvexor/auto\"\n\n[model_providers.korvexor]\nname = \"Korvexor\"\nbase_url = \"https://api.korvexor.cn/v1\"\nwire_api = \"responses\"\n\n[model_providers.korvexor.auth]\ncommand = \"{}\"\nargs = [\"--credential\", \"codex\"]\n",
            old_helper.to_str().unwrap().replace('\\', "\\\\")
        );
        fs::write(&config, legacy_config).unwrap();
        fs::write(
            &journal,
            serde_json::json!({
                "original_model": null,
                "original_provider": null,
                "had_file": false,
                "had_providers": false,
                "applied": {
                    "base_url": "https://api.korvexor.cn/v1",
                    "model": "korvexor/auto",
                    "helper": old_helper.to_str().unwrap()
                }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(&cache, r#"{"models":[{"slug":"gpt-6-luna"}]}"#).unwrap();
        desktop
            .write_key(Client::Codex, KeySlot::Active, Some("kvx_live_codex_1234"))
            .unwrap();

        let status = desktop.status();
        assert!(status.clients[Client::Codex.index()].configured);
        assert_eq!(
            status.clients[Client::Codex.index()].model.as_deref(),
            Some(AUTO_MODEL)
        );
        assert!(!cache.exists(), "models_cache.json should be cleared");

        let healed = fs::read_to_string(&config).unwrap();
        assert!(healed.contains("requires_openai_auth = false"));
        assert!(healed.contains("model_catalog_url = \"https://api.korvexor.cn/v1/codex-models\""));
        assert!(healed.contains("timeout_ms = 10000"));
        assert!(healed.contains("korvexor-gateway.exe"));
        assert!(!healed.contains("korvexor-gateway-desktop.exe"));
    }

    #[test]
    fn codex_catalog_unavailable_records_diagnostic_warning() {
        let mut desktop = Desktop::sandbox().unwrap();
        desktop.faults.borrow_mut().codex_catalog_failure = Some((
            Some(200),
            "Codex 模型目录接口 /v1/codex-models 响应格式不兼容".into(),
        ));

        desktop.apply(Client::Codex, "kvx_live_codex_5678").unwrap();
        let events = desktop.state_store().recent_diagnostic_events(10).unwrap();
        assert!(
            events.iter().any(|e| {
                e.level == "warn"
                    && e.component == "codex_catalog"
                    && e.error_code == "codex_catalog_unavailable"
                    && e.http_status == Some(200)
                    && e.client.as_deref() == Some("codex")
            }),
            "expected diagnostic warning event when codex catalog check fails, got: {events:?}"
        );
    }
}
