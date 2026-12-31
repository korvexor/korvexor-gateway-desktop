use crate::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RedeemOutcome, RegisterResponse,
    ResendResponse, format_redeem_warning, validate_cdk_code, validate_email, validate_password,
    validate_verify_code as account_validate_verify_code,
};
use crate::configuration::cursor::{CursorSetupGuide, default_cursor_setup_guide};
use crate::desktop::autostart::AutostartStatus;
use crate::desktop::installer_jobs::InstallProgress;
use crate::desktop::settings::AppSettings;
use crate::desktop::updater::{PendingUpdate, StagedUpdate, UpdateCheckOutcome, UpdateUiState};
use crate::desktop::{Action, Client, ClientState, Status};
use crate::storage::{DiagnosticReportPreview, DiagnosticReportUploadResult};
use crate::ui::i18n::Locale;
use std::fmt;

pub const CONSOLE_URL: &str = crate::account::CONSOLE_ROOT;
pub const UPGRADE_URL: &str = crate::account::UPGRADE_URL;
pub const REDEEM_URL: &str = crate::account::REDEEM_URL;
pub const BIND_PROVIDER_URL: &str = crate::account::BIND_PROVIDER_URL;
pub const ACCOUNTS_URL: &str = crate::account::ACCOUNTS_ROOT;
pub const WEBSITE_URL: &str = "https://www.korvexor.com/";
pub const TERMS_URL: &str = "https://www.korvexor.com/zh/terms/";
pub const PRIVACY_URL: &str = "https://www.korvexor.com/zh/privacy/";
pub const REFUND_URL: &str = "https://www.korvexor.com/zh/refund/";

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

pub fn client_config_mode_label(automatic: bool, locale: Locale) -> &'static str {
    if automatic {
        locale.t("一键配置", "One-Click Setup")
    } else {
        locale.t("引导配置", "Guided Setup")
    }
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

pub fn format_tier_localized(tier: Option<&str>, locale: Locale) -> String {
    let raw = tier.unwrap_or("").trim();
    if raw.is_empty() {
        return "Korvexor".into();
    }
    match raw.to_ascii_lowercase().as_str() {
        "free" | "free_default" | "gateway_free_default" => locale.t("待激活", "Inactive").into(),
        "trial" | "trial_7d" | "gateway_trial_7d" => locale.t("7天体验卡", "7-Day Pass").into(),
        "byok" | "byok_30d" | "gateway_byok_30d" => locale.t("轻量月卡", "Lite Monthly").into(),
        "starter" | "starter_30d" | "gateway_starter_30d" => {
            locale.t("进阶月卡", "Pro Monthly").into()
        }
        "standard" | "std_monthly" | "gateway_std_monthly" | "pro" => {
            locale.t("旗舰月卡", "Max Monthly").into()
        }
        "enterprise" | "ent_monthly" | "gateway_ent_monthly" => {
            locale.t("企业定制", "Enterprise").into()
        }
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

pub fn format_tier(tier: Option<&str>) -> String {
    format_tier_localized(tier, Locale::ZhCn)
}

/// Resolves the localized plan display label for an account summary, preferring the
/// server-supplied `displayName` / `displayNameEn` from `/v1/desktop/summary` and falling
/// back to `format_tier_localized` when offline or talking to a legacy server.
pub fn resolve_account_plan_label(summary: &AccountSummary, locale: Locale) -> String {
    if summary.degraded {
        return locale.t("离线就绪", "Offline Ready").into();
    }
    if let Some(name) = summary.localized_plan_display_name(locale.is_en()) {
        return name.to_owned();
    }
    format_tier_localized(summary.tier.as_deref(), locale)
}

pub fn validate_register_inputs_localized(
    email: &str,
    password: &str,
    terms_accepted: bool,
    locale: Locale,
) -> Result<(String, String), String> {
    let email = validate_email(email)?;
    let password = validate_password(password)?;
    if !terms_accepted {
        return Err(locale
            .t(
                "请先阅读并同意《服务条款》和《隐私政策》",
                "Please read and agree to the Terms of Service and Privacy Policy first.",
            )
            .into());
    }
    Ok((email, password.to_owned()))
}

pub fn validate_register_inputs(
    email: &str,
    password: &str,
    terms_accepted: bool,
) -> Result<(String, String), String> {
    validate_register_inputs_localized(email, password, terms_accepted, Locale::ZhCn)
}

pub fn validate_verify_code(code: &str) -> Result<String, String> {
    account_validate_verify_code(code)
}

pub fn validate_login_inputs_localized(
    email: &str,
    password: &str,
    locale: Locale,
) -> Result<(String, String), String> {
    let email = validate_email(email)?;
    if password.is_empty() {
        return Err(locale.t("请输入密码", "Please enter your password.").into());
    }
    Ok((email, password.to_owned()))
}

#[allow(dead_code)]
pub fn validate_login_inputs(email: &str, password: &str) -> Result<(String, String), String> {
    validate_login_inputs_localized(email, password, Locale::ZhCn)
}

pub fn initial_client_state(client: Client) -> ClientState {
    let automatic = matches!(
        client,
        Client::Codex | Client::ClaudeCode | Client::OpenCode
    );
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
    pub fn default_success_label(self, locale: Locale) -> &'static str {
        match self {
            Self::Apply => locale.t("配置已保存", "Saved"),
            Self::TestInference => locale.t("连接正常", "Connected"),
            Self::Restart => locale.t("应用已重启", "Restarted"),
            Self::Restore => locale.t("配置已恢复", "Restored"),
            Self::ConfirmImport => locale.t("已确认导入", "Import Confirmed"),
            Self::ConfirmRestore => locale.t("已确认恢复", "Restore Confirmed"),
        }
    }

    pub fn in_progress_label(self, locale: Locale) -> &'static str {
        match self {
            Self::TestInference => locale.t("正在测试", "Testing"),
            _ => locale.t("正在处理", "Working"),
        }
    }

    pub fn in_progress_detail(self, locale: Locale) -> &'static str {
        match self {
            Self::TestInference => locale.t("正在测试连接…", "Testing connection…"),
            _ => "",
        }
    }

    pub fn error_label(self, locale: Locale) -> &'static str {
        match self {
            Self::TestInference => locale.t("连接异常", "Connection Error"),
            _ => locale.t("操作未完成", "Action Failed"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientNote {
    pub label: String,
    pub detail: String,
    pub error: bool,
    pub success: bool,
    pub official_download: bool,
}

impl ClientNote {
    pub fn info(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            error: false,
            success: false,
            official_download: false,
        }
    }

    pub fn success(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            error: false,
            success: true,
            official_download: false,
        }
    }

    pub fn error(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            error: true,
            success: false,
            official_download: false,
        }
    }
}

pub fn clamped_percent(done: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((done as u128 * 100) / (total as u128)).min(100) as u8
}

