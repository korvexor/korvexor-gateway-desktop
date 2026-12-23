use crate::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RedeemOutcome, RegisterResponse,
    ResendResponse, validate_cdk_code, validate_email, validate_password,
    validate_verify_code as account_validate_verify_code,
};
use crate::configuration::cursor::{CursorSetupGuide, default_cursor_setup_guide};
use crate::desktop::installer_jobs::InstallProgress;
use crate::desktop::updater::{UpdateProgress, UpdateStatus};
use crate::desktop::{Action, Client, ClientState, Status};
use std::fmt;

pub const CONSOLE_URL: &str = crate::account::CONSOLE_ROOT;
pub const UPGRADE_URL: &str = crate::account::UPGRADE_URL;
pub const REDEEM_URL: &str = crate::account::REDEEM_URL;
pub const BIND_PROVIDER_URL: &str = crate::account::BIND_PROVIDER_URL;
pub const ACCOUNTS_URL: &str = crate::account::ACCOUNTS_ROOT;
pub const WEBSITE_URL: &str = "https://www.korvexor.com/";

pub fn client_index(client: Client) -> usize {
    client.index()
}

pub fn client_display_name(client: Client) -> &'static str {
    match client {
        Client::Codex => "Codex",
        Client::Claude => "Claude Desktop",
        Client::ClaudeCode => "Claude Code",
        Client::Cursor => "Cursor",
        Client::OpenCode => "OpenCode",
    }
}

pub fn client_short_name(client: Client) -> &'static str {
    match client {
        Client::Codex => "Codex",
        Client::Claude => "Claude",
        Client::ClaudeCode => "Claude Code",
        Client::Cursor => "Cursor",
        Client::OpenCode => "OpenCode",
    }
}

pub fn client_protocol_label(client: Client) -> &'static str {
    match client {
        Client::Codex => "Responses",
        Client::Claude | Client::ClaudeCode => "Anthropic",
        Client::Cursor | Client::OpenCode => "OpenAI v1",
    }
}

pub fn client_config_mode_label(automatic: bool) -> &'static str {
    if automatic { "自动配置" } else { "手动复制" }
}

pub fn format_number(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_percent(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0".into();
    }
    let rounded = (value * 10.0).round();
    if rounded <= 0.0 {
        return "0".into();
    }
    if rounded < u64::MAX as f64 {
        let tenths = rounded as u64;
        if tenths.is_multiple_of(10) {
            return (tenths / 10).to_string();
        }
        return format!("{}.{}", tenths / 10, tenths % 10);
    }
    format!("{value:.0}")
}

pub fn format_tier(tier: Option<&str>) -> String {
    let raw = tier.unwrap_or("").trim();
    if raw.is_empty() {
        return "Korvexor".into();
    }
    match raw.to_ascii_lowercase().as_str() {
        "free" => "基础版".into(),
        "trial" => "体验卡".into(),
        "standard" => "标准版".into(),
        "starter" => "Starter".into(),
        "pro" => "Pro".into(),
        "team" => "Team".into(),
        "enterprise" => "企业版".into(),
        "byok" => "BYOK".into(),
        _ => {
            let mut chars = raw.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(chars.as_str());
                    out
                }
                None => "Korvexor".into(),
            }
        }
    }
}

pub fn validate_register_inputs(email: &str, password: &str) -> Result<(String, String), String> {
    let email = validate_email(email)?;
    let password = validate_password(password)?;
    Ok((email, password.to_owned()))
}

pub fn validate_verify_code(code: &str) -> Result<String, String> {
    account_validate_verify_code(code)
}

pub fn validate_login_inputs(email: &str, password: &str) -> Result<(String, String), String> {
    let email = validate_email(email)?;
    if password.is_empty() {
        return Err("请输入密码".into());
    }
    Ok((email, password.to_owned()))
}

pub fn initial_client_state(client: Client) -> ClientState {
    let automatic = matches!(client, Client::Codex | Client::ClaudeCode | Client::OpenCode);
    ClientState {
        client,
        installed: false,
        desktop_app_installed: matches!(client, Client::Codex | Client::Claude | Client::Cursor),
        configured: false,
        automatic,
        guided_setup: !automatic,
        supports_restart: client.supports_restart(),
        supports_relay_installer: client.supports_relay_installer(),
        profile_path: None,
        config_path: None,
        install_hint: client.install_hint(),
        error: None,
        version: None,
        configuration_state: "unconfigured",
        restart_state: "not_required",
        key_mask: None,
        key_validation: "unchecked".into(),
        key_verified_at: None,
        last_latency_ms: None,
        model: None,
        authentication: "unchecked".into(),
        validation_message: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientOperation {
    Apply,
    TestInference,
    Restart,
    Restore,
    ConfirmImport,
    ConfirmRestore,
}

impl ClientOperation {
    pub fn default_success_label(self) -> &'static str {
        match self {
            Self::Apply => "配置已保存",
            Self::TestInference => "连接正常",
            Self::Restart => "应用已重启",
            Self::Restore => "配置已恢复",
            Self::ConfirmImport => "已确认导入",
            Self::ConfirmRestore => "已确认恢复",
        }
    }

    pub fn in_progress_label(self) -> &'static str {
        match self {
            Self::TestInference => "正在测试",
            _ => "正在处理",
        }
    }

    pub fn error_label(self) -> &'static str {
        match self {
            Self::TestInference => "连接异常",
            _ => "操作未完成",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientNote {
    pub label: String,
    pub detail: String,
    pub error: bool,
    pub official_download: bool,
}

impl ClientNote {
    pub fn info(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            error: false,
            official_download: false,
        }
    }

    pub fn error(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            error: true,
            official_download: false,
        }
    }
}