pub fn installer_note(install: &InstallProgress, locale: Locale) -> ClientNote {
    let failed = install.phase == "failed";
    let label = if failed {
        locale.t("下载未完成", "Download Failed").to_string()
    } else {
        let base = match install.phase.as_str() {
            "authorizing" => locale.t("准备下载", "Preparing"),
            "downloading" => locale.t("正在下载", "Downloading"),
            "verifying" => locale.t("校验文件", "Verifying"),
            "ready" => locale.t("下载完成", "Ready"),
            "cancelled" => locale.t("已取消", "Cancelled"),
            _ => locale.t("安装信息", "Installer"),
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
        success: false,
        official_download: failed,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceRoute {
    #[default]
    Clients,
    Installers,
    Diagnostics,
    Settings,
    Account,
}

impl WorkspaceRoute {
    pub const PRIMARY_NAV: [Self; 4] = [
        Self::Clients,
        Self::Installers,
        Self::Diagnostics,
        Self::Settings,
    ];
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
    pub submit_label: &'static str,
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
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct InlineKeyForm {
    pub input: String,
    pub reveal: bool,
    pub error: String,
}

impl fmt::Debug for InlineKeyForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InlineKeyForm")
            .field("input", &"[REDACTED]")
            .field("reveal", &self.reveal)
            .field("error", &self.error)
            .finish()
    }
}

impl InlineKeyForm {
    pub fn can_submit(&self, busy: bool, has_saved_key: bool) -> bool {
        !busy && (has_saved_key || !self.input.trim().is_empty())
    }

    pub fn submitted_key(&self) -> Option<String> {
        let trimmed = self.input.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub fn clear_secret(&mut self) {
        self.input.clear();
        self.reveal = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadEligibility {
    NotSignedIn,
    NoQuota,
    Eligible,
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
    pub quota_value: String,
    pub quota_sub: String,
    pub quota_warn: bool,
    pub saved_value: String,
    pub saved_sub: String,
    pub configured_value: String,
    pub configured_sub: String,
    pub trial_meter: Option<TrialMeterView>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AccountFormState {
    pub panel: AccountPanel,
    pub register_email: String,
    pub register_password: String,
    pub register_terms_accepted: bool,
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

impl fmt::Debug for AccountFormState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountFormState")
            .field("panel", &self.panel)
            .field("register_email", &self.register_email)
            .field("register_password", &"[REDACTED]")
            .field("register_terms_accepted", &self.register_terms_accepted)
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

impl Default for AccountFormState {
    fn default() -> Self {
        Self::new(AccountPanel::Login, String::new())
    }
}

impl AccountFormState {
    pub fn new(panel: AccountPanel, verify_email: String) -> Self {
        Self {
            panel,
            register_email: String::new(),
            register_password: String::new(),
            register_terms_accepted: false,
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
pub enum InlineConfirm {
    Restart(Client),
    Restore(Client),
    Logout,
    InstallUpdate(String),
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct CdkRedeemState {
    pub code_input: String,
    pub busy: bool,
    pub feedback_ok: Option<String>,
    pub feedback_warn: Option<String>,
    pub feedback_err: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CursorSetupState {
    pub guide: CursorSetupGuide,
    pub raw_key: Option<String>,
    pub copied_field: Option<&'static str>,
    pub error: String,
}

impl Default for CursorSetupState {
    fn default() -> Self {
        Self {
            guide: default_cursor_setup_guide(),
            raw_key: None,
            copied_field: None,
            error: String::new(),
        }
    }
}

impl fmt::Debug for CursorSetupState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CursorSetupState")
            .field("guide", &self.guide)
            .field("raw_key", &self.raw_key.as_ref().map(|_| "[REDACTED]"))
            .field("copied_field", &self.copied_field)
            .field("error", &self.error)
            .finish()
    }
}

impl CursorSetupState {
    pub fn clear_secret(&mut self) {
        if let Some(secret) = &mut self.raw_key {
            secret.clear();
        }
        self.raw_key = None;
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticUploadModalState {
    pub open: bool,
    pub loading_preview: bool,
    pub uploading: bool,
    pub preview: Option<DiagnosticReportPreview>,
    pub uploaded: Option<DiagnosticReportUploadResult>,
    pub error: Option<String>,
    pub copied_id: bool,
}

pub struct AppModel {
    pub sandbox: bool,
    pub locale: Locale,
    pub app_version: String,
    pub data_dir_display: String,
    pub status_loaded: bool,
    pub active_route: WorkspaceRoute,
    pub guest_welcome_dismissed: bool,
    pub account_opened_from_welcome: bool,
    pub post_login_route: Option<WorkspaceRoute>,

    pub selected_client: Client,
    pub client_key_forms: [InlineKeyForm; Client::COUNT],
    pub manual_key_expanded: [bool; Client::COUNT],
    pub cursor_setup: CursorSetupState,
    pub claude_path_copied: bool,
    pub pending_confirm: Option<InlineConfirm>,

    pub account_form: AccountFormState,
    pub oidc_pending: bool,
    pub oidc_error: Option<String>,
    pub cdk_redeem: CdkRedeemState,
    pub diagnostics: [Option<DiagnosticEntry>; Client::COUNT],
    pub diagnostics_running: bool,
    pub diagnostic_upload: DiagnosticUploadModalState,
    pub clients: [ClientState; Client::COUNT],
    pub account: AccountSummary,
    pub installs: [Option<InstallProgress>; Client::COUNT],
    pub notes: [Option<ClientNote>; Client::COUNT],
    pub busy: bool,
    pub account_loading: bool,

    pub settings: AppSettings,
    pub settings_loaded: bool,
    pub settings_feedback: Option<(String, bool)>,
    pub autostart_status: AutostartStatus,
    pub update_state: UpdateUiState,
    pub update_status: String,
    pub update_status_error: bool,

    pub global_status: String,
    pub global_status_error: bool,
    pub last_auto_refresh_unix: u64,
    pub pending_verify_email: String,
    pub pending_web_login_url: String,
    pub resend_seconds: u32,
}

impl Default for AppModel {
    fn default() -> Self {
        Self {
            sandbox: false,
            locale: Locale::ZhCn,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir_display: String::new(),
            status_loaded: false,
            active_route: WorkspaceRoute::Clients,
            guest_welcome_dismissed: true,
            account_opened_from_welcome: false,
            post_login_route: None,

            selected_client: Client::Codex,
            client_key_forms: std::array::from_fn(|_| InlineKeyForm::default()),
            manual_key_expanded: [false; Client::COUNT],
            cursor_setup: CursorSetupState::default(),
            claude_path_copied: false,
            pending_confirm: None,

            account_form: AccountFormState::default(),
            oidc_pending: false,
            oidc_error: None,
            cdk_redeem: CdkRedeemState::default(),
            diagnostics: std::array::from_fn(|_| None),
            diagnostics_running: false,
            diagnostic_upload: DiagnosticUploadModalState::default(),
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

            settings: AppSettings::default(),
            settings_loaded: false,
            settings_feedback: None,
            autostart_status: AutostartStatus::Unavailable("正在检查开机启动状态…".into()),
            update_state: UpdateUiState::Idle {
                last_checked_unix: 0,
            },
            update_status: String::new(),
            update_status_error: false,

            global_status: String::new(),
            global_status_error: false,
            last_auto_refresh_unix: 0,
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

    pub fn any_client_configured(&self) -> bool {
        self.clients.iter().any(|c| {
            c.configured
                || non_empty_opt(c.key_mask.as_deref()).is_some()
                || non_empty_opt(c.profile_path.as_deref()).is_some()
        })
    }

    pub fn begin_diagnostic_report_preview(&mut self) {
        self.diagnostic_upload = DiagnosticUploadModalState {
            open: true,
            loading_preview: true,
            uploading: false,
            preview: None,
            uploaded: None,
            error: None,
            copied_id: false,
        };
    }

    pub fn apply_diagnostic_report_preview(
        &mut self,
        result: Result<DiagnosticReportPreview, String>,
    ) {
        self.diagnostic_upload.loading_preview = false;
        match result {
            Ok(preview) => {
                self.diagnostic_upload.preview = Some(preview);
                self.diagnostic_upload.error = None;
            }
            Err(err) => {
                self.diagnostic_upload.preview = None;
                self.diagnostic_upload.error = Some(err);
            }
        }
    }

    pub fn begin_diagnostic_report_upload(&mut self) {
        self.diagnostic_upload.uploading = true;
        self.diagnostic_upload.error = None;
        self.diagnostic_upload.uploaded = None;
        self.diagnostic_upload.copied_id = false;
    }

    pub fn apply_diagnostic_report_uploaded(
        &mut self,
        result: Result<DiagnosticReportUploadResult, String>,
    ) {
        self.diagnostic_upload.uploading = false;
        match result {
            Ok(uploaded) => {
                let id = uploaded.report_id.clone();
                self.diagnostic_upload.uploaded = Some(uploaded);
                self.diagnostic_upload.error = None;
                self.global_status = if self.locale.is_en() {
                    format!("Diagnostic report uploaded (ID: {id})")
                } else {
                    format!("诊断报告已上传（编号：{id}）")
                };
                self.global_status_error = false;
            }
            Err(err) => {
                self.diagnostic_upload.error = Some(err);
            }
        }
    }

    pub fn close_diagnostic_upload_modal(&mut self) {
        self.diagnostic_upload = DiagnosticUploadModalState::default();
    }

    pub fn apply_diagnostic_events_cleared(&mut self, result: Result<usize, String>) {
        match result {
            Ok(count) => {
                let msg = if self.locale.is_en() {
                    format!("Cleared {count} local error log(s).")
                } else {
                    format!("已清除 {count} 条本地错误日志。")
                };
                self.settings_feedback = Some((msg.clone(), false));
                self.global_status = msg;
                self.global_status_error = false;
            }
            Err(err) => {
                self.settings_feedback = Some((err.clone(), true));
                self.global_status = err;
                self.global_status_error = true;
            }
        }
    }

    /// Synchronously hydrates initial local state before Frame 1 so startup renders the final
    /// unified workspace layout immediately with zero splash or layout flash.
    pub fn apply_startup_hydration(
        &mut self,
        sandbox: bool,
        settings: AppSettings,
        autostart: AutostartStatus,
        cached_email: Option<String>,
        data_dir_display: String,
    ) {
        self.sandbox = sandbox;
        self.settings = settings.normalized();
        self.locale = self.settings.effective_locale();
        self.settings_loaded = true;
        self.autostart_status = autostart;
        self.data_dir_display = data_dir_display;
        self.guest_welcome_dismissed = true;
        self.account_opened_from_welcome = false;
        if let Some(email) = cached_email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
        {
            self.account = AccountSummary::basic_fallback(email);
            self.account_form.panel = AccountPanel::Profile;
        }
    }

    /// Unified Left-Right Workspace shell is always rendered from Frame 1 to guarantee zero
    /// Welcome -> Workspace chrome switching or startup layout flash.
    pub fn show_welcome_stage(&self) -> bool {
        false
    }

    pub fn dismiss_welcome_as_guest(&mut self) {
        self.guest_welcome_dismissed = true;
        self.account_opened_from_welcome = false;
        self.navigate_to(WorkspaceRoute::Clients);
    }

    pub fn return_to_welcome_if_eligible(&mut self) {
        self.account_opened_from_welcome = false;
        self.account_form.clear_secrets();
        self.account_form.clear_notices();
        self.pending_confirm = None;
        self.navigate_to(WorkspaceRoute::Clients);
    }

    pub fn navigate_to(&mut self, route: WorkspaceRoute) {
        if self.active_route != route {
            if self.active_route == WorkspaceRoute::Account {
                self.account_form.clear_secrets();
                self.resend_seconds = 0;
            }
            if self.active_route == WorkspaceRoute::Clients {
                self.cursor_setup.clear_secret();
            }
            self.pending_confirm = None;
        }
        if route != WorkspaceRoute::Account {
            self.account_opened_from_welcome = false;
        }
        self.active_route = route;
    }

    pub fn select_client(&mut self, client: Client) {
        if self.selected_client != client {
            if self.selected_client == Client::Cursor {
                self.cursor_setup.clear_secret();
            }
            self.pending_confirm = None;
            self.claude_path_copied = false;
            self.selected_client = client;
        }
    }

    pub fn open_account_view(
        &mut self,
        panel: AccountPanel,
        from_welcome: bool,
        post_login_route: Option<WorkspaceRoute>,
    ) {
        if post_login_route.is_some() {
            self.post_login_route = post_login_route;
        }
        let effective = if self.account.signed_in {
            AccountPanel::Profile
        } else {
            panel
        };
        if self.account_form.panel != effective {
            self.account_form.switch_panel(effective);
        } else {
            self.account_form.clear_notices();
        }
        self.oidc_error = None;
        if !self.pending_verify_email.trim().is_empty()
            && self.account_form.verify_email.trim().is_empty()
        {
            self.account_form.verify_email = self.pending_verify_email.clone();
        }
        self.account_opened_from_welcome = from_welcome && !self.account.signed_in;
        self.pending_confirm = None;
        self.active_route = WorkspaceRoute::Account;
    }

    pub fn should_show_claude_desktop_card(&self) -> bool {
        let claude = self.client_state(Client::Claude);
        self.settings.show_claude_desktop
            || claude.installed
            || claude.configured
            || claude.key_mask.is_some()
            || claude.profile_path.is_some()
    }

    pub fn visible_clients(&self) -> Vec<Client> {
        let mut list = Client::PRIMARY_CODING.to_vec();
        if self.should_show_claude_desktop_card() {
            list.push(Client::Claude);
        }
        list
    }

    pub fn configured_primary_count(&self) -> usize {
        Client::PRIMARY_CODING
            .iter()
            .filter(|&&c| self.client_state(c).configured)
            .count()
    }

    pub fn configured_counts(&self) -> (usize, usize) {
        let visible = self.visible_clients();
        let configured = visible
            .iter()
            .filter(|&&c| self.client_state(c).configured)
            .count();
        (configured, visible.len())
    }

    pub fn active_installer_download_count(&self) -> usize {
        self.installs
            .iter()
            .flatten()
            .filter(|p| {
                matches!(
                    p.phase.as_str(),
                    "authorizing" | "downloading" | "verifying"
                )
            })
            .count()
    }

    pub fn quota_needs_attention(&self) -> bool {
        let s = &self.account;
        s.signed_in
            && !s.degraded
            && (s.workspace_mode == "setup_required"
                || (s.trial_exhausted && s.workspace_mode != "byok")
                || (s.workspace_mode == "trial" && s.trial_remaining_tokens == 0))
    }

    pub fn ready_update_version(&self) -> Option<&str> {
        if let UpdateUiState::ReadyToInstall { staged } = &self.update_state
            && !self.settings.is_version_skipped(&staged.version)
        {
            return Some(staged.version.as_str());
        }
        None
    }

    pub fn has_unskipped_update_notice(&self) -> bool {
        match &self.update_state {
            UpdateUiState::ReadyToInstall { staged } => {
                !self.settings.is_version_skipped(&staged.version)
            }
            UpdateUiState::Available { update } => {
                !self.settings.is_version_skipped(&update.version)
            }
            _ => false,
        }
    }

    pub fn should_auto_download_update(&self, update: &PendingUpdate) -> bool {
        self.settings.auto_download_updates && !self.settings.is_version_skipped(&update.version)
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
        self.account_opened_from_welcome = false;
        self.apply_account_summary(summary);
        let target = self
            .post_login_route
            .take()
            .unwrap_or(WorkspaceRoute::Clients);
        self.navigate_to(target);
    }

    pub fn apply_oidc_login_error(&mut self, error: impl Into<String>) {
        self.oidc_pending = false;
        self.oidc_error = Some(error.into());
    }

    pub fn clear_oidc_error(&mut self) {
        self.oidc_error = None;
    }

    pub fn begin_cdk_redeem(&mut self) {
        self.cdk_redeem.busy = true;
        self.cdk_redeem.feedback_ok = None;
        self.cdk_redeem.feedback_warn = None;
        self.cdk_redeem.feedback_err = None;
    }

    pub fn apply_cdk_redeem_success(&mut self, outcome: RedeemOutcome) {
        self.cdk_redeem.busy = false;
        self.cdk_redeem.code_input.clear();
        self.cdk_redeem.feedback_err = None;
        self.cdk_redeem.feedback_warn =
            format_redeem_warning(outcome.trial_grant_skipped_reason.as_deref());
        self.cdk_redeem.feedback_ok = Some(outcome.message);
        self.apply_account_summary(outcome.summary);
    }

    pub fn apply_cdk_redeem_error(&mut self, error: impl Into<String>) {
        self.cdk_redeem.busy = false;
        self.cdk_redeem.feedback_ok = None;
        self.cdk_redeem.feedback_warn = None;
        self.cdk_redeem.feedback_err = Some(error.into());
    }

    pub fn apply_cdk_redeem_error_with_session(
        &mut self,
        error: impl Into<String>,
        session_expired: bool,
    ) {
        if session_expired {
            self.apply_account_summary(AccountSummary::signed_out());
        }
        self.apply_cdk_redeem_error(error);
    }

    pub fn begin_all_diagnostics(&mut self) {
        self.diagnostics_running = true;
        self.busy = true;
        self.diagnostics = std::array::from_fn(|_| None);
    }

    pub fn record_diagnostic_result(&mut self, client: Client, result: Result<Action, String>) {
        let loc = self.locale;
        let entry = match result {
            Ok(action) => DiagnosticEntry {
                client,
                ok: true,
                status_label: loc.t("连接正常", "Connected").into(),
                latency_ms: action.latency_ms,
                model: action.model,
                detail: action.message,
            },
            Err(error) => DiagnosticEntry {
                client,
                ok: false,
                status_label: loc.t("连接异常", "Error").into(),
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

    pub fn profile_upgrade_url(&self) -> String {
        let s = &self.account;
        if s.trial_exhausted || s.workspace_mode == "setup_required" {
            first_non_empty(&[&s.bind_provider_url, &s.upgrade_url], BIND_PROVIDER_URL)
        } else {
            first_non_empty(&[&s.upgrade_url, &s.bind_provider_url], UPGRADE_URL)
        }
    }

    pub fn download_eligibility(&self) -> DownloadEligibility {
        let s = &self.account;
        if !s.signed_in {
            return DownloadEligibility::NotSignedIn;
        }
        let has_trial_quota =
            s.trial_provisioned && s.trial_remaining_tokens > 0 && !s.trial_exhausted;
        if !s.degraded && !s.call_ready && s.workspace_mode != "byok" && !has_trial_quota {
            return DownloadEligibility::NoQuota;
        }
        DownloadEligibility::Eligible
    }

    pub fn resend_button_label(&self) -> String {
        if self.resend_seconds > 0 {
            if self.locale.is_en() {
                format!("Resend in {}s", self.resend_seconds)
            } else {
                format!("{}s 后重发", self.resend_seconds)
            }
        } else {
            self.locale.t("重新发送验证码", "Resend Code").into()
        }
    }

    pub fn can_resend_code(&self) -> bool {
        !self.busy
            && !self.account_loading
            && self.resend_seconds == 0
            && !self.pending_verify_email.trim().is_empty()
    }

    pub fn account_profile_view(&self) -> AccountProfileView {
        let s = &self.account;
        let loc = self.locale;
        let email = non_empty_opt(s.email.as_deref()).unwrap_or("—").to_owned();
        let workspace = non_empty_opt(s.tenant_name.as_deref())
            .unwrap_or(if s.degraded {
                loc.t("离线就绪", "Offline Ready")
            } else {
                loc.t("默认工作区", "Default Workspace")
            })
            .to_owned();
        let tier = resolve_account_plan_label(s, loc);
        let usage_30d = if s.degraded {
            loc.t("暂无法同步额度", "Unable to sync quota").into()
        } else if s.requests_30d > 0 {
            if loc.is_en() {
                format!(
                    "{} reqs · {} tokens saved",
                    format_number(s.requests_30d),
                    format_number(s.saved_tokens_30d)
                )
            } else {
                format!(
                    "{} 次 · 省 {} Token",
                    format_number(s.requests_30d),
                    format_number(s.saved_tokens_30d)
                )
            }
        } else {
            loc.t("近 30 天暂无调用", "No usage in last 30 days").into()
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

        let expiry_date = s
            .subscription_ends_at
            .as_deref()
            .or(s.trial_expire_at.as_deref())
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(|d| {
                if d.len() >= 10
                    && d.as_bytes().get(4) == Some(&b'-')
                    && d.as_bytes().get(7) == Some(&b'-')
                {
                    &d[..10]
                } else {
                    d
                }
            });

        let (quota_value, quota_sub, quota_warn) = if s.degraded {
            (
                loc.t("离线就绪", "Offline Ready").to_owned(),
                loc.t("暂无法同步额度", "Unable to sync quota").to_owned(),
                false,
            )
        } else if show_trial {
            let exhausted = s.trial_exhausted || s.trial_remaining_tokens == 0;
            let val = if exhausted {
                loc.t("额度已用完", "Exhausted").to_owned()
            } else {
                format!("{} Token", format_number(s.trial_remaining_tokens))
            };
            let sub = if let Some(exp) = expiry_date {
                if loc.is_en() {
                    format!("Valid until {exp}")
                } else {
                    format!("有效期至 {exp}")
                }
            } else if loc.is_en() {
                format!("of {} Token", format_number(s.trial_total_tokens))
            } else {
                format!("总额度 {} Token", format_number(s.trial_total_tokens))
            };
            (val, sub, exhausted)
        } else if s.workspace_mode == "byok" {
            let sub = if let Some(exp) = expiry_date {
                if loc.is_en() {
                    format!("Valid until {exp}")
                } else {
                    format!("有效期至 {exp}")
                }
            } else {
                loc.t("已绑定自有模型 Key", "Own model key active")
                    .to_owned()
            };
            (loc.t("自有 Key 不限额", "Own Key").to_owned(), sub, false)
        } else if s.workspace_mode == "setup_required" {
            (
                loc.t("待激活", "Inactive").to_owned(),
                loc.t(
                    "兑换下方激活码即可开始使用",
                    "Redeem a code below to activate",
                )
                .to_owned(),
                true,
            )
        } else {
            let sub = if let Some(exp) = expiry_date {
                if loc.is_en() {
                    format!("Valid until {exp}")
                } else {
                    format!("有效期至 {exp}")
                }
            } else {
                tier.clone()
            };
            (loc.t("正常可用", "Active").to_owned(), sub, false)
        };

        let (saved_value, saved_sub) = if s.degraded {
            (
                "—".to_owned(),
                loc.t("暂无法同步额度", "Unable to sync quota").to_owned(),
            )
        } else if s.requests_30d > 0 {
            let val = format!("{} Token", format_number(s.saved_tokens_30d));
            let sub = if loc.is_en() {
                format!(
                    "{} reqs · {}% saved",
                    format_number(s.requests_30d),
                    format_percent(s.saved_pct_30d)
                )
            } else {
                format!(
                    "共 {} 次调用 · 省 {}%",
                    format_number(s.requests_30d),
                    format_percent(s.saved_pct_30d)
                )
            };
            (val, sub)
        } else {
            (
                "0 Token".to_owned(),
                loc.t("近 30 天暂无调用", "No usage in last 30 days")
                    .to_owned(),
            )
        };

        let (configured_cnt, visible_total) = self.configured_counts();
        let configured_value = format!("{configured_cnt} / {visible_total}");
        let configured_sub = if configured_cnt > 0 {
            loc.t("已接入 Korvexor 网关", "Connected to Korvexor")
                .to_owned()
        } else {
            loc.t("前往「客户端」一键配置", "Configure in Clients")
                .to_owned()
        };

        AccountProfileView {
            email,
            workspace,
            tier,
            usage_30d,
            quota_value,
            quota_sub,
            quota_warn,
            saved_value,
            saved_sub,
            configured_value,
            configured_sub,
            trial_meter,
        }
    }

    pub fn card_note(&self, client: Client) -> Option<ClientNote> {
        let idx = client_index(client);
        let info = &self.clients[idx];
        let loc = self.locale;
        if info.configuration_state == "import_pending" {
            let detail = if matches!(client, Client::Cursor) {
                loc.t(
                    "请在 Cursor Settings → Models 添加 korvexor/auto，并填入 Base URL（含 /v1）与 API Key，完成后点击确认。",
                    "Add korvexor/auto in Cursor Settings → Models, paste Base URL (/v1) & API Key, then click Done.",
                )
            } else {
                loc.t(
                    "在 Claude Desktop 的第三方模型设置中导入配置文件，然后重新打开应用。",
                    "Import the generated profile in Claude Desktop third-party model settings, then relaunch.",
                )
            };
            return Some(ClientNote::info(
                if matches!(client, Client::Cursor) {
                    loc.t("配置引导", "Setup Guide")
                } else {
                    loc.t("导入配置", "Import Profile")
                },
                detail,
            ));
        }
        if info.configuration_state == "restore_confirmation" {
            let detail = if matches!(client, Client::Cursor) {
                loc.t(
                    "在 Cursor Settings → Models 关闭 Override OpenAI Base URL，然后确认恢复以清理已保存的 Key。",
                    "Disable Override OpenAI Base URL in Cursor Settings → Models, then confirm restore to clear the saved key.",
                )
            } else {
                loc.t(
                    "在 Claude Desktop 切回原配置并重新打开，然后确认恢复。",
                    "Switch back to official settings in Claude Desktop and relaunch, then confirm restore.",
                )
            };
            return Some(ClientNote::info(
                loc.t("确认恢复", "Confirm Restore"),
                detail,
            ));
        }
        if let Some(note) = &self.notes[idx] {
            return Some(note.clone());
        }
        if let Some(install) = &self.installs[idx] {
            return Some(installer_note(install, loc));
        }
        if let Some(err) = non_empty_opt(info.error.as_deref()) {
            return Some(ClientNote::error(loc.t("需要检查", "Needs Attention"), err));
        }
        None
    }

    pub fn client_card_view(&self, client: Client) -> ClientCardView {
        let idx = client_index(client);
        let info = &self.clients[idx];
        let loc = self.locale;
        let has_key_mask = non_empty_opt(info.key_mask.as_deref()).is_some();
        let has_profile = non_empty_opt(info.profile_path.as_deref()).is_some();
        let has_error = non_empty_opt(info.error.as_deref()).is_some();

        let (badge_text, badge_tone) = if !self.status_loaded {
            (loc.t("正在检测", "Checking"), BadgeTone::Neutral)
        } else {
            let is_configured = info.configuration_state != "configuration_pending"
                && info.configuration_state != "import_pending"
                && info.configuration_state != "restore_confirmation"
                && info.configuration_state != "restore_pending"
                && info.configuration_state != "conflict"
                && info.restart_state != "pending"
                && !has_error
                && info.configured;
            let text = match info.configuration_state {
                "configuration_pending" => loc.t("配置待完成", "Pending"),
                "import_pending" => loc.t("等待导入", "Import Pending"),
                "restore_confirmation" => loc.t("等待确认恢复", "Confirm Restore"),
                "restore_pending" => loc.t("恢复待完成", "Restore Pending"),
                "conflict" => loc.t("配置冲突", "Conflict"),
                _ if info.restart_state == "pending" => loc.t("待重启", "Restart Required"),
                _ if has_error => loc.t("配置需检查", "Needs Check"),
                _ if info.configured => loc.t("已配置", "Configured"),
                _ if has_profile => loc.t("等待导入", "Import Pending"),
                _ if info.installed => loc.t("未配置", "Not Configured"),
                _ => loc.t("未安装", "Not Installed"),
            };
            let tone = if is_configured {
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
            if has_key_mask {
                loc.t("更新", "Update")
            } else {
                loc.t("保存", "Save")
            }
        } else if has_key_mask {
            loc.t("应用", "Apply")
        } else {
            loc.t("配置", "Configure")
        };
        let submit_label = if info.automatic && info.supports_restart {
            loc.t("保存重启", "Save & Restart")
        } else if info.automatic {
            loc.t("应用", "Apply")
        } else if matches!(client, Client::Cursor) {
            loc.t("保存", "Save")
        } else {
            loc.t("生成配置", "Generate Profile")
        };

        let install = self.installs[idx].as_ref();
        let active_cancel =
            install.is_some_and(|i| matches!(i.phase.as_str(), "authorizing" | "downloading"));
        let show_open_installer = install.is_some_and(|i| i.phase == "ready");
        let note = self.card_note(client);
        let can_configure_without_install = matches!(client, Client::ClaudeCode | Client::OpenCode);

        ClientCardView {
            client,
            display_name: client_display_name(client),
            short_name: client_short_name(client),
            protocol_label: client_protocol_label(client),
            config_mode_label: client_config_mode_label(info.automatic, loc),
            version: info.version.clone(),
            key_mask: info.key_mask.clone(),
            model_badge,
            badge_text,
            badge_tone,
            apply_label,
            submit_label,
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
            can_restore: !self.busy
                && (info.configured || has_profile || has_error || has_key_mask),
            can_prepare_installer: !self.busy
                && !self.sandbox
                && info.supports_relay_installer
                && self.download_eligibility() == DownloadEligibility::Eligible,
            show_cancel_installer: active_cancel,
            can_cancel_installer: active_cancel,
            show_open_installer,
            can_open_installer: !self.busy && show_open_installer,
            can_official_download: !self.busy,
            note,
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

    /// Non-intrusive background refresh handler: updates client detection states and optional
    /// account summary WITHOUT clearing unsaved key inputs, client notes, or active status toasts.
    pub fn apply_auto_refresh(
        &mut self,
        status: Status,
        account: Option<AccountSummary>,
        completed_at_unix: u64,
    ) {
        self.sandbox = status.sandbox;
        for state in status.clients {
            let idx = client_index(state.client);
            self.clients[idx] = state;
        }
        self.status_loaded = true;
        if completed_at_unix > 0 {
            self.last_auto_refresh_unix = completed_at_unix;
        }
        if let Some(summary) = account
            && !self.account_loading
            && !self.oidc_pending
        {
            if summary.signed_in {
                self.account = summary;
                self.pending_verify_email.clear();
                self.account_opened_from_welcome = false;
                self.account_form.panel = AccountPanel::Profile;
            } else if self.account.signed_in {
                self.account = summary;
                if self.account_form.panel == AccountPanel::Profile {
                    self.account_form.panel = AccountPanel::Login;
                }
            } else {
                self.account = summary;
            }
        }
    }

    pub fn format_last_refresh_label(&self, now_unix: u64) -> Option<String> {
        if self.last_auto_refresh_unix == 0 {
            return None;
        }
        let elapsed = now_unix.saturating_sub(self.last_auto_refresh_unix);
        if self.locale.is_en() {
            if elapsed < 60 {
                Some("Auto-check · Just now".into())
            } else if elapsed < 3600 {
                Some(format!("Auto-check · {}m ago", elapsed / 60))
            } else {
                Some(format!("Auto-check · {}h ago", elapsed / 3600))
            }
        } else if elapsed < 60 {
            Some("自动检测 · 刚刚".into())
        } else if elapsed < 3600 {
            Some(format!("自动检测 · {} 分钟前", elapsed / 60))
        } else {
            Some(format!("自动检测 · {} 小时前", elapsed / 3600))
        }
    }

    pub fn apply_status_error(&mut self, error: impl AsRef<str>) {
        self.global_status = if self.locale.is_en() {
            format!("Status refresh failed · {}", error.as_ref())
        } else {
            format!("刷新状态失败 · {}", error.as_ref())
        };
        self.global_status_error = true;
    }

    pub fn begin_client_operation(&mut self, client: Client, operation: ClientOperation) {
        let idx = client_index(client);
        let loc = self.locale;
        self.busy = true;
        self.pending_confirm = None;
        self.notes[idx] = Some(ClientNote::info(
            operation.in_progress_label(loc),
            operation.in_progress_detail(loc),
        ));
        self.client_key_forms[idx].error.clear();
        if client == Client::Cursor {
            self.cursor_setup.error.clear();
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
        let loc = self.locale;
        self.busy = false;
        self.notes[idx] = Some(ClientNote::error(operation.error_label(loc), &message));
        if operation == ClientOperation::Apply {
            self.client_key_forms[idx].error = message.clone();
        }
        if client == Client::Cursor {
            self.cursor_setup.error = message;
        }
    }

    pub fn apply_client_action(
        &mut self,
        client: Client,
        operation: ClientOperation,
        action: Action,
    ) {
        let idx = client_index(client);
        let loc = self.locale;
        let is_error = matches!(action.state, "rejected" | "model_unavailable" | "error");
        let label = if is_error {
            operation.error_label(loc)
        } else {
            match action.state {
                "restored" => loc.t("配置已恢复", "Restored"),
                "import" => loc.t("导入配置", "Import Profile"),
                "restore_confirmation" => loc.t("确认恢复", "Confirm Restore"),
                "restart_pending" => loc.t("待重启", "Restart Required"),
                _ => operation.default_success_label(loc),
            }
        };
        let is_test_success = !is_error
            && (action.state == "inference_verified"
                || (operation == ClientOperation::TestInference && action.state == "simulated"));
        let detail = if is_error
            || is_test_success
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
            success: is_test_success,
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
            self.client_key_forms[idx].clear_secret();
            self.client_key_forms[idx].error.clear();
            self.select_client(Client::Cursor);
        } else if action.state == "import" {
            self.clients[idx].configuration_state = "import_pending";
            if action.profile_path.is_some() {
                self.clients[idx].profile_path = action.profile_path;
            }
            self.client_key_forms[idx].clear_secret();
            self.client_key_forms[idx].error.clear();
            self.select_client(client);
        } else if action.state == "restore_confirmation" {
            self.clients[idx].configuration_state = "restore_confirmation";
            self.select_client(client);
        } else if !is_error {
            self.client_key_forms[idx].clear_secret();
            self.client_key_forms[idx].error.clear();
            if client == Client::Cursor {
                self.cursor_setup.error.clear();
            }
        }
        if !is_error {
            self.global_status.clear();
            self.global_status_error = false;
        }
    }

    pub fn apply_auto_apply_outcome(&mut self, outcome: AutoApplyOutcome) {
        self.apply_account_summary(outcome.summary);
        let loc = self.locale;
        let mut focus_client = None;
        let mut first_error: Option<(Client, String)> = None;
        for item in outcome.applied {
            let idx = client_index(item.client);
            self.client_key_forms[idx].clear_secret();
            self.client_key_forms[idx].error.clear();
            match item.state.as_str() {
                "error" => {
                    let msg = if item.message.trim().is_empty() {
                        loc.t("自动配置失败", "Auto-configuration failed")
                            .to_owned()
                    } else {
                        item.message
                    };
                    self.notes[idx] = Some(ClientNote::error(
                        loc.t("操作未完成", "Action Failed"),
                        &msg,
                    ));
                    self.client_key_forms[idx].error = msg.clone();
                    if first_error.is_none() {
                        first_error = Some((item.client, msg));
                    }
                }
                "restart_pending" => {
                    self.notes[idx] = Some(ClientNote::info(
                        loc.t("待重启", "Restart Required"),
                        item.message,
                    ));
                    self.clients[idx].restart_state = "pending";
                }
                "cursor_setup" => {
                    self.notes[idx] = Some(ClientNote::info(
                        loc.t("配置引导", "Setup Guide"),
                        item.message,
                    ));
                    self.clients[idx].configuration_state = "import_pending";
                    if focus_client.is_none() {
                        focus_client = Some(Client::Cursor);
                    }
                }
                "import" => {
                    self.notes[idx] = Some(ClientNote::info(
                        loc.t("导入配置", "Import Profile"),
                        item.message,
                    ));
                    self.clients[idx].configuration_state = "import_pending";
                    if item.profile_path.is_some() {
                        self.clients[idx].profile_path = item.profile_path;
                    }
                    if focus_client.is_none() {
                        focus_client = Some(item.client);
                    }
                }
                state => {
                    self.notes[idx] = Some(ClientNote::info(loc.t("配置已保存", "Saved"), ""));
                    if state == "restarted" {
                        self.clients[idx].restart_state = "completed";
                    }
                }
            }
        }
        if let Some(client) = focus_client {
            self.select_client(client);
            self.navigate_to(WorkspaceRoute::Clients);
        } else if let Some((client, item_msg)) = first_error {
            let detail = if outcome.message.trim().is_empty() {
                item_msg
            } else {
                outcome.message
            };
            self.select_client(client);
            self.global_status = detail;
            self.global_status_error = true;
        } else if !outcome.message.trim().is_empty() {
            self.global_status = outcome.message;
            self.global_status_error = false;
        }
    }

    pub fn apply_account_summary(&mut self, summary: AccountSummary) {
        self.account = summary;
        self.resend_seconds = 0;
        if self.account.signed_in {
            self.oidc_error = None;
            self.pending_verify_email.clear();
            self.account_opened_from_welcome = false;
            self.account_form.panel = AccountPanel::Profile;
            self.account_form.clear_secrets();
            self.account_form.clear_notices();
        } else if self.account_form.panel == AccountPanel::Profile {
            self.account_form.panel = AccountPanel::Login;
            self.account_form.clear_secrets();
            self.account_form.clear_notices();
        }
    }

    pub fn apply_account_error(&mut self, error: impl Into<String>) {
        let message = error.into();
        self.account_loading = false;
        if self.active_route == WorkspaceRoute::Account {
            self.account_form.clear_notices();
            self.account_form.error = message;
        } else {
            self.global_status = message;
            self.global_status_error = true;
        }
    }

    pub fn apply_logout_success(&mut self, summary: AccountSummary) {
        self.account_loading = false;
        self.oidc_error = None;
        self.account = summary;
        self.resend_seconds = 0;
        self.pending_verify_email.clear();
        self.pending_confirm = None;
        self.cursor_setup.clear_secret();
        self.account_form.clear_secrets();
        self.account_form.clear_notices();
        self.account_form.panel = AccountPanel::Login;
        self.account_opened_from_welcome = false;
        self.global_status = self.locale.t("已退出登录", "Signed out").into();
        self.global_status_error = false;
    }

    pub fn apply_register_response(&mut self, email: String, response: RegisterResponse) {
        let loc = self.locale;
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
                    loc.t("未收到验证码？", "Didn't receive the code?")
                        .to_owned()
                } else {
                    response.message
                };
                self.account_form.clear_secrets();
                self.account_form.clear_notices();
                self.account_form.verify_email = target_email;
                self.account_form.verify_hint = hint;
                self.account_form.panel = AccountPanel::Verify;
                self.active_route = WorkspaceRoute::Account;
            }
            "email_exists" => {
                let msg = if response.message.trim().is_empty() {
                    loc.t(
                        "该邮箱已注册，请直接登录",
                        "This email is already registered. Please sign in.",
                    )
                    .to_owned()
                } else {
                    response.message
                };
                self.account_form.clear_notices();
                self.account_form.email_exists = true;
                self.account_form.error = msg;
                self.account_form.panel = AccountPanel::Register;
                self.active_route = WorkspaceRoute::Account;
            }
            "signed_in" | "verified_immediately" => {
                self.resend_seconds = 0;
                self.pending_verify_email.clear();
                self.account_opened_from_welcome = false;
                let summary = response.summary.unwrap_or_else(|| {
                    let target_email = if response.email.trim().is_empty() {
                        email.trim().to_owned()
                    } else {
                        response.email.trim().to_owned()
                    };
                    AccountSummary::basic_fallback(&target_email)
                });
                self.apply_account_summary(summary);
                let target = self
                    .post_login_route
                    .take()
                    .unwrap_or(WorkspaceRoute::Clients);
                self.navigate_to(target);
            }
            _ => {
                let msg = if response.message.trim().is_empty() {
                    loc.t("注册失败", "Registration failed").to_owned()
                } else {
                    response.message
                };
                self.account_form.clear_notices();
                self.account_form.error = msg;
                self.account_form.panel = AccountPanel::Register;
            }
        }
    }

    pub fn apply_verify_success(&mut self, summary: AccountSummary) {
        self.apply_account_summary(summary);
        let target = self
            .post_login_route
            .take()
            .unwrap_or(WorkspaceRoute::Clients);
        self.navigate_to(target);
    }

    pub fn account_back_to_register(&mut self) {
        if self.account_loading || self.busy {
            return;
        }
        self.resend_seconds = 0;
        let pending = self.pending_verify_email.clone();
        self.account_form.back_to_register(&pending);
    }

    pub fn apply_login_response(&mut self, response: LoginResponse) {
        let loc = self.locale;
        let form_login_email = self.account_form.login_email.trim().to_owned();
        match response.status.as_str() {
            "signed_in" => {
                let summary = response.summary.unwrap_or_else(|| {
                    let fallback_email = if !response.email.trim().is_empty() {
                        response.email.trim()
                    } else {
                        form_login_email.as_str()
                    };
                    AccountSummary::basic_fallback(fallback_email)
                });
                self.apply_account_summary(summary);
                let target = self
                    .post_login_route
                    .take()
                    .unwrap_or(WorkspaceRoute::Clients);
                self.navigate_to(target);
            }
            "turnstile_required" => {
                let url = non_empty_opt(response.web_login_url.as_deref())
                    .unwrap_or(ACCOUNTS_URL)
                    .to_owned();
                let msg = if response.message.trim().is_empty() {
                    loc.t(
                        "当前需要安全人机验证，请在浏览器完成登录。",
                        "Human verification is required. Please sign in via your browser.",
                    )
                    .to_owned()
                } else {
                    response.message
                };
                self.pending_web_login_url = url.clone();
                self.account_form.clear_secrets();
                self.account_form.clear_notices();
                self.account_form.turnstile_message = Some(msg);
                self.account_form.turnstile_url = Some(url);
                self.account_form.panel = AccountPanel::Login;
                self.active_route = WorkspaceRoute::Account;
            }
            "verify_required" | "verification_required" | "unverified" => {
                let target_email = if !response.email.trim().is_empty() {
                    response.email.trim().to_owned()
                } else if !form_login_email.is_empty() {
                    form_login_email
                } else {
                    self.pending_verify_email.trim().to_owned()
                };
                if !target_email.is_empty() {
                    self.pending_verify_email = target_email.clone();
                }
                self.resend_seconds = cooldown_seconds(response.retry_after_seconds.unwrap_or(60));
                let hint = if response.message.trim().is_empty() {
                    loc.t("请先完成邮箱验证", "Please verify your email first.")
                        .to_owned()
                } else {
                    response.message
                };
                self.account_form.clear_secrets();
                self.account_form.clear_notices();
                self.account_form.verify_email = target_email;
                self.account_form.verify_hint = hint;
                self.account_form.panel = AccountPanel::Verify;
                self.active_route = WorkspaceRoute::Account;
            }
            _ => {
                let msg = if response.message.trim().is_empty() {
                    loc.t("登录失败", "Sign in failed").to_owned()
                } else {
                    response.message
                };
                self.account_form.clear_notices();
                self.account_form.error = msg;
                self.account_form.panel = AccountPanel::Login;
            }
        }
    }

    pub fn apply_resend_response(&mut self, response: ResendResponse) {
        self.resend_seconds = cooldown_seconds(response.retry_after_seconds);
        let email = response.email.trim().to_owned();
        if !email.is_empty() {
            self.pending_verify_email = email;
        }
        self.account_form.error.clear();
        if !self.pending_verify_email.is_empty() {
            self.account_form.verify_email = self.pending_verify_email.clone();
        }
        if !response.message.trim().is_empty() {
            self.account_form.verify_hint = response.message;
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

    // ---- Settings & Autostart ----

    pub fn apply_settings_loaded(&mut self, settings: AppSettings, autostart: AutostartStatus) {
        self.settings = settings.normalized();
        self.locale = self.settings.effective_locale();
        self.autostart_status = autostart;
        self.settings_loaded = true;
    }

    pub fn apply_settings_saved(&mut self, result: Result<AppSettings, String>) {
        match result {
            Ok(saved) => {
                self.settings = saved.normalized();
                self.locale = self.settings.effective_locale();
                self.settings_feedback = None;
            }
            Err(err) => {
                self.settings_feedback = Some((err, true));
            }
        }
    }

    pub fn apply_autostart_updated(
        &mut self,
        result: Result<AutostartStatus, String>,
        settings: AppSettings,
    ) {
        let loc = self.locale;
        self.settings = settings.normalized();
        match result {
            Ok(status) => {
                let msg = match &status {
                    AutostartStatus::Enabled => loc
                        .t("已开启开机自动启动", "Launch on startup enabled")
                        .to_owned(),
                    AutostartStatus::Disabled => loc
                        .t("已关闭开机自动启动", "Launch on startup disabled")
                        .to_owned(),
                    AutostartStatus::DisabledBySystem => loc
                        .t(
                            "已在系统任务管理器中被禁用，请检查启动项设置",
                            "Disabled in system Startup Apps. Please check your OS settings.",
                        )
                        .to_owned(),
                    AutostartStatus::Unavailable(reason) => reason.clone(),
                };
                let is_warn = matches!(
                    status,
                    AutostartStatus::DisabledBySystem | AutostartStatus::Unavailable(_)
                );
                self.autostart_status = status;
                self.settings_feedback = Some((msg, is_warn));
            }
            Err(err) => {
                self.settings_feedback = Some((err, true));
            }
        }
    }

    // ---- 2-Stage Non-Blocking Auto-Updater ----

    pub fn apply_staged_update_hydrated(&mut self, staged: Option<StagedUpdate>) {
        if let Some(staged) = staged {
            let ver = staged.version.clone();
            self.update_state = UpdateUiState::ReadyToInstall { staged };
            if !self.settings.is_version_skipped(&ver) {
                self.update_status = if self.locale.is_en() {
                    format!("v{ver} ready to install")
                } else {
                    format!("v{ver} 已就绪，可随时安装")
                };
                self.update_status_error = false;
            }
        }
    }

    pub fn begin_update_check(&mut self, manual: bool) {
        // Never clobber an active background download or already-staged update on background checks
        if !manual
            && matches!(
                self.update_state,
                UpdateUiState::Downloading { .. }
                    | UpdateUiState::ReadyToInstall { .. }
                    | UpdateUiState::Installing { .. }
            )
        {
            return;
        }
        self.update_state = UpdateUiState::Checking { manual };
        if manual {
            self.update_status = self
                .locale
                .t("正在检查更新…", "Checking for updates…")
                .into();
            self.update_status_error = false;
        }
    }

    /// Applies check outcome. Returns `Some(PendingUpdate)` when UI should auto-trigger background download.
    pub fn apply_update_checked(
        &mut self,
        manual: bool,
        result: Result<UpdateCheckOutcome, String>,
    ) -> Option<PendingUpdate> {
        let loc = self.locale;
        match result {
            Ok(UpdateCheckOutcome::Unavailable(reason)) => {
                self.update_state = UpdateUiState::Unavailable {
                    reason: reason.clone(),
                };
                if manual {
                    self.update_status = reason;
                    self.update_status_error = false;
                }
                None
            }
            Ok(UpdateCheckOutcome::UpToDate { checked_at_unix }) => {
                self.settings.last_update_check_unix = checked_at_unix;
                self.update_state = UpdateUiState::UpToDate { checked_at_unix };
                if manual {
                    self.update_status = loc.t("当前已是最新版本", "You're up to date").into();
                    self.update_status_error = false;
                }
                None
            }
            Ok(UpdateCheckOutcome::AlreadyReady {
                staged,
                checked_at_unix,
            }) => {
                self.settings.last_update_check_unix = checked_at_unix;
                let ver = staged.version.clone();
                if manual && self.settings.is_version_skipped(&ver) {
                    self.settings.skipped_version = None;
                }
                self.update_state = UpdateUiState::ReadyToInstall { staged };
                if !self.settings.is_version_skipped(&ver) {
                    self.update_status = if loc.is_en() {
                        format!("v{ver} ready to install")
                    } else {
                        format!("v{ver} 已就绪，可随时安装")
                    };
                    self.update_status_error = false;
                }
                None
            }
            Ok(UpdateCheckOutcome::Available {
                update,
                checked_at_unix,
            }) => {
                self.settings.last_update_check_unix = checked_at_unix;
                if manual && self.settings.is_version_skipped(&update.version) {
                    self.settings.skipped_version = None;
                }
                if !manual && self.settings.is_version_skipped(&update.version) {
                    self.update_state = UpdateUiState::Idle {
                        last_checked_unix: checked_at_unix,
                    };
                    return None;
                }
                let auto_dl = self.should_auto_download_update(&update);
                let to_download = auto_dl.then(|| update.clone());
                let ver = update.version.clone();
                self.update_state = UpdateUiState::Available { update };
                self.update_status = if loc.is_en() {
                    format!("Update available: v{ver}")
                } else {
                    format!("发现新版本 v{ver}")
                };
                self.update_status_error = false;
                to_download
            }
            Err(error) => {
                if manual {
                    self.update_state = UpdateUiState::Error {
                        message: error.clone(),
                        retryable: true,
                    };
                    self.update_status = error;
                    self.update_status_error = true;
                } else if matches!(self.update_state, UpdateUiState::Checking { .. }) {
                    self.update_state = UpdateUiState::Idle {
                        last_checked_unix: self.settings.last_update_check_unix,
                    };
                }
                None
            }
        }
    }

    pub fn begin_update_download(&mut self, update: &PendingUpdate) {
        self.update_state = UpdateUiState::Downloading {
            version: update.version.clone(),
            downloaded: 0,
            total: update.size,
            notes: update.notes.clone(),
        };
        self.update_status = if self.locale.is_en() {
            format!("Downloading v{}…", update.version)
        } else {
            format!("正在后台下载 v{}…", update.version)
        };
        self.update_status_error = false;
    }

    pub fn apply_update_download_progress(
        &mut self,
        version: String,
        downloaded: u64,
        total: Option<u64>,
    ) {
        let notes = match &self.update_state {
            UpdateUiState::Downloading { notes, .. } => notes.clone(),
            UpdateUiState::Available { update } => update.notes.clone(),
            _ => None,
        };
        self.update_state = UpdateUiState::Downloading {
            version: version.clone(),
            downloaded,
            total,
            notes,
        };
        if let Some(total) = total
            && total > 0
        {
            let pct = clamped_percent(downloaded, total);
            self.update_status = if self.locale.is_en() {
                format!("Downloading v{version}… {pct}%")
            } else {
                format!("正在后台下载 v{version}… {pct}%")
            };
        } else {
            self.update_status = if self.locale.is_en() {
                format!("Downloading v{version}…")
            } else {
                format!("正在后台下载 v{version}…")
            };
        }
        self.update_status_error = false;
    }

    pub fn apply_update_download_finished(
        &mut self,
        version: String,
        result: Result<StagedUpdate, String>,
    ) {
        let loc = self.locale;
        match result {
            Ok(staged) => {
                let ver = staged.version.clone();
                self.update_state = UpdateUiState::ReadyToInstall { staged };
                self.update_status = if loc.is_en() {
                    format!("v{ver} ready to install")
                } else {
                    format!("v{ver} 已就绪，可随时安装")
                };
                self.update_status_error = false;
            }
            Err(error) => {
                if error.contains("下载已取消") || error.to_ascii_lowercase().contains("cancel")
                {
                    self.update_state = UpdateUiState::Idle {
                        last_checked_unix: self.settings.last_update_check_unix,
                    };
                    self.update_status = if loc.is_en() {
                        format!("Download cancelled (v{version})")
                    } else {
                        format!("已取消下载 v{version}")
                    };
                    self.update_status_error = false;
                } else {
                    self.update_state = UpdateUiState::Error {
                        message: error.clone(),
                        retryable: true,
                    };
                    self.update_status = error;
                    self.update_status_error = true;
                }
            }
        }
    }

    pub fn begin_apply_staged_update(&mut self, version: String) {
        self.busy = true;
        self.pending_confirm = None;
        self.update_state = UpdateUiState::Installing {
            version: version.clone(),
        };
        self.update_status = if self.locale.is_en() {
            format!("Starting installer for v{version}…")
        } else {
            format!("正在启动 v{version} 安装程序…")
        };
        self.update_status_error = false;
    }

    pub fn apply_update_install_failed(&mut self, error: String) -> bool {
        self.busy = false;
        let recheck = error.contains("可用版本已变化");
        self.update_state = UpdateUiState::Error {
            message: error.clone(),
            retryable: true,
        };
        self.update_status = error;
        self.update_status_error = true;
        recheck
    }

    pub fn skip_update_version(&mut self, version: String) {
        self.settings.skipped_version = Some(version.trim().to_owned());
        self.pending_confirm = None;
        self.update_state = UpdateUiState::Idle {
            last_checked_unix: self.settings.last_update_check_unix,
        };
        self.update_status = if self.locale.is_en() {
            format!("Skipped version v{}", version.trim())
        } else {
            format!("已跳过版本 v{}", version.trim())
        };
        self.update_status_error = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AutoApplyItem;
    use std::path::PathBuf;
    use url::Url;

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

    fn sample_pending_update(version: &str) -> PendingUpdate {
        PendingUpdate {
            version: version.into(),
            download_url: Url::parse(&format!(
                "https://dl.korvexor.com/v1/desktop-updates/artifacts/{version}/korvexor-gateway-desktop-{version}-windows-x64.msi"
            ))
            .unwrap(),
            signature: "sig".into(),
            sha256: Some("a".repeat(64)),
            size: Some(20_000_000),
            notes: Some("修复弹窗裁切，新增开机启动与后台更新".into()),
            pub_date: Some("2026-12-24T00:00:00Z".into()),
        }
    }

    fn sample_staged_update(version: &str) -> StagedUpdate {
        StagedUpdate {
            version: version.into(),
            filename: format!("korvexor-gateway-desktop-{version}-windows-x64.msi"),
            staged_path: PathBuf::from(format!("C:/updates/{version}.msi")),
            sha256: "a".repeat(64),
            signature: "sig".into(),
            size_bytes: 20_000_000,
            notes: Some("发布说明".into()),
            pub_date: Some("2026-12-24T00:00:00Z".into()),
            downloaded_at_unix: 1_700_000_000,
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
        assert_eq!(format_tier(Some("free")), "待激活");
        assert_eq!(format_tier(Some("free_default")), "待激活");
        assert_eq!(format_tier(Some("gateway_free_default")), "待激活");
        assert_eq!(format_tier(Some("TRIAL")), "7天体验卡");
        assert_eq!(format_tier(Some("trial_7d")), "7天体验卡");
        assert_eq!(format_tier(Some("gateway_trial_7d")), "7天体验卡");
        assert_eq!(format_tier(Some("byok")), "轻量月卡");
        assert_eq!(format_tier(Some("byok_30d")), "轻量月卡");
        assert_eq!(format_tier(Some("gateway_byok_30d")), "轻量月卡");
        assert_eq!(format_tier(Some("starter")), "进阶月卡");
        assert_eq!(format_tier(Some("starter_30d")), "进阶月卡");
        assert_eq!(format_tier(Some("gateway_starter_30d")), "进阶月卡");
        assert_eq!(format_tier(Some("standard")), "旗舰月卡");
        assert_eq!(format_tier(Some("std_monthly")), "旗舰月卡");
        assert_eq!(format_tier(Some("gateway_std_monthly")), "旗舰月卡");
        assert_eq!(format_tier(Some("Pro")), "旗舰月卡");
        assert_eq!(format_tier(Some("enterprise")), "企业定制");
        assert_eq!(format_tier(Some("ent_monthly")), "企业定制");
        assert_eq!(format_tier(Some("gateway_ent_monthly")), "企业定制");
        assert_eq!(format_tier(Some("custom")), "Custom");

        assert_eq!(client_index(Client::Codex), 0);
        assert_eq!(client_index(Client::Claude), 1);
        assert_eq!(client_display_name(Client::Codex), "Codex");
        assert_eq!(client_display_name(Client::Claude), "Claude Desktop");
        assert_eq!(client_short_name(Client::Codex), "Codex");
        assert_eq!(client_short_name(Client::Claude), "Claude");
    }

    #[test]
    fn zero_flash_startup_hydrates_workspace_without_welcome_chrome_switch() {
        let mut model = AppModel::new();
        assert!(!model.show_welcome_stage());
        assert_eq!(model.active_route, WorkspaceRoute::Clients);

        // Synchronous startup hydration populates settings, data dir, and cached email before Frame 1
        let settings = AppSettings {
            close_to_tray: true,
            ..Default::default()
        };
        model.apply_startup_hydration(
            false,
            settings,
            AutostartStatus::Enabled,
            Some("alice@korvexor.cn".into()),
            r"C:\Users\demo\AppData\Local\korvexor".into(),
        );
        assert!(!model.show_welcome_stage());
        assert!(model.settings_loaded);
        assert!(model.account.signed_in);
        assert_eq!(model.account.email.as_deref(), Some("alice@korvexor.cn"));
        assert_eq!(model.account_form.panel, AccountPanel::Profile);
        assert_eq!(
            model.data_dir_display,
            r"C:\Users\demo\AppData\Local\korvexor"
        );

        // Fresh signed-out launch still stays in unified workspace and honors post_login_route
        let mut fresh = AppModel::new();
        fresh.open_account_view(
            AccountPanel::Register,
            false,
            Some(WorkspaceRoute::Installers),
        );
        assert!(!fresh.show_welcome_stage());
        assert_eq!(fresh.active_route, WorkspaceRoute::Account);
        assert_eq!(fresh.account_form.panel, AccountPanel::Register);

        fresh.begin_oidc_login();
        assert!(fresh.oidc_pending);
        fresh.apply_oidc_login_success(make_trial_summary());
        assert!(!fresh.oidc_pending);
        assert!(fresh.account.signed_in);
        assert_eq!(fresh.active_route, WorkspaceRoute::Installers);
        assert_eq!(fresh.post_login_route, None);
    }

    #[test]
    fn non_modal_forms_redact_and_clear_secrets_on_route_and_client_switches() {
        let mut model = AppModel::new();
        model.client_key_forms[client_index(Client::Codex)].input = "kvx_secret_codex_123".into();
        let dbg = format!("{:?}", model.client_key_forms[client_index(Client::Codex)]);
        assert!(!dbg.contains("kvx_secret_codex_123"));
        assert!(dbg.contains("[REDACTED]"));

        model.select_client(Client::Cursor);
        model.cursor_setup.raw_key = Some("kvx_live_cursor_secret_999".into());
        let cdbg = format!("{:?}", model.cursor_setup);
        assert!(!cdbg.contains("kvx_live_cursor_secret_999"));
        assert!(cdbg.contains("[REDACTED]"));

        // Switching selected client away from Cursor clears raw_key
        model.select_client(Client::Codex);
        assert_eq!(model.cursor_setup.raw_key, None);

        // Switching route away from Account clears passwords and resend countdown
        model.open_account_view(AccountPanel::Register, false, None);
        model.account_form.register_password = "RegSecretPassword!".into();
        model.account_form.login_password = "LoginSecretPassword!".into();
        model.account_form.verify_code = "654321".into();
        model.resend_seconds = 42;
        let adbg = format!("{:?}", model.account_form);
        assert!(!adbg.contains("RegSecretPassword!"));
        assert!(!adbg.contains("LoginSecretPassword!"));
        assert!(!adbg.contains("654321"));
        assert!(adbg.contains("[REDACTED]"));

        model.navigate_to(WorkspaceRoute::Clients);
        assert_eq!(model.account_form.register_password, "");
        assert_eq!(model.account_form.login_password, "");
        assert_eq!(model.account_form.verify_code, "");
        assert_eq!(model.resend_seconds, 0);
    }

    #[test]
    fn two_stage_updater_auto_download_ready_skip_and_cancel_lifecycle() {
        let mut model = AppModel::new();
        model.app_version = "0.4.0".into();

        // Hydrating a pre-staged verified update transitions directly to ReadyToInstall
        model.apply_staged_update_hydrated(Some(sample_staged_update("0.4.1")));
        assert_eq!(model.ready_update_version(), Some("0.4.1"));
        assert!(model.has_unskipped_update_notice());

        // Background check does NOT clobber ReadyToInstall
        model.begin_update_check(false);
        assert!(matches!(
            model.update_state,
            UpdateUiState::ReadyToInstall { .. }
        ));

        // Skipping version clears ready indicator and persists skipped_version
        model.skip_update_version("0.4.1".into());
        assert_eq!(model.ready_update_version(), None);
        assert_eq!(model.settings.skipped_version.as_deref(), Some("0.4.1"));

        // Background check for skipped version stays quiet
        let auto_dl = model.apply_update_checked(
            false,
            Ok(UpdateCheckOutcome::Available {
                update: sample_pending_update("0.4.1"),
                checked_at_unix: 1_700_000_500,
            }),
        );
        assert!(auto_dl.is_none());
        assert!(matches!(model.update_state, UpdateUiState::Idle { .. }));

        // Manual check overrides skip and triggers auto-download when enabled
        let pending = sample_pending_update("0.4.2");
        let auto_dl = model.apply_update_checked(
            true,
            Ok(UpdateCheckOutcome::Available {
                update: pending.clone(),
                checked_at_unix: 1_700_000_600,
            }),
        );
        assert_eq!(auto_dl, Some(pending.clone()));

        // Background download progress does not lock model.busy
        model.begin_update_download(&pending);
        assert!(!model.busy);
        model.apply_update_download_progress("0.4.2".into(), 10_000_000, Some(20_000_000));
        assert_eq!(model.update_status, "正在后台下载 v0.4.2… 50%");

        // Cancel download resets cleanly to Idle without error
        model.apply_update_download_finished("0.4.2".into(), Err("下载已取消".into()));
        assert!(matches!(model.update_state, UpdateUiState::Idle { .. }));
        assert!(!model.update_status_error);

        // Successful download enters ReadyToInstall without closing app
        model.begin_update_download(&pending);
        model.apply_update_download_finished("0.4.2".into(), Ok(sample_staged_update("0.4.2")));
        assert_eq!(model.ready_update_version(), Some("0.4.2"));
        assert!(!model.busy);
    }

    #[test]
    fn settings_show_claude_desktop_and_autostart_updates() {
        let mut model = AppModel::new();
        assert!(!model.should_show_claude_desktop_card());
        assert_eq!(model.visible_clients().len(), 4);

        let settings = AppSettings {
            show_claude_desktop: true,
            ..Default::default()
        };
        model.apply_settings_loaded(settings, AutostartStatus::Disabled);
        assert!(model.settings_loaded);
        assert!(model.should_show_claude_desktop_card());
        assert_eq!(model.visible_clients().len(), 5);

        model.apply_autostart_updated(
            Ok(AutostartStatus::DisabledBySystem),
            AppSettings {
                launch_on_startup: true,
                ..model.settings.clone()
            },
        );
        assert_eq!(model.autostart_status, AutostartStatus::DisabledBySystem);
        assert!(model.settings_feedback.as_ref().unwrap().1);
    }

    #[test]
    fn auto_apply_and_client_actions_focus_inline_pane_without_modals() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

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
        assert_eq!(model.selected_client, Client::Claude);
        assert_eq!(model.active_route, WorkspaceRoute::Clients);
        assert_eq!(
            model.client_card_view(Client::Claude).note.unwrap().label,
            "导入配置"
        );
    }

    #[test]
    fn client_action_resolves_operation_aware_labels_for_simulated_and_restarted() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            true,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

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
    fn test_inference_preserves_loading_and_success_feedback_notes() {
        let mut model = AppModel::new();
        model.apply_status(make_status(
            false,
            make_client(Client::Codex),
            make_client(Client::Claude),
        ));

        model.begin_client_operation(Client::Codex, ClientOperation::TestInference);
        let loading_note = model.client_card_view(Client::Codex).note.unwrap();
        assert_eq!(loading_note.label, "正在测试");
        assert!(!loading_note.detail.trim().is_empty());
        assert!(!loading_note.error);
        assert!(!loading_note.success);

        model.apply_client_action(
            Client::Codex,
            ClientOperation::TestInference,
            Action {
                state: "inference_verified",
                message: "连接正常（korvexor/auto · 509ms）。".into(),
                profile_path: None,
                latency_ms: Some(509),
                model: Some("korvexor/auto".into()),
            },
        );
        assert_eq!(
            model.client_card_view(Client::Codex).note.unwrap(),
            ClientNote::success("连接正常", "连接正常（korvexor/auto · 509ms）。")
        );

        model.apply_client_action(
            Client::Claude,
            ClientOperation::TestInference,
            Action {
                state: "simulated",
                message: "测试连接正常。".into(),
                profile_path: None,
                latency_ms: Some(42),
                model: Some("korvexor/claude-auto".into()),
            },
        );
        assert_eq!(
            model.client_card_view(Client::Claude).note.unwrap(),
            ClientNote::success("连接正常", "测试连接正常。")
        );
    }

    #[test]
    fn cdk_validation_and_redemption_lifecycle() {
        let mut model = AppModel::new();
        model.cdk_redeem.code_input = " kxv－sandbox－pro ".into();
        assert_eq!(model.validate_cdk_input().unwrap(), "KXV-SANDBOX-PRO");
        model.begin_cdk_redeem();
        assert!(model.cdk_redeem.busy);
        model.apply_cdk_redeem_error("需要工作区管理员权限");
        assert!(!model.cdk_redeem.busy);
        assert_eq!(
            model.cdk_redeem.feedback_err.as_deref(),
            Some("需要工作区管理员权限")
        );
        let mut upgraded = make_trial_summary();
        upgraded.tier = Some("std_monthly".into());
        upgraded.subscription_plan_name = Some("旗舰月卡（30天）".into());
        model.apply_cdk_redeem_success(RedeemOutcome {
            effect: "activated".into(),
            duration_days: 30,
            current_period_end: Some("2026-06-01T00:00:00Z".into()),
            plan_display_name: Some("旗舰月卡（30天）".into()),
            code_prefix: Some("KXV-SANDBOX".into()),
            trial_tokens_granted: None,
            trial_grant_skipped_reason: Some("TRIAL_CDK_GRANT_LIMIT_REACHED".into()),
            message: "兑换成功：已开通 旗舰月卡（30天）".into(),
            summary: upgraded,
        });
        assert!(
            model
                .cdk_redeem
                .feedback_warn
                .as_deref()
                .unwrap()
                .contains("未重复发放")
        );
        assert_eq!(model.cdk_redeem.code_input, "");
        assert_eq!(model.cdk_redeem.feedback_err, None);
        assert!(
            model
                .cdk_redeem
                .feedback_ok
                .as_deref()
                .unwrap()
                .contains("旗舰月卡（30天）")
        );
    }

    #[test]
    fn auto_refresh_updates_status_without_clobbering_unsaved_edits_or_toast() {
        let mut model = AppModel::new();
        let codex_idx = client_index(Client::Codex);
        model.client_key_forms[codex_idx].input = "kvx_unsaved_manual_key".into();
        model.global_status = "保留中的提示".into();
        model.global_status_error = false;
        model.account_form.login_email = "typing@example.com".into();

        let mut codex = initial_client_state(Client::Codex);
        codex.installed = true;
        codex.configured = true;
        codex.configuration_state = "configured";
        let status = Status {
            sandbox: false,
            clients: vec![codex],
        };

        model.apply_auto_refresh(status, Some(AccountSummary::signed_out()), 1_700_000_000);

        assert!(model.status_loaded);
        assert!(model.client_state(Client::Codex).configured);
        assert_eq!(
            model.client_key_forms[codex_idx].input,
            "kvx_unsaved_manual_key"
        );
        assert_eq!(model.global_status, "保留中的提示");
        assert_eq!(model.account_form.login_email, "typing@example.com");
        assert_eq!(model.last_auto_refresh_unix, 1_700_000_000);
        assert_eq!(
            model.format_last_refresh_label(1_700_000_030).as_deref(),
            Some("自动检测 · 刚刚")
        );
        assert_eq!(
            model.format_last_refresh_label(1_700_000_180).as_deref(),
            Some("自动检测 · 3 分钟前")
        );
    }

    #[test]
    fn download_eligibility_gates_on_login_and_quota() {
        let mut model = AppModel::new();
        // Not signed in
        assert_eq!(
            model.download_eligibility(),
            DownloadEligibility::NotSignedIn
        );
        assert!(!model.client_card_view(Client::Codex).can_prepare_installer);

        // Signed in, no quota (setup_required, trial exhausted)
        model.apply_account_summary(AccountSummary {
            signed_in: true,
            email: Some("empty@korvexor.cn".into()),
            workspace_mode: "setup_required".into(),
            call_ready: false,
            trial_provisioned: true,
            trial_remaining_tokens: 0,
            trial_exhausted: true,
            ..AccountSummary::signed_out()
        });
        assert_eq!(model.download_eligibility(), DownloadEligibility::NoQuota);
        assert!(!model.client_card_view(Client::Codex).can_prepare_installer);

        // Signed in with trial quota
        model.apply_account_summary(make_trial_summary());
        assert_eq!(model.download_eligibility(), DownloadEligibility::Eligible);
        assert!(model.client_card_view(Client::Codex).can_prepare_installer);

        // Signed in with BYOK workspace
        model.apply_account_summary(AccountSummary {
            signed_in: true,
            email: Some("byok@korvexor.cn".into()),
            workspace_mode: "byok".into(),
            call_ready: false,
            trial_provisioned: false,
            trial_remaining_tokens: 0,
            trial_exhausted: false,
            ..AccountSummary::signed_out()
        });
        assert_eq!(model.download_eligibility(), DownloadEligibility::Eligible);
        assert!(model.client_card_view(Client::Codex).can_prepare_installer);

        // Signed in degraded fallback (while refreshing)
        model.apply_account_summary(AccountSummary::basic_fallback("cached@korvexor.cn"));
        assert_eq!(model.download_eligibility(), DownloadEligibility::Eligible);
    }

    #[test]
    fn cdk_redeem_session_expired_clears_stale_account_and_keeps_error() {
        let mut model = AppModel::new();
        model.apply_account_summary(AccountSummary::basic_fallback("stale@korvexor.cn"));
        model.navigate_to(WorkspaceRoute::Account);
        assert!(model.account.signed_in);
        assert!(model.account.degraded);
        assert_eq!(model.account_form.panel, AccountPanel::Profile);

        // Non-expired error preserves signed-in state
        model.begin_cdk_redeem();
        model.apply_cdk_redeem_error_with_session("无效的兑换码", false);
        assert!(model.account.signed_in);
        assert_eq!(
            model.cdk_redeem.feedback_err.as_deref(),
            Some("无效的兑换码")
        );

        // Session-expired error transitions account to signed_out and keeps red error message
        model.begin_cdk_redeem();
        model.apply_cdk_redeem_error_with_session("登录状态已过期，请重新登录", true);
        assert!(!model.account.signed_in);
        assert!(!model.account.degraded);
        assert_eq!(model.account.email, None);
        assert_eq!(model.account_form.panel, AccountPanel::Login);
        assert_eq!(model.active_route, WorkspaceRoute::Account);
        assert_eq!(
            model.cdk_redeem.feedback_err.as_deref(),
            Some("登录状态已过期，请重新登录")
        );
    }

    #[test]
    fn ready_update_top_bar_state_transitions_to_installing() {
        let mut model = AppModel::new();
        assert_eq!(model.ready_update_version(), None);

        model.apply_staged_update_hydrated(Some(sample_staged_update("0.5.1")));
        assert_eq!(model.ready_update_version(), Some("0.5.1"));
        assert!(!model.busy);

        model.begin_apply_staged_update("0.5.1".into());
        assert!(model.busy);
        assert_eq!(model.ready_update_version(), None);
        assert!(matches!(
            model.update_state,
            UpdateUiState::Installing { ref version } if version == "0.5.1"
        ));
    }

    #[test]
    fn register_requires_explicit_unchecked_by_default_terms_consent() {
        let form = AccountFormState::default();
        assert!(!form.register_terms_accepted);
        assert_eq!(TERMS_URL, "https://www.korvexor.com/zh/terms/");
        assert_eq!(PRIVACY_URL, "https://www.korvexor.com/zh/privacy/");
        assert_eq!(REFUND_URL, "https://www.korvexor.com/zh/refund/");

        let blocked = validate_register_inputs("user@example.com", "Password123", false)
            .expect_err("unchecked registration must be blocked");
        assert!(blocked.contains("服务条款"));
        assert!(blocked.contains("隐私政策"));

        let ok = validate_register_inputs("user@example.com", "Password123", true)
            .expect("checked registration should pass validation");
        assert_eq!(ok.0, "user@example.com");
        assert_eq!(ok.1, "Password123");
    }

    #[test]
    fn english_locale_localizes_tiers_cards_and_refresh_labels() {
        let mut model = AppModel::new();
        let settings = AppSettings {
            locale: Some(Locale::EnUs),
            ..Default::default()
        };
        model.apply_startup_hydration(
            false,
            settings,
            AutostartStatus::Disabled,
            None,
            String::new(),
        );
        assert_eq!(model.locale, Locale::EnUs);
        assert_eq!(
            format_tier_localized(Some("free"), Locale::EnUs),
            "Inactive"
        );
        assert_eq!(
            format_tier_localized(Some("free_default"), Locale::EnUs),
            "Inactive"
        );
        assert_eq!(
            format_tier_localized(Some("trial_7d"), Locale::EnUs),
            "7-Day Pass"
        );
        assert_eq!(
            format_tier_localized(Some("byok"), Locale::EnUs),
            "Lite Monthly"
        );
        assert_eq!(
            format_tier_localized(Some("byok_30d"), Locale::EnUs),
            "Lite Monthly"
        );
        assert_eq!(
            format_tier_localized(Some("starter_30d"), Locale::EnUs),
            "Pro Monthly"
        );
        assert_eq!(
            format_tier_localized(Some("std_monthly"), Locale::EnUs),
            "Max Monthly"
        );
        assert_eq!(
            format_tier_localized(Some("ent_monthly"), Locale::EnUs),
            "Enterprise"
        );

        let card = model.client_card_view(Client::Codex);
        assert_eq!(card.badge_text, "Checking");
        assert_eq!(card.config_mode_label, "One-Click Setup");

        model.last_auto_refresh_unix = 1_700_000_000;
        assert_eq!(
            model.format_last_refresh_label(1_700_000_020).as_deref(),
            Some("Auto-check · Just now")
        );
        assert_eq!(
            model.format_last_refresh_label(1_700_000_180).as_deref(),
            Some("Auto-check · 3m ago")
        );
    }

    #[test]
    fn diagnostic_upload_modal_and_clear_events_state_transitions() {
        let mut model = AppModel::new();
        assert!(!model.diagnostic_upload.open);
        assert!(model.settings.diagnostics_auto_upload);

        model.begin_diagnostic_report_preview();
        assert!(model.diagnostic_upload.open);
        assert!(model.diagnostic_upload.loading_preview);

        let preview = DiagnosticReportPreview {
            payload_json: "{\"schema_version\":1}".into(),
            payload_bytes: 20,
            event_count: 2,
            install_id: "inst-123".into(),
            consent_mode: "manual".into(),
        };
        model.apply_diagnostic_report_preview(Ok(preview.clone()));
        assert!(!model.diagnostic_upload.loading_preview);
        assert_eq!(model.diagnostic_upload.preview, Some(preview));
        assert!(model.diagnostic_upload.error.is_none());

        model.begin_diagnostic_report_upload();
        assert!(model.diagnostic_upload.uploading);

        model.apply_diagnostic_report_uploaded(Ok(DiagnosticReportUploadResult {
            report_id: "DR-42".into(),
            expires_at: Some("2027-01-30T00:00:00Z".into()),
        }));
        assert!(!model.diagnostic_upload.uploading);
        assert_eq!(
            model
                .diagnostic_upload
                .uploaded
                .as_ref()
                .map(|r| r.report_id.as_str()),
            Some("DR-42")
        );
        assert!(model.global_status.contains("DR-42"));

        model.close_diagnostic_upload_modal();
        assert!(!model.diagnostic_upload.open);
        assert!(model.diagnostic_upload.preview.is_none());

        model.locale = Locale::EnUs;
        model.apply_diagnostic_events_cleared(Ok(5));
        assert_eq!(
            model.settings_feedback,
            Some(("Cleared 5 local error log(s).".into(), false))
        );
    }

    #[test]
    fn resolves_server_localized_display_names_with_offline_fallback() {
        let mut summary = make_trial_summary();
        summary.tier = Some("starter_30d".into());
        summary.subscription_plan_name = Some("企业专享版".into());
        summary.subscription_plan_name_en = Some("Team Custom".into());

        // Server-supplied localized names take priority over local tier mapping
        assert_eq!(
            resolve_account_plan_label(&summary, Locale::ZhCn),
            "企业专享版"
        );
        assert_eq!(
            resolve_account_plan_label(&summary, Locale::EnUs),
            "Team Custom"
        );

        // Falls back to format_tier_localized when server names are absent
        summary.subscription_plan_name = None;
        summary.subscription_plan_name_en = None;
        assert_eq!(
            resolve_account_plan_label(&summary, Locale::ZhCn),
            "进阶月卡"
        );
        assert_eq!(
            resolve_account_plan_label(&summary, Locale::EnUs),
            "Pro Monthly"
        );

        // Degraded offline fallback shows productized label
        let degraded = AccountSummary::basic_fallback("offline@korvexor.cn");
        assert_eq!(
            resolve_account_plan_label(&degraded, Locale::ZhCn),
            "离线就绪"
        );
        assert_eq!(
            resolve_account_plan_label(&degraded, Locale::EnUs),
            "Offline Ready"
        );
    }

    #[test]
    fn oidc_error_lifecycle_surfaces_and_clears_cleanly() {
        let mut model = AppModel::new();
        model.begin_oidc_login();
        assert!(model.oidc_pending);
        assert_eq!(model.oidc_error, None);

        model.apply_oidc_login_error("等待浏览器登录回调超时，请重试");
        assert!(!model.oidc_pending);
        assert_eq!(
            model.oidc_error.as_deref(),
            Some("等待浏览器登录回调超时，请重试")
        );

        // Retrying OIDC clears previous error
        model.begin_oidc_login();
        assert!(model.oidc_pending);
        assert_eq!(model.oidc_error, None);

        // Explicit clear helper also clears error
        model.apply_oidc_login_error("已取消浏览器登录");
        assert!(model.oidc_error.is_some());
        model.clear_oidc_error();
        assert_eq!(model.oidc_error, None);
    }

    #[test]
    fn primary_navigation_has_four_routes_without_plan_cdk() {
        assert_eq!(WorkspaceRoute::PRIMARY_NAV.len(), 4);
        assert_eq!(
            WorkspaceRoute::PRIMARY_NAV,
            [
                WorkspaceRoute::Clients,
                WorkspaceRoute::Installers,
                WorkspaceRoute::Diagnostics,
                WorkspaceRoute::Settings,
            ]
        );
        assert!(!WorkspaceRoute::PRIMARY_NAV.contains(&WorkspaceRoute::Account));
    }

    #[test]
    fn configured_counts_unifies_visible_denominator() {
        let mut model = AppModel::new();
        assert_eq!(model.configured_counts(), (0, 4));

        model.clients[client_index(Client::Codex)].configured = true;
        model.clients[client_index(Client::Cursor)].configured = true;
        assert_eq!(model.configured_counts(), (2, 4));

        model.settings.show_claude_desktop = true;
        assert_eq!(model.configured_counts(), (2, 5));

        model.clients[client_index(Client::Claude)].configured = true;
        assert_eq!(model.configured_counts(), (3, 5));
    }
}