pub fn installer_note(install: &InstallProgress) -> ClientNote {
    let failed = install.phase == "failed";
    let label = if failed {
        "下载未完成".to_string()
    } else {
        let base = match install.phase.as_str() {
            "authorizing" => "准备下载",
            "downloading" => "正在下载",
            "verifying" => "检查文件",
            "ready" => "下载完成",
            "cancelled" => "已取消",
            _ => "安装信息",
        };
        if install.phase == "downloading"
            && let Some(total) = install.total
            && total > 0
        {
            let percent = clamped_percent(install.received, total);
            format!("{base} {percent}%")
        } else {
            base.to_string()
        }
    };
    ClientNote {
        label,
        detail: install.message.clone(),
        error: failed,
        official_download: failed,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingTone {
    Promo,
    Muted,
    Active,
    Warn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceTab {
    #[default]
    Clients,
    PlanCdk,
    Diagnostics,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnboardingIntent {
    OpenAccountRegister,
    OpenAccountLogin,
    StartOidcLogin,
    OpenPlanCdk,
    AutoApplyAll,
    OpenExternal(String),
    OpenPurchase(String),
    RefreshAccount,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingButton {
    pub label: String,
    pub intent: OnboardingIntent,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingView {
    pub tone: OnboardingTone,
    pub title: String,
    pub sub: String,
    pub primary: Option<OnboardingButton>,
    pub secondary: Option<OnboardingButton>,
    pub tertiary: Option<OnboardingButton>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Connected,
    Attention,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientCardView {
    pub client: Client,
    pub display_name: &'static str,
    pub short_name: &'static str,
    pub protocol_label: &'static str,
    pub config_mode_label: &'static str,
    pub version: Option<String>,
    pub key_mask: Option<String>,
    pub model_badge: Option<&'static str>,
    pub badge_text: &'static str,
    pub badge_tone: BadgeTone,
    pub apply_label: &'static str,
    pub download_label: String,
    pub installed: bool,
    pub configured: bool,
    pub is_guided_setup: bool,
    pub supports_restart: bool,
    pub supports_relay_installer: bool,
    pub install_hint: Option<&'static str>,
    pub config_path: Option<String>,
    pub last_latency_ms: Option<u64>,
    pub can_apply: bool,
    pub can_auto_apply: bool,
    pub can_test_inference: bool,
    pub can_restart: bool,
    pub can_restore: bool,
    pub can_prepare_installer: bool,
    pub show_cancel_installer: bool,
    pub can_cancel_installer: bool,
    pub show_open_installer: bool,
    pub can_open_installer: bool,
    pub can_official_download: bool,
    pub note: Option<ClientNote>,
    pub can_show_status: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderView {
    pub account_label: String,
    pub account_tooltip: String,
    pub account_signed_in: bool,
    pub can_open_account: bool,
    pub version_label: String,
    pub can_check_update: bool,
    pub show_install_update: bool,
    pub can_install_update: bool,
    pub install_update_tooltip: Option<String>,
    pub show_cancel_update: bool,
    pub can_cancel_update: bool,
    pub can_close: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEditorMode {
    Apply,
    PrepareInstaller,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorAccountPrompt {
    pub text: &'static str,
    pub show_quick_register: bool,
    pub show_auto_apply: bool,
    pub enabled: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct KeyEditorDialog {
    pub client: Client,
    pub mode: KeyEditorMode,
    pub title: String,
    pub submit_label: String,
    pub hint: String,
    pub placeholder: String,
    pub required: bool,
    pub show_official_download: bool,
    pub key_input: String,
    pub error: String,
}

impl fmt::Debug for KeyEditorDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyEditorDialog")
            .field("client", &self.client)
            .field("mode", &self.mode)
            .field("title", &self.title)
            .field("submit_label", &self.submit_label)
            .field("hint", &self.hint)
            .field("placeholder", &self.placeholder)
            .field("required", &self.required)
            .field("show_official_download", &self.show_official_download)
            .field("key_input", &"[REDACTED]")
            .field("error", &self.error)
            .finish()
    }
}

impl KeyEditorDialog {
    pub fn can_submit(&self, busy: bool) -> bool {
        !busy && (!self.required || !self.key_input.trim().is_empty())
    }

    pub fn submitted_key(&self) -> Option<String> {
        let trimmed = self.key_input.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountPanel {
    Register,
    Verify,
    Login,
    Profile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialMeterView {
    pub text: String,
    pub percent: u8,
    pub warn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountProfileView {
    pub email: String,
    pub workspace: String,
    pub tier: String,
    pub usage_30d: String,
    pub trial_meter: Option<TrialMeterView>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AccountDialog {
    pub panel: AccountPanel,
    pub register_email: String,
    pub register_password: String,
    pub email_exists: bool,
    pub verify_email: String,
    pub verify_code: String,
    pub verify_hint: String,
    pub login_email: String,
    pub login_password: String,
    pub turnstile_message: Option<String>,
    pub turnstile_url: Option<String>,
    pub error: String,
}

impl fmt::Debug for AccountDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountDialog")
            .field("panel", &self.panel)
            .field("register_email", &self.register_email)
            .field("register_password", &"[REDACTED]")
            .field("email_exists", &self.email_exists)
            .field("verify_email", &self.verify_email)
            .field("verify_code", &"[REDACTED]")
            .field("verify_hint", &self.verify_hint)
            .field("login_email", &self.login_email)
            .field("login_password", &"[REDACTED]")
            .field("turnstile_message", &self.turnstile_message)
            .field("turnstile_url", &self.turnstile_url)
            .field("error", &self.error)
            .finish()
    }
}

impl AccountDialog {
    pub fn new(panel: AccountPanel, verify_email: String) -> Self {
        Self {
            panel,
            register_email: String::new(),
            register_password: String::new(),
            email_exists: false,
            verify_email,
            verify_code: String::new(),
            verify_hint: "未收到验证码？".into(),
            login_email: String::new(),
            login_password: String::new(),
            turnstile_message: None,
            turnstile_url: None,
            error: String::new(),
        }
    }

    pub fn show_tabs(&self) -> bool {
        !matches!(self.panel, AccountPanel::Profile | AccountPanel::Verify)
    }

    pub fn clear_secrets(&mut self) {
        self.register_password.clear();
        self.login_password.clear();
        self.verify_code.clear();
    }

    pub fn clear_notices(&mut self) {
        self.error.clear();
        self.email_exists = false;
        self.turnstile_message = None;
        self.turnstile_url = None;
    }

    pub fn switch_panel(&mut self, panel: AccountPanel) {
        if self.panel != panel {
            self.clear_secrets();
        }
        self.clear_notices();
        self.panel = panel;
    }

    pub fn switch_register_to_login(&mut self) {
        let typed = self.register_email.trim().to_owned();
        if !typed.is_empty() {
            self.login_email = typed;
        }
        self.clear_secrets();
        self.clear_notices();
        self.panel = AccountPanel::Login;
    }

    pub fn back_to_register(&mut self, pending_verify_email: &str) {
        self.verify_code.clear();
        if self.register_email.trim().is_empty() && !pending_verify_email.trim().is_empty() {
            self.register_email = pending_verify_email.trim().to_owned();
        }
        self.clear_notices();
        self.panel = AccountPanel::Register;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    Restore(Client),
    Restart(Client),
    Logout,
    InstallUpdate(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingConfirm {
    pub label: String,
    pub kind: ConfirmKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientStatusDialog {
    pub client: Option<Client>,
    pub title: String,
    pub detail: String,
    pub profile_path: Option<String>,
    pub copied: bool,
    pub show_confirm_import: bool,
    pub show_confirm_restore: bool,
    pub show_official_download: bool,
    pub confirm_action: Option<PendingConfirm>,
    pub close_label: String,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct CdkRedeemState {
    pub code_input: String,
    pub busy: bool,
    pub feedback_ok: Option<String>,
    pub feedback_err: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CursorSetupDialog {
    pub guide: CursorSetupGuide,
    pub key_mask: Option<String>,
    pub raw_key: Option<String>,
    pub copied_field: Option<&'static str>,
    pub error: String,
}

impl fmt::Debug for CursorSetupDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CursorSetupDialog")
            .field("guide", &self.guide)
            .field("key_mask", &self.key_mask)
            .field("raw_key", &self.raw_key.as_ref().map(|_| "[REDACTED]"))
            .field("copied_field", &self.copied_field)
            .field("error", &self.error)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticEntry {
    pub client: Client,
    pub ok: bool,
    pub status_label: String,
    pub latency_ms: Option<u64>,
    pub model: Option<String>,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActiveDialog {
    KeyEditor(KeyEditorDialog),
    Account(AccountDialog),
    ClientStatus(ClientStatusDialog),
    CursorSetup(CursorSetupDialog),
}

pub struct AppModel {
    pub sandbox: bool,
    pub app_version: String,
    pub status_loaded: bool,
    pub active_tab: WorkspaceTab,
    pub guest_welcome_dismissed: bool,
    pub post_login_tab: Option<WorkspaceTab>,
    pub show_claude_desktop: bool,
    pub oidc_pending: bool,
    pub oidc_error: Option<String>,
    pub cdk_redeem: CdkRedeemState,
    pub diagnostics: [Option<DiagnosticEntry>; Client::COUNT],
    pub diagnostics_running: bool,
    pub clients: [ClientState; Client::COUNT],
    pub account: AccountSummary,
    pub installs: [Option<InstallProgress>; Client::COUNT],
    pub notes: [Option<ClientNote>; Client::COUNT],
    pub busy: bool,
    pub account_loading: bool,
    pub checking_update: bool,
    pub updating: bool,
    pub update_phase: Option<String>,
    pub update_version: Option<String>,
    pub update_status: String,
    pub update_status_error: bool,
    pub global_status: String,
    pub global_status_error: bool,
    pub active_dialog: Option<ActiveDialog>,
    pub pending_verify_email: String,
    pub pending_web_login_url: String,
    pub resend_seconds: u32,
}

impl Default for AppModel {
    fn default() -> Self {
        Self {
            sandbox: false,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            status_loaded: false,
            active_tab: WorkspaceTab::Clients,
            guest_welcome_dismissed: false,
            post_login_tab: None,
            show_claude_desktop: false,
            oidc_pending: false,
            oidc_error: None,
            cdk_redeem: CdkRedeemState::default(),
            diagnostics: std::array::from_fn(|_| None),
            diagnostics_running: false,
            clients: [
                initial_client_state(Client::Codex),
                initial_client_state(Client::Claude),
                initial_client_state(Client::ClaudeCode),
                initial_client_state(Client::Cursor),
                initial_client_state(Client::OpenCode),
            ],
            account: AccountSummary::signed_out(),
            installs: std::array::from_fn(|_| None),
            notes: std::array::from_fn(|_| None),
            busy: false,
            account_loading: false,
            checking_update: false,
            updating: false,
            update_phase: None,
            update_version: None,
            update_status: String::new(),
            update_status_error: false,
            global_status: String::new(),
            global_status_error: false,
            active_dialog: None,
            pending_verify_email: String::new(),
            pending_web_login_url: ACCOUNTS_URL.to_string(),
            resend_seconds: 0,
        }
    }
}

fn non_empty_opt(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn first_non_empty(candidates: &[&str], fallback: &str) -> String {
    candidates
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn cooldown_seconds(raw: u64) -> u32 {
    if raw == 0 {
        60
    } else {
        raw.min(u32::MAX as u64) as u32
    }
}

fn clamped_percent(done: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((done as u128 * 100) / (total as u128)).min(100) as u8
}

impl AppModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn client_state(&self, client: Client) -> &ClientState {
        &self.clients[client_index(client)]
    }

    pub fn client_state_mut(&mut self, client: Client) -> &mut ClientState {
        &mut self.clients[client_index(client)]
    }

    pub fn console_url(&self) -> String {
        first_non_empty(&[&self.account.console_url], CONSOLE_URL)
    }

    pub fn redeem_url(&self) -> String {
        first_non_empty(&[&self.account.redeem_url], REDEEM_URL)
    }

    pub fn cdk_purchase_url(&self) -> Option<&str> {
        self.account
            .cdk_purchase_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn any_client_configured(&self) -> bool {
        self.clients.iter().any(|c| {
            c.configured
                || non_empty_opt(c.key_mask.as_deref()).is_some()
                || non_empty_opt(c.profile_path.as_deref()).is_some()
        })
    }

    /// Mode A First-Run / Guest Welcome Stage: shown only when signed out, nothing configured yet,
    /// and the user has not dismissed into guest manual-key mode.
    pub fn show_welcome_stage(&self) -> bool {
        !self.account.signed_in && !self.any_client_configured() && !self.guest_welcome_dismissed
    }

    pub fn dismiss_welcome_as_guest(&mut self) {
        self.guest_welcome_dismissed = true;
        self.active_tab = WorkspaceTab::Clients;
    }

    pub fn should_show_claude_desktop_card(&self) -> bool {
        let claude = self.client_state(Client::Claude);
        self.show_claude_desktop
            || claude.installed
            || claude.configured
            || claude.key_mask.is_some()
            || claude.profile_path.is_some()
    }

    pub fn validate_cdk_input(&self) -> Result<String, String> {
        validate_cdk_code(&self.cdk_redeem.code_input)
    }

    pub fn begin_oidc_login(&mut self) {
        self.oidc_pending = true;
        self.oidc_error = None;
    }

    pub fn cancel_oidc_login(&mut self) {
        self.oidc_pending = false;
    }

    pub fn apply_oidc_login_success(&mut self, summary: AccountSummary) {
        self.oidc_pending = false;
        self.oidc_error = None;
        self.apply_account_summary(summary);
        if let Some(target_tab) = self.post_login_tab.take() {
            self.active_tab = target_tab;
        }
        if matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
            self.set_dialog(None);
        }
    }

    pub fn apply_oidc_login_error(&mut self, error: impl Into<String>) {
        self.oidc_pending = false;
        self.oidc_error = Some(error.into());
    }

    pub fn begin_cdk_redeem(&mut self) {
        self.cdk_redeem.busy = true;
        self.cdk_redeem.feedback_ok = None;
        self.cdk_redeem.feedback_err = None;
    }

    pub fn apply_cdk_redeem_success(&mut self, outcome: RedeemOutcome) {
        self.cdk_redeem.busy = false;
        self.cdk_redeem.code_input.clear();
        self.cdk_redeem.feedback_err = None;
        self.cdk_redeem.feedback_ok = Some(outcome.message);
        self.apply_account_summary(outcome.summary);
    }

    pub fn apply_cdk_redeem_error(&mut self, error: impl Into<String>) {
        self.cdk_redeem.busy = false;
        self.cdk_redeem.feedback_ok = None;
        self.cdk_redeem.feedback_err = Some(error.into());
    }

    pub fn begin_all_diagnostics(&mut self) {
        self.diagnostics_running = true;
        self.busy = true;
        self.diagnostics = std::array::from_fn(|_| None);
    }

    pub fn record_diagnostic_result(&mut self, client: Client, result: Result<Action, String>) {
        let entry = match result {
            Ok(action) => DiagnosticEntry {
                client,
                ok: true,
                status_label: "连接正常".into(),
                latency_ms: action.latency_ms,
                model: action.model,
                detail: action.message,
            },
            Err(error) => DiagnosticEntry {
                client,
                ok: false,
                status_label: "连接异常".into(),
                latency_ms: None,
                model: None,
                detail: error,
            },
        };
        self.diagnostics[client_index(client)] = Some(entry);
    }

    pub fn finish_all_diagnostics(&mut self, status: Option<Status>) {
        self.diagnostics_running = false;
        self.busy = false;
        if let Some(status) = status {
            self.apply_status(status);
        }
    }

    pub fn open_cursor_setup_dialog(&mut self, raw_key: Option<String>) {
        let mask = self.client_state(Client::Cursor).key_mask.clone();
        self.set_dialog(Some(ActiveDialog::CursorSetup(CursorSetupDialog {
            guide: default_cursor_setup_guide(),
            key_mask: mask,
            raw_key,
            copied_field: None,
            error: String::new(),
        })));
    }

    pub fn profile_upgrade_url(&self) -> String {
        let s = &self.account;
        if s.trial_exhausted || s.workspace_mode == "setup_required" {
            first_non_empty(&[&s.bind_provider_url, &s.upgrade_url], BIND_PROVIDER_URL)
        } else {
            first_non_empty(&[&s.upgrade_url, &s.bind_provider_url], UPGRADE_URL)
        }
    }

    pub fn should_prompt_key_for_installer(&self, client: Client) -> bool {
        let info = self.client_state(client);
        non_empty_opt(info.key_mask.as_deref()).is_none() && !self.account.signed_in
    }

    pub fn resend_button_label(&self) -> String {
        if self.resend_seconds > 0 {
            format!("{}s 后重发", self.resend_seconds)
        } else {
            "重新发送验证码".into()
        }
    }

    pub fn can_resend_code(&self) -> bool {
        !self.busy
            && !self.account_loading
            && self.resend_seconds == 0
            && !self.pending_verify_email.trim().is_empty()
    }

    pub fn editor_account_prompt(&self) -> EditorAccountPrompt {
        let signed_in = self.account.signed_in;
        EditorAccountPrompt {
            text: if signed_in {
                "当前已登录账号，可直接"
            } else {
                "没有 API Key？"
            },
            show_quick_register: !signed_in,
            show_auto_apply: signed_in,
            enabled: !self.busy && !self.account_loading,
        }
    }

    pub fn account_profile_view(&self) -> AccountProfileView {
        let s = &self.account;
        let email = non_empty_opt(s.email.as_deref()).unwrap_or("—").to_owned();
        let workspace = non_empty_opt(s.tenant_name.as_deref())
            .unwrap_or(if s.degraded {
                "基础模式"
            } else {
                "默认工作区"
            })
            .to_owned();
        let tier = if s.degraded {
            "基础模式".into()
        } else {
            format_tier(s.tier.as_deref())
        };
        let usage_30d = if s.degraded {
            "基础模式暂不展示".into()
        } else if s.requests_30d > 0 {
            format!(
                "{} 次 · 省 {} Token",
                format_number(s.requests_30d),
                format_number(s.saved_tokens_30d)
            )
        } else {
            "近 30 天暂无调用".into()
        };
        let show_trial = !s.degraded
            && (s.trial_provisioned || s.workspace_mode == "trial")
            && s.trial_total_tokens > 0;
        let trial_meter = show_trial.then(|| {
            let ratio = s.trial_remaining_tokens as f64 / s.trial_total_tokens as f64;
            let percent = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
            TrialMeterView {
                text: format!(
                    "{} / {} Token",
                    format_number(s.trial_remaining_tokens),
                    format_number(s.trial_total_tokens)
                ),
                percent,
                warn: s.trial_exhausted,
            }
        });
        AccountProfileView {
            email,
            workspace,
            tier,
            usage_30d,
            trial_meter,
        }
    }

    pub fn resolve_onboarding(&self) -> OnboardingView {
        let s = &self.account;
        let any_configured = self.clients.iter().any(|c| {
            c.configured
                || non_empty_opt(c.key_mask.as_deref()).is_some()
                || non_empty_opt(c.profile_path.as_deref()).is_some()
        });
        let has_unconfigured_installed = self.clients.iter().any(|c| c.installed && !c.configured);
        let enabled = !self.busy && !self.account_loading;
        let btn = |label: &str, intent: OnboardingIntent| OnboardingButton {
            label: label.to_owned(),
            intent,
            enabled,
        };

        if !s.signed_in {
            if !any_configured {
                return OnboardingView {
                    tone: OnboardingTone::Promo,
                    title: "登录即可兑换体验卡并一键配置".into(),
                    sub: "1 分钟接通 Codex、Claude Code 与 Cursor".into(),
                    primary: Some(btn("邮箱注册", OnboardingIntent::OpenAccountRegister)),
                    secondary: Some(btn("登录", OnboardingIntent::OpenAccountLogin)),
                    tertiary: None,
                };
            }
            return OnboardingView {
                tone: OnboardingTone::Muted,
                title: "已使用本地 API Key 运行".into(),
                sub: "登录 Korvexor 账号可兑换 CDK、一键配置并查看省量".into(),
                primary: Some(btn("登录 / 注册", OnboardingIntent::OpenAccountLogin)),
                secondary: None,
                tertiary: None,
            };
        }

        let console_url = first_non_empty(&[&s.console_url], CONSOLE_URL);
        let upgrade_url = first_non_empty(&[&s.upgrade_url], UPGRADE_URL);
        let bind_or_upgrade_url =
            first_non_empty(&[&s.bind_provider_url, &s.upgrade_url], BIND_PROVIDER_URL);

        if !s.degraded && s.workspace_mode == "trial" && !s.trial_exhausted {
            let title = format!(
                "体验卡 · 剩余 {} / {} Token",
                format_number(s.trial_remaining_tokens),
                format_number(s.trial_total_tokens)
            );
            let sub = if s.requests_30d > 0 && s.saved_tokens_30d > 0 {
                format!(
                    "近 30 天 {} 次调用 · 已省 {}%",
                    format_number(s.requests_30d),
                    format_percent(s.saved_pct_30d)
                )
            } else {
                "无需绑自有 Key，直接一键配置即可开始使用".into()
            };
            if has_unconfigured_installed {
                return OnboardingView {
                    tone: OnboardingTone::Active,
                    title,
                    sub,
                    primary: Some(btn("一键配置", OnboardingIntent::AutoApplyAll)),
                    secondary: Some(btn("控制台 ↗", OnboardingIntent::OpenExternal(console_url))),
                    tertiary: Some(btn("升级", OnboardingIntent::OpenExternal(upgrade_url))),
                };
            }
            return OnboardingView {
                tone: OnboardingTone::Active,
                title,
                sub,
                primary: Some(btn("控制台 ↗", OnboardingIntent::OpenExternal(console_url))),
                secondary: Some(btn("升级", OnboardingIntent::OpenExternal(upgrade_url))),
                tertiary: Some(btn("刷新", OnboardingIntent::RefreshAccount)),
            };
        }

        let needs_setup = !s.degraded
            && (s.workspace_mode == "setup_required"
                || (s.trial_exhausted && s.workspace_mode != "byok"));
        if needs_setup {
            return OnboardingView {
                tone: OnboardingTone::Warn,
                title: if s.trial_exhausted {
                    "体验额度已用完".into()
                } else {
                    "工作区尚未启用额度".into()
                },
                sub: "兑换体验卡/月卡 CDK 继续使用，或绑定自有模型 Key".into(),
                primary: Some(btn(
                    "升级 / 绑自有 Key ↗",
                    OnboardingIntent::OpenExternal(bind_or_upgrade_url),
                )),
                secondary: Some(btn("刷新", OnboardingIntent::RefreshAccount)),
                tertiary: None,
            };
        }

        let title = if s.degraded {
            format!(
                "已登录 · {}",
                non_empty_opt(s.email.as_deref())
                    .or_else(|| non_empty_opt(s.tenant_name.as_deref()))
                    .unwrap_or("基础模式")
            )
        } else {
            format!(
                "{} · {}",
                format_tier(s.tier.as_deref()),
                non_empty_opt(s.tenant_name.as_deref())
                    .or_else(|| non_empty_opt(s.email.as_deref()))
                    .unwrap_or("默认工作区")
            )
        };
        let sub = if s.degraded {
            "基础模式（支持自动生成 Key 与一键配置）".into()
        } else if s.requests_30d > 0 {
            format!(
                "近 30 天 {} 次调用 · 已省 {} Token",
                format_number(s.requests_30d),
                format_number(s.saved_tokens_30d)
            )
        } else {
            "工作区已就绪，可随时前往控制台管理模型与用量".into()
        };
        if has_unconfigured_installed {
            OnboardingView {
                tone: OnboardingTone::Active,
                title,
                sub,
                primary: Some(btn("一键配置", OnboardingIntent::AutoApplyAll)),
                secondary: Some(btn("控制台 ↗", OnboardingIntent::OpenExternal(console_url))),
                tertiary: Some(btn("刷新", OnboardingIntent::RefreshAccount)),
            }
        } else {
            OnboardingView {
                tone: OnboardingTone::Active,
                title,
                sub,
                primary: Some(btn("控制台 ↗", OnboardingIntent::OpenExternal(console_url))),
                secondary: Some(btn("刷新", OnboardingIntent::RefreshAccount)),
                tertiary: None,
            }
        }
    }

    pub fn card_note(&self, client: Client) -> Option<ClientNote> {
        let idx = client_index(client);
        let info = &self.clients[idx];
        if info.configuration_state == "import_pending" {
            let detail = if matches!(client, Client::Cursor) {
                "请在 Cursor Settings → Models 添加 korvexor/auto，并填入 Base URL（含 /v1）与 API Key，完成后点击确认。"
            } else {
                "在 Claude Desktop 的第三方推理设置中导入配置文件，然后重新打开应用。"
            };
            return Some(ClientNote::info(
                if matches!(client, Client::Cursor) {
                    "配置引导"
                } else {
                    "导入配置"
                },
                detail,
            ));
        }
        if info.configuration_state == "restore_confirmation" {
            let detail = if matches!(client, Client::Cursor) {
                "在 Cursor Settings → Models 关闭 Override OpenAI Base URL，然后确认恢复以清理已保存的 Key。"
            } else {
                "在 Claude Desktop 切回原配置并重新打开，然后确认恢复。"
            };
            return Some(ClientNote::info("确认恢复", detail));
        }
        if let Some(note) = &self.notes[idx] {
            return Some(note.clone());
        }
        if let Some(install) = &self.installs[idx] {
            return Some(installer_note(install));
        }
        if let Some(err) = non_empty_opt(info.error.as_deref()) {
            return Some(ClientNote::error("需要检查", err));
        }
        None
    }

    pub fn client_card_view(&self, client: Client) -> ClientCardView {
        let idx = client_index(client);
        let info = &self.clients[idx];
        let has_key_mask = non_empty_opt(info.key_mask.as_deref()).is_some();
        let has_profile = non_empty_opt(info.profile_path.as_deref()).is_some();
        let has_error = non_empty_opt(info.error.as_deref()).is_some();

        let (badge_text, badge_tone) = if !self.status_loaded {
            ("正在检测", BadgeTone::Neutral)
        } else {
            let text = match info.configuration_state {
                "configuration_pending" => "配置待完成",
                "import_pending" => "等待导入",
                "restore_confirmation" => "等待确认恢复",
                "restore_pending" => "恢复待完成",
                "conflict" => "配置冲突",
                _ if info.restart_state == "pending" => "待重启",
                _ if has_error => "配置需检查",
                _ if info.configured => "已配置",
                _ if has_profile => "等待导入",
                _ if info.installed => "未配置",
                _ => "未安装",
            };
            let tone = if text == "已配置" {
                BadgeTone::Connected
            } else if has_error || info.restart_state == "pending" {
                BadgeTone::Attention
            } else {
                BadgeTone::Neutral
            };
            (text, tone)
        };

        let model_badge = (info.configured
            && matches!(
                info.model.as_deref(),
                Some("korvexor/auto" | "korvexor/claude-auto")
            ))
        .then_some("Auto");
        let apply_label = if matches!(client, Client::Cursor) {
            if has_key_mask { "配置引导" } else { "配置 Cursor" }
        } else if has_key_mask {
            "修改配置"
        } else {
            "配置网关"
        };
        let download_label = format!("下载 {}", client_short_name(client));

        let install = self.installs[idx].as_ref();
        let active_cancel =
            install.is_some_and(|i| matches!(i.phase.as_str(), "authorizing" | "downloading"));
        let show_open_installer = install.is_some_and(|i| i.phase == "ready");
        let note = self.card_note(client);
        let can_show_status = !self.busy
            && note
                .as_ref()
                .is_some_and(|n| !n.detail.trim().is_empty());
        let can_configure_without_install = matches!(client, Client::ClaudeCode | Client::OpenCode);

        ClientCardView {
            client,
            display_name: client_display_name(client),
            short_name: client_short_name(client),
            protocol_label: client_protocol_label(client),
            config_mode_label: client_config_mode_label(info.automatic),
            version: info.version.clone(),
            key_mask: info.key_mask.clone(),
            model_badge,
            badge_text,
            badge_tone,
            apply_label,
            download_label,
            installed: info.installed,
            configured: info.configured,
            is_guided_setup: info.guided_setup,
            supports_restart: info.supports_restart,
            supports_relay_installer: info.supports_relay_installer,
            install_hint: info.install_hint,
            config_path: info.config_path.clone(),
            last_latency_ms: info.last_latency_ms,
            can_apply: !self.busy && (info.installed || can_configure_without_install),
            can_auto_apply: !self.busy
                && !self.account_loading
                && self.account.signed_in
                && (info.installed || can_configure_without_install),
            can_test_inference: !self.busy && has_key_mask,
            can_restart: !self.busy && info.installed && info.supports_restart,
            can_restore: !self.busy && (info.configured || has_profile || has_error || has_key_mask),
            can_prepare_installer: !self.busy && !self.sandbox && info.supports_relay_installer,
            show_cancel_installer: active_cancel,
            can_cancel_installer: active_cancel,
            show_open_installer,
            can_open_installer: !self.busy && show_open_installer,
            can_official_download: !self.busy,
            note,
            can_show_status,
        }
    }

    pub fn header_view(&self) -> HeaderView {
        let (account_label, account_tooltip) = if self.account.signed_in {
            let label = non_empty_opt(self.account.email.as_deref())
                .or_else(|| non_empty_opt(self.account.tenant_name.as_deref()))
                .unwrap_or("已登录")
                .to_owned();
            let tooltip = match non_empty_opt(self.account.email.as_deref()) {
                Some(email) => format!("{email} · 账号管理"),
                None => "账号管理".into(),
            };
            (label, tooltip)
        } else {
            ("登录 / 注册".into(), "登录或注册 Korvexor 账号".into())
        };
        let version_label = if self.app_version.is_empty() {
            String::new()
        } else {
            format!("v{}", self.app_version)
        };
        let show_install_update = self.update_version.is_some() && !self.updating;
        let show_cancel_update =
            self.updating && self.update_phase.as_deref() == Some("downloading");
        HeaderView {
            account_label,
            account_tooltip,
            account_signed_in: self.account.signed_in,
            can_open_account: !self.busy,
            version_label,
            can_check_update: !self.busy && !self.checking_update && !self.app_version.is_empty(),
            show_install_update,
            can_install_update: show_install_update && !self.busy && !self.checking_update,
            install_update_tooltip: self
                .update_version
                .as_ref()
                .map(|version| format!("更新到 v{version}")),
            show_cancel_update,
            can_cancel_update: show_cancel_update,
            can_close: !self.busy,
        }
    }

    pub fn apply_status(&mut self, status: Status) {
        self.sandbox = status.sandbox;
        for state in status.clients {
            let idx = client_index(state.client);
            self.clients[idx] = state;
        }
        self.status_loaded = true;
        self.global_status.clear();
        self.global_status_error = false;
    }

    pub fn apply_status_error(&mut self, error: impl AsRef<str>) {
        self.global_status = format!("状态回读失败 · {}", error.as_ref());
        self.global_status_error = true;
    }

    pub fn begin_client_operation(&mut self, client: Client, operation: ClientOperation) {
        let idx = client_index(client);
        self.busy = true;
        self.notes[idx] = Some(ClientNote::info(operation.in_progress_label(), ""));
        if let Some(ActiveDialog::KeyEditor(editor)) = &mut self.active_dialog
            && editor.client == client
        {
            editor.error.clear();
        }
    }

    pub fn apply_client_error(
        &mut self,
        client: Client,
        operation: ClientOperation,
        error: impl Into<String>,
    ) {
        let message = error.into();
        let idx = client_index(client);
        self.busy = false;
        self.notes[idx] = Some(ClientNote::error(operation.error_label(), &message));
        if let Some(ActiveDialog::KeyEditor(editor)) = &mut self.active_dialog
            && editor.client == client
        {
            editor.error = message;
        }
    }

    pub fn apply_client_action(
        &mut self,
        client: Client,
        operation: ClientOperation,
        action: Action,
    ) {
        let idx = client_index(client);
        let is_error = matches!(action.state, "rejected" | "model_unavailable" | "error");
        let label = if is_error {
            operation.error_label()
        } else {
            match action.state {
                "restored" => "配置已恢复",
                "import" => "导入配置",
                "restore_confirmation" => "确认恢复",
                "restart_pending" => "待重启",
                _ => operation.default_success_label(),
            }
        };
        let detail = if is_error
            || matches!(
                action.state,
                "restart_pending" | "import" | "restore_confirmation"
            ) {
            action.message.clone()
        } else {
            String::new()
        };
        self.notes[idx] = Some(ClientNote {
            label: label.to_owned(),
            detail,
            error: is_error,
            official_download: false,
        });
        match action.state {
            "restart_pending" => {
                self.clients[idx].restart_state = "pending";
            }
            "restarted" => {
                self.clients[idx].restart_state = "completed";
            }
            "configured" => {
                self.clients[idx].configuration_state = "configured";
                self.clients[idx].configured = true;
                self.clients[idx].restart_state = "completed";
                self.clients[idx].error = None;
            }
            "restored" => {
                self.clients[idx].configuration_state = "unconfigured";
                self.clients[idx].configured = false;
                self.clients[idx].profile_path = None;
                self.clients[idx].error = None;
                self.clients[idx].restart_state = "completed";
            }
            _ => {}
        }
        if action.state == "cursor_setup" {
            self.clients[idx].configuration_state = "import_pending";
            self.open_cursor_setup_dialog(None);
        } else if action.state == "import" {
            self.clients[idx].configuration_state = "import_pending";
            if action.profile_path.is_some() {
                self.clients[idx].profile_path = action.profile_path;
            }
            self.open_client_status(client);
        } else if action.state == "restore_confirmation" {
            self.clients[idx].configuration_state = "restore_confirmation";
            self.open_client_status(client);
        } else if !is_error {
            let should_close = match &self.active_dialog {
                Some(ActiveDialog::KeyEditor(editor)) => editor.client == client,
                Some(ActiveDialog::ClientStatus(dialog)) => dialog.client == Some(client),
                Some(ActiveDialog::CursorSetup(_)) => client == Client::Cursor,
                _ => false,
            };
            if should_close {
                self.set_dialog(None);
            }
        }
        if !is_error {
            self.global_status.clear();
            self.global_status_error = false;
        }
    }

    pub fn apply_auto_apply_outcome(&mut self, outcome: AutoApplyOutcome) {
        self.apply_account_summary(outcome.summary);
        let mut import_client = None;
        let mut first_error: Option<(Client, String)> = None;
        for item in outcome.applied {
            let idx = client_index(item.client);
            match item.state.as_str() {
                "error" => {
                    let msg = if item.message.trim().is_empty() {
                        "自动配置失败".to_owned()
                    } else {
                        item.message
                    };
                    self.notes[idx] = Some(ClientNote::error("操作未完成", &msg));
                    if first_error.is_none() {
                        first_error = Some((item.client, msg));
                    }
                }
                "restart_pending" => {
                    self.notes[idx] = Some(ClientNote::info("待重启", item.message));
                    self.clients[idx].restart_state = "pending";
                }
                "cursor_setup" => {
                    self.notes[idx] = Some(ClientNote::info("配置引导", item.message));
                    self.clients[idx].configuration_state = "import_pending";
                }
                "import" => {
                    self.notes[idx] = Some(ClientNote::info("导入配置", item.message));
                    self.clients[idx].configuration_state = "import_pending";
                    if item.profile_path.is_some() {
                        self.clients[idx].profile_path = item.profile_path;
                    }
                    if import_client.is_none() {
                        import_client = Some(item.client);
                    }
                }
                state => {
                    self.notes[idx] = Some(ClientNote::info("配置已保存", ""));
                    if state == "restarted" {
                        self.clients[idx].restart_state = "completed";
                    }
                }
            }
        }
        if matches!(self.active_dialog, Some(ActiveDialog::KeyEditor(_))) {
            self.set_dialog(None);
        }
        if let Some(client) = import_client {
            self.open_client_status(client);
        } else if let Some((client, item_msg)) = first_error {
            let detail = if outcome.message.trim().is_empty() {
                item_msg
            } else {
                outcome.message
            };
            self.open_notice_dialog(Some(client), ClientNote::error("部分客户端未完成", detail));
        }
    }

    pub fn apply_account_summary(&mut self, summary: AccountSummary) {
        self.account = summary;
        self.resend_seconds = 0;
        if self.account.signed_in {
            self.pending_verify_email.clear();
        }
        if let Some(ActiveDialog::Account(dialog)) = &mut self.active_dialog {
            if self.account.signed_in {
                dialog.panel = AccountPanel::Profile;
                dialog.clear_secrets();
                dialog.clear_notices();
            } else if dialog.panel == AccountPanel::Profile {
                dialog.panel = AccountPanel::Login;
                dialog.clear_secrets();
                dialog.clear_notices();
            }
        }
    }

    pub fn apply_account_error(&mut self, error: impl Into<String>) {
        let message = error.into();
        self.account_loading = false;
        if let Some(ActiveDialog::Account(dialog)) = &mut self.active_dialog {
            dialog.clear_notices();
            dialog.error = message;
        } else {
            self.global_status = message;
            self.global_status_error = true;
        }
    }

    pub fn apply_logout_success(&mut self, summary: AccountSummary) {
        self.account_loading = false;
        self.account = summary;
        self.resend_seconds = 0;
        self.pending_verify_email.clear();
        if matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
            self.set_dialog(None);
        }
        self.global_status = "已退出登录".into();
        self.global_status_error = false;
    }

    pub fn apply_register_response(&mut self, email: String, response: RegisterResponse) {
        match response.status.as_str() {
            "verify_required" | "verification_required" => {
                let target_email = if response.email.trim().is_empty() {
                    email.trim().to_owned()
                } else {
                    response.email.trim().to_owned()
                };
                self.pending_verify_email = target_email.clone();
                self.resend_seconds = cooldown_seconds(response.retry_after_seconds);
                let hint = if response.message.trim().is_empty() {
                    "未收到验证码？".to_owned()
                } else {
                    response.message
                };
                let dialog = self.ensure_account_dialog(AccountPanel::Verify);
                dialog.clear_secrets();
                dialog.clear_notices();
                dialog.verify_email = target_email;
                dialog.verify_hint = hint;
                dialog.panel = AccountPanel::Verify;
            }
            "email_exists" => {
                let msg = if response.message.trim().is_empty() {
                    "该邮箱已注册，请直接登录".to_owned()
                } else {
                    response.message
                };
                let dialog = self.ensure_account_dialog(AccountPanel::Register);
                dialog.clear_notices();
                dialog.email_exists = true;
                dialog.error = msg;
            }
            "signed_in" | "verified_immediately" => {
                self.resend_seconds = 0;
                self.pending_verify_email.clear();
                if let Some(summary) = response.summary {
                    self.account = summary;
                } else {
                    let target_email = if response.email.trim().is_empty() {
                        email.trim().to_owned()
                    } else {
                        response.email.trim().to_owned()
                    };
                    self.account = AccountSummary::basic_fallback(&target_email);
                }
                if matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
                    self.set_dialog(None);
                }
            }
            _ => {
                let msg = if response.message.trim().is_empty() {
                    "注册失败".to_owned()
                } else {
                    response.message
                };
                let dialog = self.ensure_account_dialog(AccountPanel::Register);
                dialog.clear_notices();
                dialog.error = msg;
            }
        }
    }

    pub fn apply_verify_success(&mut self, summary: AccountSummary) {
        self.account = summary;
        self.resend_seconds = 0;
        self.pending_verify_email.clear();
        if matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
            self.set_dialog(None);
        }
    }

    pub fn account_back_to_register(&mut self) {
        if self.account_loading || self.busy {
            return;
        }
        self.resend_seconds = 0;
        let pending = self.pending_verify_email.clone();
        if let Some(ActiveDialog::Account(dialog)) = &mut self.active_dialog {
            dialog.back_to_register(&pending);
        }
    }

    pub fn apply_login_response(&mut self, response: LoginResponse) {
        let dialog_login_email = match &self.active_dialog {
            Some(ActiveDialog::Account(dialog)) => dialog.login_email.trim().to_owned(),
            _ => String::new(),
        };
        match response.status.as_str() {
            "signed_in" => {
                self.resend_seconds = 0;
                self.pending_verify_email.clear();
                if let Some(summary) = response.summary {
                    self.account = summary;
                } else {
                    let fallback_email = if !response.email.trim().is_empty() {
                        response.email.trim()
                    } else {
                        dialog_login_email.as_str()
                    };
                    self.account = AccountSummary::basic_fallback(fallback_email);
                }
                if matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
                    self.set_dialog(None);
                }
            }
            "turnstile_required" => {
                let url = non_empty_opt(response.web_login_url.as_deref())
                    .unwrap_or(ACCOUNTS_URL)
                    .to_owned();
                let msg = if response.message.trim().is_empty() {
                    "当前需要安全人机验证，请在浏览器完成登录。".to_owned()
                } else {
                    response.message
                };
                self.pending_web_login_url = url.clone();
                let dialog = self.ensure_account_dialog(AccountPanel::Login);
                dialog.clear_secrets();
                dialog.clear_notices();
                dialog.turnstile_message = Some(msg);
                dialog.turnstile_url = Some(url);
                dialog.panel = AccountPanel::Login;
            }
            "verify_required" | "verification_required" | "unverified" => {
                let target_email = if !response.email.trim().is_empty() {
                    response.email.trim().to_owned()
                } else if !dialog_login_email.is_empty() {
                    dialog_login_email
                } else {
                    self.pending_verify_email.trim().to_owned()
                };
                if !target_email.is_empty() {
                    self.pending_verify_email = target_email.clone();
                }
                self.resend_seconds = cooldown_seconds(response.retry_after_seconds.unwrap_or(60));
                let hint = if response.message.trim().is_empty() {
                    "请先完成邮箱验证".to_owned()
                } else {
                    response.message
                };
                let dialog = self.ensure_account_dialog(AccountPanel::Verify);
                dialog.clear_secrets();
                dialog.clear_notices();
                dialog.verify_email = target_email;
                dialog.verify_hint = hint;
                dialog.panel = AccountPanel::Verify;
            }
            _ => {
                let msg = if response.message.trim().is_empty() {
                    "登录失败".to_owned()
                } else {
                    response.message
                };
                let dialog = self.ensure_account_dialog(AccountPanel::Login);
                dialog.clear_notices();
                dialog.error = msg;
            }
        }
    }

    pub fn apply_resend_response(&mut self, response: ResendResponse) {
        self.resend_seconds = cooldown_seconds(response.retry_after_seconds);
        let email = response.email.trim().to_owned();
        if !email.is_empty() {
            self.pending_verify_email = email;
        }
        if let Some(ActiveDialog::Account(dialog)) = &mut self.active_dialog {
            dialog.error.clear();
            if !self.pending_verify_email.is_empty() {
                dialog.verify_email = self.pending_verify_email.clone();
            }
            if !response.message.trim().is_empty() {
                dialog.verify_hint = response.message;
            }
        }
    }

    pub fn tick_resend_countdown(&mut self) {
        if self.resend_seconds > 0 {
            self.resend_seconds -= 1;
        }
    }

    pub fn apply_installer_progress(&mut self, client: Client, progress: Option<InstallProgress>) {
        let idx = client_index(client);
        if progress.is_some() {
            self.notes[idx] = None;
        }
        self.installs[idx] = progress;
    }

    pub fn hydrate_saved_installer(&mut self, client: Client, progress: Option<InstallProgress>) {
        if self.sandbox {
            return;
        }
        let idx = client_index(client);
        if self.installs[idx].is_some() {
            return;
        }
        if let Some(p) = progress
            && p.phase == "ready"
        {
            self.installs[idx] = Some(p);
        }
    }

    pub fn begin_update_check(&mut self, manual: bool) {
        self.checking_update = true;
        if manual {
            self.update_status = "正在检查更新…".into();
            self.update_status_error = false;
        }
    }

    pub fn apply_update_status(&mut self, status: UpdateStatus, manual: bool) {
        self.checking_update = false;
        let version = status.version.trim();
        if status.state == "available" && !version.is_empty() {
            self.update_version = Some(version.to_owned());
            if manual {
                self.update_status.clear();
                self.update_status_error = false;
            }
        } else {
            self.update_version = None;
            if manual {
                self.update_status = status.message;
                self.update_status_error = false;
            }
        }
    }

    pub fn apply_update_check_error(&mut self, error: impl Into<String>, manual: bool) {
        self.checking_update = false;
        if manual {
            self.update_status = error.into();
            self.update_status_error = true;
        }
    }

    pub fn begin_update_install(&mut self) {
        self.busy = true;
        self.updating = true;
        self.update_phase = Some("downloading".into());
        self.update_status = "正在下载更新…".into();
        self.update_status_error = false;
    }

    pub fn apply_update_progress(&mut self, progress: UpdateProgress) {
        self.updating = true;
        self.update_status_error = false;
        if progress.phase == "installing" {
            self.update_phase = Some("installing".into());
            self.update_status = "正在安装更新…".into();
        } else {
            self.update_phase = Some("downloading".into());
            if let Some(total) = progress.total
                && total > 0
            {
                let percent = clamped_percent(progress.downloaded, total);
                self.update_status = format!("正在下载更新… {percent}%");
            } else {
                self.update_status = "正在下载更新…".into();
            }
        }
    }

    /// Completes an in-flight self-update. Returns `true` when the remote update version changed
    /// and the caller should trigger an automatic background update recheck.
    pub fn finish_update_install(&mut self, result: Result<(), String>) -> bool {
        self.busy = false;
        self.updating = false;
        self.update_phase = None;
        match result {
            Ok(()) => {
                self.update_version = None;
                self.update_status_error = false;
                false
            }
            Err(message) => {
                if message.contains("下载已取消") {
                    self.update_status = "已取消更新。".into();
                    self.update_status_error = false;
                    false
                } else {
                    let recheck = message.contains("可用版本已变化");
                    if recheck {
                        self.update_version = None;
                    }
                    self.update_status = message;
                    self.update_status_error = true;
                    recheck
                }
            }
        }
    }

    pub fn open_key_editor(&mut self, client: Client, mode: KeyEditorMode) {
        let info = self.client_state(client);
        let has_saved_key = non_empty_opt(info.key_mask.as_deref()).is_some();
        let is_download = mode == KeyEditorMode::PrepareInstaller;
        let short = client_short_name(client);
        let title = if is_download {
            format!("下载 {short}")
        } else {
            format!(
                "{short} · {}",
                if has_saved_key {
                    "修改配置"
                } else {
                    "配置网关"
                }
            )
        };
        let submit_label = if is_download {
            "开始下载"
        } else if info.automatic && info.supports_restart {
            "保存并重启"
        } else if info.automatic {
            "保存配置"
        } else if matches!(client, Client::Cursor) {
            "保存并查看引导"
        } else {
            "生成配置"
        }
        .to_owned();
        let hint = if !is_download && info.automatic && info.supports_restart && !self.sandbox {
            "保存后会重启客户端，请先保存工作。".to_owned()
        } else {
            String::new()
        };
        let placeholder = if has_saved_key {
            "留空使用已保存的 Key".to_owned()
        } else {
            String::new()
        };
        self.set_dialog(Some(ActiveDialog::KeyEditor(KeyEditorDialog {
            client,
            mode,
            title,
            submit_label,
            hint,
            placeholder,
            required: !has_saved_key,
            show_official_download: is_download,
            key_input: String::new(),
            error: String::new(),
        })));
    }

    pub fn open_account_dialog(&mut self, panel: AccountPanel) {
        let effective = if self.account.signed_in {
            AccountPanel::Profile
        } else {
            panel
        };
        self.set_dialog(Some(ActiveDialog::Account(AccountDialog::new(
            effective,
            self.pending_verify_email.clone(),
        ))));
    }

    pub fn open_client_status(&mut self, client: Client) {
        let Some(note) = self.card_note(client) else {
            return;
        };
        self.open_notice_dialog(Some(client), note);
    }

    pub fn open_notice_dialog(&mut self, client: Option<Client>, note: ClientNote) {
        if note.detail.trim().is_empty() {
            return;
        }
        let info = client.map(|c| self.client_state(c));
        let importer = !note.official_download
            && info.is_some_and(|i| {
                i.configuration_state == "import_pending"
                    && non_empty_opt(i.profile_path.as_deref()).is_some()
            });
        let profile_path = if importer {
            info.and_then(|i| i.profile_path.clone())
        } else {
            None
        };
        let show_confirm_restore = !note.official_download
            && info.is_some_and(|i| i.configuration_state == "restore_confirmation");
        self.set_dialog(Some(ActiveDialog::ClientStatus(ClientStatusDialog {
            client,
            title: note.label,
            detail: note.detail,
            profile_path,
            copied: false,
            show_confirm_import: importer,
            show_confirm_restore,
            show_official_download: note.official_download,
            confirm_action: None,
            close_label: "关闭".into(),
        })));
    }

    pub fn open_confirm_dialog(
        &mut self,
        label: impl Into<String>,
        detail: impl Into<String>,
        kind: ConfirmKind,
    ) {
        let label = label.into();
        let detail = detail.into();
        self.set_dialog(Some(ActiveDialog::ClientStatus(ClientStatusDialog {
            client: None,
            title: label.clone(),
            detail,
            profile_path: None,
            copied: false,
            show_confirm_import: false,
            show_confirm_restore: false,
            show_official_download: false,
            confirm_action: Some(PendingConfirm { label, kind }),
            close_label: "取消".into(),
        })));
    }

    pub fn close_dialog(&mut self) {
        self.set_dialog(None);
    }

    fn set_dialog(&mut self, next: Option<ActiveDialog>) {
        if let Some(prev) = &mut self.active_dialog {
            match prev {
                ActiveDialog::KeyEditor(editor) => editor.key_input.clear(),
                ActiveDialog::Account(dialog) => {
                    dialog.clear_secrets();
                    if !matches!(next, Some(ActiveDialog::Account(_))) {
                        self.resend_seconds = 0;
                    }
                }
                ActiveDialog::ClientStatus(_) => {}
                ActiveDialog::CursorSetup(dialog) => {
                    if let Some(secret) = &mut dialog.raw_key {
                        secret.clear();
                    }
                    dialog.raw_key = None;
                }
            }
        }
        self.active_dialog = next;
    }

    fn ensure_account_dialog(&mut self, default_panel: AccountPanel) -> &mut AccountDialog {
        if !matches!(self.active_dialog, Some(ActiveDialog::Account(_))) {
            self.set_dialog(Some(ActiveDialog::Account(AccountDialog::new(
                default_panel,
                self.pending_verify_email.clone(),
            ))));
        }
        match &mut self.active_dialog {
            Some(ActiveDialog::Account(dialog)) => dialog,
            _ => unreachable!("account dialog just initialized"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AutoApplyItem;

    fn make_client(client: Client) -> ClientState {
        ClientState {
            installed: true,
            ..initial_client_state(client)
        }
    }

    fn make_status(sandbox: bool, codex: ClientState, claude: ClientState) -> Status {
        Status {
            sandbox,
            clients: vec![codex, claude],
        }
    }

    fn make_trial_summary() -> AccountSummary {
        AccountSummary {
            signed_in: true,
            email: Some("alice@korvexor.cn".into()),
            tenant_id: Some("tenant-1".into()),
            tenant_name: Some("Alice Space".into()),
            tier: Some("free".into()),
            workspace_mode: "trial".into(),
            call_ready: true,
            has_byok_credential: false,
            has_gateway_api_key: false,
            trial_enabled: true,
            trial_provisioned: true,
            trial_total_tokens: 100_000,
            trial_used_tokens: 15_000,
            trial_remaining_tokens: 85_000,
            trial_expire_at: None,
            trial_exhausted: false,
            requests_30d: 18,
            saved_tokens_30d: 34_000,
            saved_pct_30d: 40.0,
            ..AccountSummary::signed_out()
        }
    }

    #[test]
    fn formatting_helpers_match_expected_locale_and_tier_rules() {
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(999), "999");
        assert_eq!(format_number(1_000), "1,000");
        assert_eq!(format_number(100_000), "100,000");
        assert_eq!(format_number(1_234_567_890), "1,234,567,890");

        assert_eq!(format_percent(0.0), "0");
        assert_eq!(format_percent(-3.5), "0");
        assert_eq!(format_percent(f64::NAN), "0");
        assert_eq!(format_percent(f64::INFINITY), "0");
        assert_eq!(format_percent(40.0), "40");
        assert_eq!(format_percent(32.5), "32.5");
        assert_eq!(format_percent(32.54), "32.5");
        assert_eq!(format_percent(32.56), "32.6");
        assert_eq!(format_percent(39.96), "40");

        assert_eq!(format_tier(None), "Korvexor");
        assert_eq!(format_tier(Some("   ")), "Korvexor");
        assert_eq!(format_tier(Some("free")), "基础版");
        assert_eq!(format_tier(Some("TRIAL")), "体验卡");
        assert_eq!(format_tier(Some("standard")), "标准版");
        assert_eq!(format_tier(Some("starter")), "Starter");
        assert_eq!(format_tier(Some("Pro")), "Pro");
        assert_eq!(format_tier(Some("team")), "Team");
        assert_eq!(format_tier(Some("enterprise")), "企业版");
        assert_eq!(format_tier(Some("byok")), "BYOK");
        assert_eq!(format_tier(Some("custom")), "Custom");

        assert_eq!(client_index(Client::Codex), 0);
        assert_eq!(client_index(Client::Claude), 1);
        assert_eq!(client_display_name(Client::Codex), "Codex");
        assert_eq!(client_display_name(Client::Claude), "Claude Desktop");
        assert_eq!(client_short_name(Client::Codex), "Codex");
        assert_eq!(client_short_name(Client::Claude), "Claude");
    }

    #[test]
    fn onboarding_state_1_promo_when_signed_out_and_no_clients_configured() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        let view = model.resolve_onboarding();
        assert_eq!(view.tone, OnboardingTone::Promo);
        assert_eq!(view.title, "登录即可兑换体验卡并一键配置");
        assert_eq!(view.sub, "1 分钟接通 Codex、Claude Code 与 Cursor");
        assert_eq!(
            view.primary,
            Some(OnboardingButton {
                label: "邮箱注册".into(),
                intent: OnboardingIntent::OpenAccountRegister,
                enabled: true,
            })
        );
        assert_eq!(
            view.secondary,
            Some(OnboardingButton {
                label: "登录".into(),
                intent: OnboardingIntent::OpenAccountLogin,
                enabled: true,
            })
        );
        assert_eq!(view.tertiary, None);

        model.account_loading = true;
        let disabled = model.resolve_onboarding();
        assert!(!disabled.primary.unwrap().enabled);
        assert!(!disabled.secondary.unwrap().enabled);
    }

    #[test]
    fn onboarding_state_2_trial_active_with_and_without_unconfigured_clients_and_30d_metrics() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));
        model.apply_account_summary(make_trial_summary());

        let view = model.resolve_onboarding();
        assert_eq!(view.tone, OnboardingTone::Active);
        assert_eq!(view.title, "体验卡 · 剩余 85,000 / 100,000 Token");
        assert_eq!(view.sub, "近 30 天 18 次调用 · 已省 40%");
        assert_eq!(view.primary.as_ref().unwrap().label, "一键配置");
        assert_eq!(
            view.primary.as_ref().unwrap().intent,
            OnboardingIntent::AutoApplyAll
        );
        assert_eq!(view.secondary.as_ref().unwrap().label, "控制台 ↗");
        assert_eq!(
            view.secondary.as_ref().unwrap().intent,
            OnboardingIntent::OpenExternal(CONSOLE_URL.into())
        );
        assert_eq!(view.tertiary.as_ref().unwrap().label, "升级");
        assert_eq!(
            view.tertiary.as_ref().unwrap().intent,
            OnboardingIntent::OpenExternal(UPGRADE_URL.into())
        );

        // When all installed clients are configured and 30d requests == 0
        let mut codex = make_client(Client::Codex);
        codex.configured = true;
        let mut claude = make_client(Client::Claude);
        claude.configured = true;
        model.apply_status(make_status(false, codex, claude));
        let mut summary = make_trial_summary();
        summary.requests_30d = 0;
        summary.saved_tokens_30d = 0;
        model.apply_account_summary(summary);

        let configured_view = model.resolve_onboarding();
        assert_eq!(configured_view.tone, OnboardingTone::Active);
        assert_eq!(configured_view.sub, "无需绑自有 Key，直接一键配置即可开始使用");
        assert_eq!(configured_view.primary.as_ref().unwrap().label, "控制台 ↗");
        assert_eq!(configured_view.secondary.as_ref().unwrap().label, "升级");
        assert_eq!(configured_view.tertiary.as_ref().unwrap().label, "刷新");
        assert_eq!(
            configured_view.tertiary.as_ref().unwrap().intent,
            OnboardingIntent::RefreshAccount
        );
    }

    #[test]
    fn onboarding_state_3_warn_for_trial_exhausted_and_setup_required() {
        let mut model = AppModel::new();
        let mut exhausted = make_trial_summary();
        exhausted.trial_remaining_tokens = 0;
        exhausted.trial_used_tokens = 100_000;
        exhausted.trial_exhausted = true;
        model.apply_account_summary(exhausted);

        let view = model.resolve_onboarding();
        assert_eq!(view.tone, OnboardingTone::Warn);
        assert_eq!(view.title, "体验额度已用完");
        assert_eq!(view.sub, "兑换体验卡/月卡 CDK 继续使用，或绑定自有模型 Key");
        assert_eq!(view.primary.as_ref().unwrap().label, "升级 / 绑自有 Key ↗");
        assert_eq!(
            view.primary.as_ref().unwrap().intent,
            OnboardingIntent::OpenExternal(BIND_PROVIDER_URL.into())
        );
        assert_eq!(view.secondary.as_ref().unwrap().label, "刷新");
        assert_eq!(view.tertiary, None);

        let setup_required = AccountSummary {
            signed_in: true,
            email: Some("bob@korvexor.cn".into()),
            workspace_mode: "setup_required".into(),
            bind_provider_url: String::new(),
            ..AccountSummary::signed_out()
        };
        model.apply_account_summary(setup_required);
        let setup_view = model.resolve_onboarding();
        assert_eq!(setup_view.tone, OnboardingTone::Warn);
        assert_eq!(setup_view.title, "工作区尚未启用额度");
        assert_eq!(
            setup_view.primary.as_ref().unwrap().intent,
            OnboardingIntent::OpenExternal(UPGRADE_URL.into())
        );

        // BYOK workspace with trial_exhausted=true must NOT show warn state.
        let byok_after_trial = AccountSummary {
            signed_in: true,
            email: Some("byok@korvexor.cn".into()),
            tenant_name: Some("BYOK Team".into()),
            tier: Some("byok".into()),
            workspace_mode: "byok".into(),
            trial_exhausted: true,
            ..AccountSummary::signed_out()
        };
        model.apply_account_summary(byok_after_trial);
        let byok_view = model.resolve_onboarding();
        assert_eq!(byok_view.tone, OnboardingTone::Active);
        assert_eq!(byok_view.title, "BYOK · BYOK Team");
    }

    #[test]
    fn onboarding_state_4_byok_paid_and_degraded_basic_mode() {
        let mut model = AppModel::new();
        let mut codex = make_client(Client::Codex);
        codex.configured = true;
        codex.key_mask = Some("••••A001".into());
        let mut claude = make_client(Client::Claude);
        claude.configured = true;
        claude.key_mask = Some("••••B002".into());
        model.apply_status(make_status(false, codex, claude));

        model.apply_account_summary(AccountSummary {
            signed_in: true,
            email: Some("pro@korvexor.cn".into()),
            tenant_name: Some("Acme Studio".into()),
            tier: Some("pro".into()),
            workspace_mode: "byok".into(),
            requests_30d: 42,
            saved_tokens_30d: 120_000,
            saved_pct_30d: 35.0,
            ..AccountSummary::signed_out()
        });
        let byok = model.resolve_onboarding();
        assert_eq!(byok.tone, OnboardingTone::Active);
        assert_eq!(byok.title, "Pro · Acme Studio");
        assert_eq!(byok.sub, "近 30 天 42 次调用 · 已省 120,000 Token");
        assert_eq!(byok.primary.as_ref().unwrap().label, "控制台 ↗");
        assert_eq!(byok.secondary.as_ref().unwrap().label, "刷新");
        assert_eq!(byok.tertiary, None);

        // Unconfigured installed client + degraded basic mode
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));
        model.apply_account_summary(AccountSummary::basic_fallback("legacy@korvexor.cn"));
        let degraded = model.resolve_onboarding();
        assert_eq!(degraded.tone, OnboardingTone::Active);
        assert_eq!(degraded.title, "已登录 · legacy@korvexor.cn");
        assert_eq!(degraded.sub, "基础模式（支持自动生成 Key 与一键配置）");
        assert_eq!(degraded.primary.as_ref().unwrap().label, "一键配置");
        assert_eq!(degraded.secondary.as_ref().unwrap().label, "控制台 ↗");
        assert_eq!(degraded.tertiary.as_ref().unwrap().label, "刷新");
    }

    #[test]
    fn onboarding_state_5_muted_when_signed_out_with_local_key_or_profile() {
        let mut model = AppModel::new();
        let mut codex = make_client(Client::Codex);
        codex.key_mask = Some("••••A001".into());
        model.apply_status(make_status(false, codex, make_client(Client::Claude)));

        let view = model.resolve_onboarding();
        assert_eq!(view.tone, OnboardingTone::Muted);
        assert_eq!(view.title, "已使用本地 API Key 运行");
        assert_eq!(view.sub, "登录 Korvexor 账号可兑换 CDK、一键配置并查看省量");
        assert_eq!(view.primary.as_ref().unwrap().label, "登录 / 注册");
        assert_eq!(
            view.primary.as_ref().unwrap().intent,
            OnboardingIntent::OpenAccountLogin
        );
        assert_eq!(view.secondary, None);
        assert_eq!(view.tertiary, None);

        // Also triggered by profile_path alone
        let mut claude = make_client(Client::Claude);
        claude.profile_path = Some("C:/Users/demo/Korvexor-Claude-3P.json".into());
        model.apply_status(make_status(false, make_client(Client::Codex), claude));
        assert_eq!(model.resolve_onboarding().tone, OnboardingTone::Muted);
    }

    #[test]
    fn client_card_badge_priority_and_tones() {
        let mut model = AppModel::new();
        // Before first status loads
        let initial = model.client_card_view(Client::Codex);
        assert_eq!(initial.badge_text, "正在检测");
        assert_eq!(initial.badge_tone, BadgeTone::Neutral);

        model.status_loaded = true;
        assert_eq!(model.client_card_view(Client::Codex).badge_text, "未安装");

        let c = model.client_state_mut(Client::Codex);
        c.installed = true;
        assert_eq!(model.client_card_view(Client::Codex).badge_text, "未配置");

        model.client_state_mut(Client::Codex).profile_path = Some("/tmp/p.json".into());
        assert_eq!(model.client_card_view(Client::Codex).badge_text, "等待导入");

        let c = model.client_state_mut(Client::Codex);
        c.configured = true;
        c.model = Some("korvexor/auto".into());
        let configured = model.client_card_view(Client::Codex);
        assert_eq!(configured.badge_text, "已配置");
        assert_eq!(configured.badge_tone, BadgeTone::Connected);
        assert_eq!(configured.model_badge, Some("Auto"));

        model.client_state_mut(Client::Codex).error = Some("config broken".into());
        let errored = model.client_card_view(Client::Codex);
        assert_eq!(errored.badge_text, "配置需检查");
        assert_eq!(errored.badge_tone, BadgeTone::Attention);
        assert_eq!(
            errored.note,
            Some(ClientNote::error("需要检查", "config broken"))
        );

        model.client_state_mut(Client::Codex).restart_state = "pending";
        let pending_restart = model.client_card_view(Client::Codex);
        assert_eq!(pending_restart.badge_text, "待重启");
        assert_eq!(pending_restart.badge_tone, BadgeTone::Attention);

        for (state, expected) in [
            ("configuration_pending", "配置待完成"),
            ("import_pending", "等待导入"),
            ("restore_confirmation", "等待确认恢复"),
            ("restore_pending", "恢复待完成"),
            ("conflict", "配置冲突"),
        ] {
            model.client_state_mut(Client::Codex).configuration_state = state;
            let view = model.client_card_view(Client::Codex);
            assert_eq!(view.badge_text, expected);
            assert_eq!(view.badge_tone, BadgeTone::Attention);
        }
    }

    #[test]
    fn client_card_button_enablement_and_labels_matrix() {
        let mut model = AppModel::new();
        let mut codex = initial_client_state(Client::Codex);
        codex.installed = false;
        let mut claude = make_client(Client::Claude);
        claude.key_mask = Some("••••C001".into());
        model.apply_status(make_status(true, codex, claude));

        let codex_view = model.client_card_view(Client::Codex);
        assert_eq!(codex_view.apply_label, "配置网关");
        assert_eq!(codex_view.download_label, "下载 Codex");
        assert!(!codex_view.can_apply);
        assert!(!codex_view.can_test_inference);
        assert!(!codex_view.can_restart);
        assert!(!codex_view.can_restore);
        assert!(!codex_view.can_prepare_installer); // sandbox = true
        assert!(codex_view.can_official_download);

        let claude_view = model.client_card_view(Client::Claude);
        assert_eq!(claude_view.apply_label, "修改配置");
        assert_eq!(claude_view.download_label, "下载 Claude");
        assert!(claude_view.can_apply);
        assert!(claude_view.can_test_inference);
        assert!(claude_view.can_restart);
        assert!(claude_view.can_restore); // key_mask present
        assert!(!claude_view.can_prepare_installer);

        // Disable sandbox -> prepare_installer enabled
        model.sandbox = false;
        assert!(model.client_card_view(Client::Claude).can_prepare_installer);

        // Busy locks all buttons except active cancel_installer
        model.busy = true;
        model.apply_installer_progress(
            Client::Claude,
            Some(InstallProgress {
                phase: "downloading".into(),
                message: "正在下载官方安装文件".into(),
                received: 50,
                total: Some(100),
            }),
        );
        let busy_view = model.client_card_view(Client::Claude);
        assert!(!busy_view.can_apply);
        assert!(!busy_view.can_test_inference);
        assert!(!busy_view.can_restart);
        assert!(!busy_view.can_restore);
        assert!(!busy_view.can_prepare_installer);
        assert!(!busy_view.can_official_download);
        assert!(busy_view.show_cancel_installer);
        assert!(busy_view.can_cancel_installer);
    }

    #[test]
    fn installer_progress_note_percentages_cancel_and_open_visibility() {
        let mut model = AppModel::new();
        model.notes[client_index(Client::Codex)] = Some(ClientNote::info("配置已保存", ""));

        model.apply_installer_progress(
            Client::Codex,
            Some(InstallProgress {
                phase: "authorizing".into(),
                message: "正在准备下载".into(),
                received: 0,
                total: None,
            }),
        );
        let auth_view = model.client_card_view(Client::Codex);
        assert_eq!(auth_view.note.as_ref().unwrap().label, "准备下载");
        assert!(auth_view.show_cancel_installer);
        assert!(!auth_view.show_open_installer);

        model.apply_installer_progress(
            Client::Codex,
            Some(InstallProgress {
                phase: "downloading".into(),
                message: "正在下载官方安装文件".into(),
                received: 750,
                total: Some(1_000),
            }),
        );
        let dl_view = model.client_card_view(Client::Codex);
        assert_eq!(dl_view.note.as_ref().unwrap().label, "正在下载 75%");
        assert!(dl_view.show_cancel_installer);

        // Clamp over-100% and handle total == Some(0) safely
        let clamped = installer_note(&InstallProgress {
            phase: "downloading".into(),
            message: "dl".into(),
            received: 200,
            total: Some(100),
        });
        assert_eq!(clamped.label, "正在下载 100%");
        let zero_total = installer_note(&InstallProgress {
            phase: "downloading".into(),
            message: "dl".into(),
            received: 50,
            total: Some(0),
        });
        assert_eq!(zero_total.label, "正在下载");

        model.apply_installer_progress(
            Client::Codex,
            Some(InstallProgress {
                phase: "ready".into(),
                message: "版本 1.0 已保存".into(),
                received: 1_000,
                total: Some(1_000),
            }),
        );
        let ready_view = model.client_card_view(Client::Codex);
        assert_eq!(ready_view.note.as_ref().unwrap().label, "下载完成");
        assert!(!ready_view.show_cancel_installer);
        assert!(ready_view.show_open_installer);
        assert!(ready_view.can_open_installer);

        model.apply_installer_progress(
            Client::Codex,
            Some(InstallProgress {
                phase: "failed".into(),
                message: "当前暂无安装包".into(),
                received: 0,
                total: None,
            }),
        );
        let failed_view = model.client_card_view(Client::Codex);
        let failed_note = failed_view.note.unwrap();
        assert_eq!(failed_note.label, "下载未完成");
        assert!(failed_note.error);
        assert!(failed_note.official_download);
        assert!(!failed_view.show_open_installer);
    }

    #[test]
    fn key_editor_dialog_required_optional_modes_and_account_prompt() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        // Signed out, no saved key -> required
        assert!(model.should_prompt_key_for_installer(Client::Codex));
        let prompt_out = model.editor_account_prompt();
        assert_eq!(prompt_out.text, "没有 API Key？");
        assert!(prompt_out.show_quick_register);
        assert!(!prompt_out.show_auto_apply);

        model.open_key_editor(Client::Codex, KeyEditorMode::Apply);
        let Some(ActiveDialog::KeyEditor(editor)) = &mut model.active_dialog else {
            panic!("expected KeyEditor dialog");
        };
        assert_eq!(editor.title, "Codex · 配置网关");
        assert_eq!(editor.submit_label, "保存并重启");
        assert_eq!(editor.hint, "保存后会重启客户端，请先保存工作。");
        assert!(editor.required);
        assert!(!editor.show_official_download);
        assert!(!editor.can_submit(false));
        editor.key_input = "   ".into();
        assert!(!editor.can_submit(false));
        editor.key_input = "kvx_live_123456".into();
        assert!(editor.can_submit(false));
        assert!(!editor.can_submit(true));
        assert_eq!(editor.submitted_key().as_deref(), Some("kvx_live_123456"));

        // Claude manual mode + saved key -> optional input, "生成配置", no restart hint
        model.client_state_mut(Client::Claude).key_mask = Some("••••9999".into());
        model.open_key_editor(Client::Claude, KeyEditorMode::Apply);
        let Some(ActiveDialog::KeyEditor(claude_editor)) = &model.active_dialog else {
            panic!("expected KeyEditor dialog");
        };
        assert_eq!(claude_editor.title, "Claude · 修改配置");
        assert_eq!(claude_editor.submit_label, "生成配置");
        assert_eq!(claude_editor.hint, "");
        assert_eq!(claude_editor.placeholder, "留空使用已保存的 Key");
        assert!(!claude_editor.required);
        assert!(claude_editor.can_submit(false));
        assert_eq!(claude_editor.submitted_key(), None);

        // PrepareInstaller mode shows official download button
        model.open_key_editor(Client::Codex, KeyEditorMode::PrepareInstaller);
        let Some(ActiveDialog::KeyEditor(dl_editor)) = &model.active_dialog else {
            panic!("expected KeyEditor dialog");
        };
        assert_eq!(dl_editor.title, "下载 Codex");
        assert_eq!(dl_editor.submit_label, "开始下载");
        assert!(dl_editor.show_official_download);
        assert_eq!(dl_editor.hint, "");

        // Signed-in prompt switches to auto-apply and skips installer key prompt
        model.apply_account_summary(make_trial_summary());
        assert!(!model.should_prompt_key_for_installer(Client::Codex));
        let prompt_in = model.editor_account_prompt();
        assert_eq!(prompt_in.text, "当前已登录账号，可直接");
        assert!(!prompt_in.show_quick_register);
        assert!(prompt_in.show_auto_apply);
    }

    #[test]
    fn account_validators_enforce_email_password_and_code_rules() {
        assert!(validate_register_inputs("bad-email", "Password123").is_err());
        assert!(validate_register_inputs("user@example.com", "short").is_err());
        assert_eq!(
            validate_register_inputs("  Alice@Example.COM ", "Password123").unwrap(),
            ("alice@example.com".into(), "Password123".into())
        );

        assert!(validate_verify_code("12345").is_err());
        assert!(validate_verify_code("12345a").is_err());
        assert_eq!(validate_verify_code(" 123456 ").unwrap(), "123456");

        assert!(validate_login_inputs("user@example.com", "").is_err());
        assert_eq!(
            validate_login_inputs("user@example.com", "pw").unwrap(),
            ("user@example.com".into(), "pw".into())
        );
    }

    #[test]
    fn account_register_verify_resend_countdown_and_immediate_signin_flow() {
        let mut model = AppModel::new();
        model.open_account_dialog(AccountPanel::Register);
        if let Some(ActiveDialog::Account(dialog)) = &mut model.active_dialog {
            dialog.register_email = "new@korvexor.cn".into();
            dialog.register_password = "SecretPass123".into();
            assert!(dialog.show_tabs());
        }

        model.apply_register_response(
            "new@korvexor.cn".into(),
            RegisterResponse {
                status: "verify_required".into(),
                email: "new@korvexor.cn".into(),
                retry_after_seconds: 60,
                message: "验证码已发送至邮箱".into(),
                summary: None,
            },
        );
        assert_eq!(model.pending_verify_email, "new@korvexor.cn");
        assert_eq!(model.resend_seconds, 60);
        assert_eq!(model.resend_button_label(), "60s 后重发");
        assert!(!model.can_resend_code());
        let Some(ActiveDialog::Account(dialog)) = &model.active_dialog else {
            panic!("expected Account dialog");
        };
        assert_eq!(dialog.panel, AccountPanel::Verify);
        assert!(!dialog.show_tabs());
        assert_eq!(dialog.register_password, "");
        assert_eq!(dialog.verify_email, "new@korvexor.cn");
        assert_eq!(dialog.verify_hint, "验证码已发送至邮箱");

        for _ in 0..60 {
            model.tick_resend_countdown();
        }
        assert_eq!(model.resend_seconds, 0);
        assert_eq!(model.resend_button_label(), "重新发送验证码");
        assert!(model.can_resend_code());

        model.apply_resend_response(ResendResponse {
            email: "new@korvexor.cn".into(),
            retry_after_seconds: 45,
            message: "验证码已重新发送".into(),
        });
        assert_eq!(model.resend_seconds, 45);
        assert_eq!(model.resend_button_label(), "45s 后重发");

        // account_back_to_register stops resend cooldown and restores pending email
        model.account_back_to_register();
        assert_eq!(model.resend_seconds, 0);
        let Some(ActiveDialog::Account(back_dialog)) = &model.active_dialog else {
            panic!("expected Account dialog on Register");
        };
        assert_eq!(back_dialog.panel, AccountPanel::Register);
        assert_eq!(back_dialog.register_email, "new@korvexor.cn");

        // Verify success closes AccountDialog and clears pending_verify_email/resend_seconds
        model.open_account_dialog(AccountPanel::Verify);
        model.resend_seconds = 30;
        model.apply_verify_success(make_trial_summary());
        assert!(model.account.signed_in);
        assert_eq!(model.active_dialog, None);
        assert_eq!(model.resend_seconds, 0);
        assert_eq!(model.pending_verify_email, "");

        // Immediate sign-in on register closes AccountDialog so onboarding bar is visible
        model.apply_account_summary(AccountSummary::signed_out());
        model.open_account_dialog(AccountPanel::Register);
        model.pending_verify_email = "stale@korvexor.cn".into();
        model.resend_seconds = 20;
        model.apply_register_response(
            "instant@korvexor.cn".into(),
            RegisterResponse {
                status: "signed_in".into(),
                email: "instant@korvexor.cn".into(),
                retry_after_seconds: 0,
                message: "注册成功".into(),
                summary: Some(make_trial_summary()),
            },
        );
        assert!(model.account.signed_in);
        assert_eq!(model.active_dialog, None);
        assert_eq!(model.resend_seconds, 0);
        assert_eq!(model.pending_verify_email, "");
    }

    #[test]
    fn account_register_email_exists_and_login_turnstile_and_unverified_flows() {
        let mut model = AppModel::new();
        model.open_account_dialog(AccountPanel::Register);
        if let Some(ActiveDialog::Account(dialog)) = &mut model.active_dialog {
            dialog.register_email = "existing@korvexor.cn".into();
            dialog.register_password = "SecretPass123".into();
        }

        model.apply_register_response(
            "existing@korvexor.cn".into(),
            RegisterResponse {
                status: "email_exists".into(),
                email: "existing@korvexor.cn".into(),
                retry_after_seconds: 0,
                message: "该邮箱已注册，请直接登录".into(),
                summary: None,
            },
        );
        if let Some(ActiveDialog::Account(dialog)) = &mut model.active_dialog {
            assert!(dialog.email_exists);
            assert_eq!(dialog.error, "该邮箱已注册，请直接登录");
            dialog.switch_register_to_login();
            assert_eq!(dialog.panel, AccountPanel::Login);
            assert_eq!(dialog.login_email, "existing@korvexor.cn");
            assert_eq!(dialog.register_password, "");
            assert!(!dialog.email_exists);
            assert_eq!(dialog.error, "");
            dialog.login_password = "wrong-pass".into();
        }

        // Turnstile required
        model.apply_login_response(LoginResponse {
            status: "turnstile_required".into(),
            email: "existing@korvexor.cn".into(),
            retry_after_seconds: None,
            web_login_url: Some(ACCOUNTS_URL.into()),
            message: "当前需要完成人机验证，请前往网页登录".into(),
            summary: None,
        });
        assert_eq!(model.pending_web_login_url, ACCOUNTS_URL);
        if let Some(ActiveDialog::Account(dialog)) = &model.active_dialog {
            assert_eq!(dialog.login_password, "");
            assert_eq!(
                dialog.turnstile_message.as_deref(),
                Some("当前需要完成人机验证，请前往网页登录")
            );
            assert_eq!(dialog.turnstile_url.as_deref(), Some(ACCOUNTS_URL));
        }

        // Unverified login with empty response.email falls back to dialog.login_email
        model.apply_login_response(LoginResponse {
            status: "verify_required".into(),
            email: String::new(),
            retry_after_seconds: Some(30),
            web_login_url: None,
            message: "请先完成邮箱验证".into(),
            summary: None,
        });
        assert_eq!(model.resend_seconds, 30);
        assert_eq!(model.pending_verify_email, "existing@korvexor.cn");
        if let Some(ActiveDialog::Account(dialog)) = &model.active_dialog {
            assert_eq!(dialog.panel, AccountPanel::Verify);
            assert_eq!(dialog.verify_email, "existing@korvexor.cn");
            assert_eq!(dialog.verify_hint, "请先完成邮箱验证");
        }

        // Signed-in login closes AccountDialog and clears pending_verify_email/resend_seconds
        model.apply_login_response(LoginResponse {
            status: "signed_in".into(),
            email: "existing@korvexor.cn".into(),
            retry_after_seconds: None,
            web_login_url: None,
            message: "登录成功".into(),
            summary: Some(make_trial_summary()),
        });
        assert!(model.account.signed_in);
        assert_eq!(model.active_dialog, None);
        assert_eq!(model.resend_seconds, 0);
        assert_eq!(model.pending_verify_email, "");
    }

    #[test]
    fn account_profile_summary_trial_meter_and_logout_sync() {
        let mut model = AppModel::new();
        let mut summary = make_trial_summary();
        summary.trial_remaining_tokens = 75_000;
        summary.trial_used_tokens = 25_000;
        summary.requests_30d = 10;
        summary.saved_tokens_30d = 12_000;
        model.apply_account_summary(summary);

        let profile = model.account_profile_view();
        assert_eq!(profile.email, "alice@korvexor.cn");
        assert_eq!(profile.workspace, "Alice Space");
        assert_eq!(profile.tier, "基础版");
        assert_eq!(profile.usage_30d, "10 次 · 省 12,000 Token");
        assert_eq!(
            profile.trial_meter,
            Some(TrialMeterView {
                text: "75,000 / 100,000 Token".into(),
                percent: 75,
                warn: false,
            })
        );

        // Open account dialog while signed in -> forces Profile
        model.open_account_dialog(AccountPanel::Register);
        assert!(matches!(
            model.active_dialog,
            Some(ActiveDialog::Account(AccountDialog {
                panel: AccountPanel::Profile,
                ..
            }))
        ));

        // Logout syncs Profile panel back to Login
        model.apply_account_summary(AccountSummary::signed_out());
        assert!(matches!(
            model.active_dialog,
            Some(ActiveDialog::Account(AccountDialog {
                panel: AccountPanel::Login,
                ..
            }))
        ));

        // Degraded mode profile hides trial meter and shows basic fallbacks
        model.apply_account_summary(AccountSummary::basic_fallback("basic@korvexor.cn"));
        let basic_profile = model.account_profile_view();
        assert_eq!(basic_profile.workspace, "基础模式");
        assert_eq!(basic_profile.tier, "基础模式");
        assert_eq!(basic_profile.usage_30d, "基础模式暂不展示");
        assert_eq!(basic_profile.trial_meter, None);
        assert!(matches!(
            model.active_dialog,
            Some(ActiveDialog::Account(AccountDialog {
                panel: AccountPanel::Profile,
                ..
            }))
        ));
    }

    #[test]
    fn client_status_dialog_manual_import_restore_and_confirm_flows() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        // Manual Claude import opens ClientStatusDialog with profile_path and confirm_import
        model.apply_client_action(
            Client::Claude,
            ClientOperation::Apply,
            Action {
                state: "import",
                message: "请导入配置文件".into(),
                profile_path: Some("C:/Users/demo/Korvexor-Claude-3P.json".into()),
                latency_ms: None,
                model: None,
            },
        );
        let Some(ActiveDialog::ClientStatus(import_dialog)) = &model.active_dialog else {
            panic!("expected ClientStatus dialog for import");
        };
        assert_eq!(import_dialog.client, Some(Client::Claude));
        assert_eq!(import_dialog.title, "导入配置");
        assert_eq!(
            import_dialog.profile_path.as_deref(),
            Some("C:/Users/demo/Korvexor-Claude-3P.json")
        );
        assert!(import_dialog.show_confirm_import);
        assert!(!import_dialog.show_confirm_restore);
        assert_eq!(import_dialog.close_label, "关闭");

        // Confirming manual import closes the open ClientStatusDialog and immediately updates card view
        model.apply_client_action(
            Client::Claude,
            ClientOperation::ConfirmImport,
            Action {
                state: "configured",
                message: "已记录 Claude 导入和重启确认。".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(model.active_dialog, None);
        let claude_confirmed = model.client_card_view(Client::Claude);
        assert_eq!(claude_confirmed.badge_text, "已配置");
        assert_eq!(claude_confirmed.badge_tone, BadgeTone::Connected);
        assert_eq!(claude_confirmed.note.unwrap().label, "已确认导入");

        // Manual restore confirmation opens ClientStatusDialog with confirm_restore
        model.apply_client_action(
            Client::Claude,
            ClientOperation::Restore,
            Action {
                state: "restore_confirmation",
                message: "切回原配置并重启后确认恢复".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        let Some(ActiveDialog::ClientStatus(restore_dialog)) = &model.active_dialog else {
            panic!("expected ClientStatus dialog for restore confirmation");
        };
        assert!(restore_dialog.show_confirm_restore);
        assert!(!restore_dialog.show_confirm_import);

        // Confirming manual restore closes ClientStatusDialog and immediately updates card view
        model.apply_client_action(
            Client::Claude,
            ClientOperation::ConfirmRestore,
            Action {
                state: "restored",
                message: "已清理 Claude 导入文件和对应的 Gateway Key。".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(model.active_dialog, None);
        let claude_restored = model.client_card_view(Client::Claude);
        assert_eq!(claude_restored.badge_text, "未配置");
        assert_eq!(claude_restored.badge_tone, BadgeTone::Neutral);
        assert_eq!(claude_restored.note.unwrap().label, "配置已恢复");
        assert_eq!(model.client_state(Client::Claude).profile_path, None);

        // Restart pending closes key editor and preserves note on status refresh error
        model.open_key_editor(Client::Codex, KeyEditorMode::Apply);
        model.apply_client_action(
            Client::Codex,
            ClientOperation::Apply,
            Action {
                state: "restart_pending",
                message: "配置已写入，客户端仍在运行。".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(model.active_dialog, None);
        assert_eq!(model.client_state(Client::Codex).restart_state, "pending");
        model.apply_status_error("fixture-status-unavailable");
        assert!(model.global_status_error);
        assert!(model.global_status.contains("fixture-status-unavailable"));
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap().label,
            "待重启"
        );

        // Confirm dialog sets PendingConfirm and "取消" close label
        model.open_confirm_dialog(
            "重启应用",
            "请先保存 Codex 中的工作。",
            ConfirmKind::Restart(Client::Codex),
        );
        let Some(ActiveDialog::ClientStatus(confirm)) = &model.active_dialog else {
            panic!("expected confirm dialog");
        };
        assert_eq!(confirm.close_label, "取消");
        assert_eq!(
            confirm.confirm_action,
            Some(PendingConfirm {
                label: "重启应用".into(),
                kind: ConfirmKind::Restart(Client::Codex),
            })
        );
    }

    #[test]
    fn updater_header_banner_progress_cancel_and_stale_recheck_flow() {
        let mut model = AppModel::new();
        model.app_version = "0.2.0".into();

        // Background check error stays quiet
        model.begin_update_check(false);
        assert!(!model.header_view().can_check_update);
        model.apply_update_check_error("offline fixture", false);
        assert_eq!(model.update_status, "");
        assert!(!model.update_status_error);

        // Manual check error shows message
        model.begin_update_check(true);
        assert_eq!(model.update_status, "正在检查更新…");
        model.apply_update_check_error("offline fixture", true);
        assert_eq!(model.update_status, "offline fixture");
        assert!(model.update_status_error);

        // Available update shows install button
        model.apply_update_status(
            UpdateStatus {
                state: "available",
                version: "0.2.1".into(),
                message: "可更新到 0.2.1".into(),
            },
            true,
        );
        let header = model.header_view();
        assert_eq!(header.version_label, "v0.2.0");
        assert!(header.show_install_update);
        assert!(header.can_install_update);
        assert_eq!(header.install_update_tooltip.as_deref(), Some("更新到 v0.2.1"));
        assert!(!header.show_cancel_update);
        assert_eq!(model.update_status, "");

        // Downloading progress shows cancel button even while busy
        model.begin_update_install();
        assert!(!model.header_view().can_close);
        assert!(model.header_view().show_cancel_update);
        assert!(model.header_view().can_cancel_update);
        assert!(!model.header_view().show_install_update);

        model.apply_update_progress(UpdateProgress {
            phase: "downloading",
            downloaded: 40,
            total: Some(80),
        });
        assert_eq!(model.update_status, "正在下载更新… 50%");

        model.apply_update_progress(UpdateProgress {
            phase: "installing",
            downloaded: 80,
            total: Some(80),
        });
        assert_eq!(model.update_status, "正在安装更新…");
        assert!(!model.header_view().show_cancel_update);

        // Cancelled install does not mark error
        assert!(!model.finish_update_install(Err("下载已取消".into())));
        assert_eq!(model.update_status, "已取消更新。");
        assert!(!model.update_status_error);
        assert!(!model.busy);

        // Stale version triggers recheck and clears update_version
        model.begin_update_install();
        assert!(model.finish_update_install(Err("可用版本已变化，请重新检查更新".into())));
        assert_eq!(model.update_version, None);
        assert!(model.update_status_error);
    }

    #[test]
    fn auto_apply_outcome_updates_account_notes_and_dialogs() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));
        model.open_key_editor(Client::Codex, KeyEditorMode::Apply);

        model.apply_auto_apply_outcome(AutoApplyOutcome {
            applied: vec![
                AutoApplyItem {
                    client: Client::Codex,
                    state: "restart_pending".into(),
                    message: "Codex 正在运行，请重启生效".into(),
                    profile_path: None,
                },
                AutoApplyItem {
                    client: Client::Claude,
                    state: "import".into(),
                    message: "请导入配置文件".into(),
                    profile_path: Some("C:/Users/demo/claude-profile.json".into()),
                },
            ],
            summary: make_trial_summary(),
            message: "已完成 2 个客户端的自动配置".into(),
        });

        assert!(model.account.signed_in);
        assert_eq!(model.client_state(Client::Codex).restart_state, "pending");
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap().label,
            "待重启"
        );
        assert_eq!(
            model.client_card_view(Client::Claude).note.unwrap().label,
            "导入配置"
        );
        let Some(ActiveDialog::ClientStatus(dialog)) = &model.active_dialog else {
            panic!("expected Claude import status dialog");
        };
        assert_eq!(dialog.client, Some(Client::Claude));
        assert!(dialog.show_confirm_import);

        // Partial error opens error status dialog
        model.close_dialog();
        model.apply_auto_apply_outcome(AutoApplyOutcome {
            applied: vec![AutoApplyItem {
                client: Client::Codex,
                state: "error".into(),
                message: "写入失败".into(),
                profile_path: None,
            }],
            summary: make_trial_summary(),
            message: "部分客户端自动配置未完成".into(),
        });
        let Some(ActiveDialog::ClientStatus(err_dialog)) = &model.active_dialog else {
            panic!("expected error status dialog");
        };
        assert_eq!(err_dialog.title, "部分客户端未完成");
        assert_eq!(err_dialog.detail, "部分客户端自动配置未完成");
    }

    #[test]
    fn client_action_resolves_operation_aware_labels_for_simulated_and_restarted() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            true,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        // Sandbox Apply returning "simulated" must show "配置已保存" (not "连接正常")
        model.apply_client_action(
            Client::Codex,
            ClientOperation::Apply,
            Action {
                state: "simulated",
                message: "客户端配置已应用（隔离开发模式）".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::info("配置已保存", "")
        );

        // Live Apply returning "restarted" must show "配置已保存" (not "应用已重启")
        model.apply_client_action(
            Client::Codex,
            ClientOperation::Apply,
            Action {
                state: "restarted",
                message: "客户端配置已应用".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::info("配置已保存", "")
        );
        assert_eq!(model.client_state(Client::Codex).restart_state, "completed");

        // Restart returning "simulated" or "restarted" shows "应用已重启"
        model.apply_client_action(
            Client::Codex,
            ClientOperation::Restart,
            Action {
                state: "simulated",
                message: "客户端已重启（隔离开发模式）".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::info("应用已重启", "")
        );

        // TestInference returning "simulated" shows "连接正常"
        model.apply_client_action(
            Client::Codex,
            ClientOperation::TestInference,
            Action {
                state: "simulated",
                message: "测试连接正常。".into(),
                profile_path: None,
                latency_ms: Some(142),
                model: Some("korvexor/auto".into()),
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::info("连接正常", "")
        );

        // Error during TestInference uses "连接异常", error during Apply uses "操作未完成"
        model.apply_client_action(
            Client::Codex,
            ClientOperation::TestInference,
            Action {
                state: "rejected",
                message: "Key 无效".into(),
                profile_path: None,
                latency_ms: None,
                model: None,
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::error("连接异常", "Key 无效")
        );
    }

    #[test]
    fn dialogs_redact_secrets_in_debug_and_clear_secrets_and_stale_notices_on_transitions() {
        let mut model = AppModel::new();
        model.open_key_editor(Client::Codex, KeyEditorMode::Apply);
        if let Some(ActiveDialog::KeyEditor(editor)) = &mut model.active_dialog {
            editor.key_input = "kvx_super_secret_987654".into();
            let debug_output = format!("{editor:?}");
            assert!(!debug_output.contains("kvx_super_secret_987654"));
            assert!(debug_output.contains("[REDACTED]"));
        }

        // Opening AccountDialog replaces KeyEditor cleanly; secrets in AccountDialog are redacted in Debug
        model.open_account_dialog(AccountPanel::Register);
        model.resend_seconds = 45;
        if let Some(ActiveDialog::Account(dialog)) = &mut model.active_dialog {
            dialog.register_email = "sec@korvexor.cn".into();
            dialog.register_password = "RegSecretPassword!".into();
            dialog.login_password = "LoginSecretPassword!".into();
            dialog.verify_code = "654321".into();
            let debug_output = format!("{dialog:?}");
            assert!(!debug_output.contains("RegSecretPassword!"));
            assert!(!debug_output.contains("LoginSecretPassword!"));
            assert!(!debug_output.contains("654321"));
            assert!(debug_output.contains("[REDACTED]"));

            // Switching tabs clears secrets and notices
            dialog.email_exists = true;
            dialog.error = "old error".into();
            dialog.switch_panel(AccountPanel::Login);
            assert_eq!(dialog.panel, AccountPanel::Login);
            assert_eq!(dialog.register_password, "");
            assert_eq!(dialog.login_password, "");
            assert_eq!(dialog.verify_code, "");
            assert!(!dialog.email_exists);
            assert_eq!(dialog.error, "");
        }

        // Stale turnstile notice is cleared when a new login error arrives
        model.apply_login_response(LoginResponse {
            status: "turnstile_required".into(),
            email: "sec@korvexor.cn".into(),
            retry_after_seconds: None,
            web_login_url: Some(ACCOUNTS_URL.into()),
            message: "需要人机验证".into(),
            summary: None,
        });
        model.apply_login_response(LoginResponse {
            status: "error".into(),
            email: "sec@korvexor.cn".into(),
            retry_after_seconds: None,
            web_login_url: None,
            message: "邮箱或密码错误".into(),
            summary: None,
        });
        if let Some(ActiveDialog::Account(dialog)) = &model.active_dialog {
            assert_eq!(dialog.turnstile_message, None);
            assert_eq!(dialog.turnstile_url, None);
            assert_eq!(dialog.error, "邮箱或密码错误");
        }

        // Replacing AccountDialog with KeyEditor resets resend_seconds via set_dialog
        model.resend_seconds = 33;
        model.open_key_editor(Client::Claude, KeyEditorMode::Apply);
        assert_eq!(model.resend_seconds, 0);

        // apply_account_summary clears resend_seconds and pending_verify_email on sign-in
        model.resend_seconds = 25;
        model.pending_verify_email = "pending@korvexor.cn".into();
        model.apply_account_summary(make_trial_summary());
        assert_eq!(model.resend_seconds, 0);
        assert_eq!(model.pending_verify_email, "");
    }

    #[test]
    fn task6_ergonomic_helpers_and_guards_behave_consistently() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        // can_install_update is false when no update_version is available
        assert!(!model.header_view().show_install_update);
        assert!(!model.header_view().can_install_update);

        // apply_update_status trims version whitespace
        model.apply_update_status(
            UpdateStatus {
                state: "available",
                version: "  0.2.2  ".into(),
                message: "ok".into(),
            },
            false,
        );
        assert_eq!(model.update_version.as_deref(), Some("0.2.2"));
        assert!(model.header_view().can_install_update);

        // begin_client_operation & apply_client_error update busy, card note, and matching KeyEditor
        model.open_key_editor(Client::Codex, KeyEditorMode::Apply);
        model.begin_client_operation(Client::Codex, ClientOperation::Apply);
        assert!(model.busy);
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap().label,
            "正在处理"
        );
        model.apply_client_error(Client::Codex, ClientOperation::Apply, "写入失败");
        assert!(!model.busy);
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::error("操作未完成", "写入失败")
        );
        if let Some(ActiveDialog::KeyEditor(editor)) = &model.active_dialog {
            assert_eq!(editor.error, "写入失败");
        } else {
            panic!("expected Codex KeyEditor to remain open on error");
        }

        // Action completing for Claude must NOT close KeyEditor open for Codex
        model.apply_client_action(
            Client::Claude,
            ClientOperation::TestInference,
            Action {
                state: "verified",
                message: "ok".into(),
                profile_path: None,
                latency_ms: Some(210),
                model: Some("korvexor/claude-auto".into()),
            },
        );
        assert!(matches!(
            model.active_dialog,
            Some(ActiveDialog::KeyEditor(KeyEditorDialog {
                client: Client::Codex,
                ..
            }))
        ));

        // hydrate_saved_installer populates ready installer without clobbering active downloads or sandbox
        model.hydrate_saved_installer(
            Client::Claude,
            Some(InstallProgress {
                phase: "ready".into(),
                message: "已保存".into(),
                received: 0,
                total: None,
            }),
        );
        assert!(model.client_card_view(Client::Claude).show_open_installer);
        // Active download is preserved against hydrate overwrite
        model.apply_installer_progress(
            Client::Codex,
            Some(InstallProgress {
                phase: "downloading".into(),
                message: "下载中".into(),
                received: 10,
                total: Some(100),
            }),
        );
        model.hydrate_saved_installer(
            Client::Codex,
            Some(InstallProgress {
                phase: "ready".into(),
                message: "旧安装包".into(),
                received: 0,
                total: None,
            }),
        );
        assert_eq!(
            model.installs[client_index(Client::Codex)]
                .as_ref()
                .unwrap()
                .phase,
            "downloading"
        );

        // apply_account_error routes to AccountDialog when open, otherwise global_status
        model.open_account_dialog(AccountPanel::Login);
        model.account_loading = true;
        model.apply_account_error("网络不可用");
        assert!(!model.account_loading);
        if let Some(ActiveDialog::Account(dialog)) = &model.active_dialog {
            assert_eq!(dialog.error, "网络不可用");
        }
        // apply_logout_success closes AccountDialog, clears account, and sets status
        model.apply_logout_success(AccountSummary::signed_out());
        assert_eq!(model.active_dialog, None);
        assert!(!model.account.signed_in);
        assert_eq!(model.global_status, "已退出登录");
        assert!(!model.global_status_error);
        // Error when AccountDialog is closed goes to global_status
        model.apply_account_error("获取账号状态失败");
        assert_eq!(model.global_status, "获取账号状态失败");
        assert!(model.global_status_error);
    }

    #[test]
    fn vnext_welcome_stage_tabs_cdk_oidc_cursor_and_diagnostics() {
        let mut model = AppModel::new();
        // Signed out & nothing configured -> show Mode A welcome stage
        assert!(model.show_welcome_stage());
        assert!(!model.should_show_claude_desktop_card());

        // Dismissing welcome enters guest mode on Clients tab
        model.dismiss_welcome_as_guest();
        assert!(!model.show_welcome_stage());
        assert_eq!(model.active_tab, WorkspaceTab::Clients);

        // OIDC login with post_login_tab switches to PlanCdk upon success
        model.post_login_tab = Some(WorkspaceTab::PlanCdk);
        model.begin_oidc_login();
        assert!(model.oidc_pending);
        model.apply_oidc_login_success(make_trial_summary());
        assert!(!model.oidc_pending);
        assert!(model.account.signed_in);
        assert_eq!(model.active_tab, WorkspaceTab::PlanCdk);
        assert_eq!(model.post_login_tab, None);
        assert!(!model.show_welcome_stage());

        // CDK validation & redemption feedback lifecycle
        model.cdk_redeem.code_input = " kvx－sandbox－pro ".into();
        assert_eq!(
            model.validate_cdk_input().unwrap(),
            "KVX-SANDBOX-PRO"
        );
        model.begin_cdk_redeem();
        assert!(model.cdk_redeem.busy);
        model.apply_cdk_redeem_error("需要工作区管理员权限");
        assert!(!model.cdk_redeem.busy);
        assert_eq!(
            model.cdk_redeem.feedback_err.as_deref(),
            Some("需要工作区管理员权限")
        );
        let mut upgraded = make_trial_summary();
        upgraded.tier = Some("pro".into());
        upgraded.subscription_plan_name = Some("Pro 专业版".into());
        model.apply_cdk_redeem_success(RedeemOutcome {
            effect: "activated".into(),
            duration_days: 30,
            current_period_end: Some("2026-06-01T00:00:00Z".into()),
            plan_display_name: Some("Pro 专业版".into()),
            code_prefix: Some("KVX-SANDBOX".into()),
            message: "兑换成功：已开通 Pro 专业版".into(),
            summary: upgraded,
        });
        assert_eq!(model.cdk_redeem.code_input, "");
        assert_eq!(model.cdk_redeem.feedback_err, None);
        assert!(
            model
                .cdk_redeem
                .feedback_ok
                .as_deref()
                .unwrap()
                .contains("Pro 专业版")
        );

        // CursorSetupDialog redacts raw_key in Debug and zeros/drops on close
        model.open_cursor_setup_dialog(Some("kvx_live_cursor_secret_999".into()));
        if let Some(ActiveDialog::CursorSetup(dialog)) = &model.active_dialog {
            let dbg = format!("{dialog:?}");
            assert!(!dbg.contains("kvx_live_cursor_secret_999"));
            assert!(dbg.contains("[REDACTED]"));
            assert_eq!(dialog.guide.base_url, "https://api.korvexor.cn/v1");
            assert_eq!(dialog.guide.recommended_model, "korvexor/auto");
        } else {
            panic!("expected CursorSetup dialog");
        }
        model.close_dialog();
        assert_eq!(model.active_dialog, None);

        // 5-client card views & diagnostics tracking
        model.begin_all_diagnostics();
        assert!(model.diagnostics_running);
        model.record_diagnostic_result(
            Client::OpenCode,
            Ok(Action {
                state: "verified",
                message: "连接正常 · 95ms".into(),
                profile_path: None,
                latency_ms: Some(95),
                model: Some("korvexor/auto".into()),
            }),
        );
        model.record_diagnostic_result(Client::Cursor, Err("未配置".into()));
        model.finish_all_diagnostics(None);
        assert!(!model.diagnostics_running);
        let oc_diag = model.diagnostics[client_index(Client::OpenCode)]
            .as_ref()
            .unwrap();
        assert!(oc_diag.ok);
        assert_eq!(oc_diag.latency_ms, Some(95));
        let cur_diag = model.diagnostics[client_index(Client::Cursor)]
            .as_ref()
            .unwrap();
        assert!(!cur_diag.ok);

        // Claude Desktop card stays hidden until installed or toggled
        assert!(!model.should_show_claude_desktop_card());
        model.show_claude_desktop = true;
        assert!(model.should_show_claude_desktop_card());
    }
}
