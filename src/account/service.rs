use super::{
    ACCOUNTS_ROOT, AccountSession, AccountSummary, AuthOrigin, KeyCreateFetch, LoginResponse,
    OidcTokenFetch, ParsedLogin, ParsedRegister, ParsedRedeem, RedeemFetch, RedeemOutcome,
    RefreshFetch, RegisterResponse, ResendResponse, SubscriptionFetch, SubscriptionSnapshot,
    SummaryFetch, format_redeem_message, token_needs_proactive_refresh, validate_cdk_code,
    validate_email, validate_password, validate_verify_code,
};
use crate::desktop::{Action, Client, Desktop, Status};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const SANDBOX_VERIFY_CODE: &str = "123456";
const SANDBOX_RETRY_AFTER_SECONDS: u64 = 60;
const SANDBOX_TRIAL_TOKENS: u64 = 100_000;
pub const SANDBOX_CDK_PRO: &str = "KXV-SANDBOX-PRO";
pub const SANDBOX_CDK_FORBIDDEN: &str = "KXV-FORBIDDEN";
pub const SANDBOX_CDK_USED: &str = "KXV-USED";

pub fn client_key_label(client: Client) -> &'static str {
    match client {
        Client::Codex => "Korvexor Desktop (Codex)",
        Client::Claude => "Korvexor Desktop (Claude)",
        Client::ClaudeCode => "Korvexor Desktop (Claude Code)",
        Client::Cursor => "Korvexor Desktop (Cursor)",
        Client::OpenCode => "Korvexor Desktop (OpenCode)",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoApplyItem {
    pub client: Client,
    pub state: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoApplyOutcome {
    pub applied: Vec<AutoApplyItem>,
    pub summary: AccountSummary,
    pub message: String,
}

pub trait AccountBackend: Send + Sync {
    fn register_personal(&self, email: &str, password: &str) -> Result<ParsedRegister, String>;
    fn verify_email(&self, email: &str, code: &str) -> Result<AccountSession, String>;
    fn resend_code(&self, email: &str) -> Result<ResendResponse, String>;
    fn login(&self, email: &str, password: &str) -> Result<ParsedLogin, String>;
    fn refresh(&self, email: &str, refresh_token: &str) -> Result<RefreshFetch, String>;
    fn refresh_oidc(&self, _refresh_token: &str) -> Result<OidcTokenFetch, String> {
        Ok(OidcTokenFetch::Unauthorized)
    }
    fn exchange_oidc_code(
        &self,
        _code: &str,
        _redirect_uri: &str,
        _code_verifier: &str,
    ) -> Result<OidcTokenFetch, String> {
        Err("当前环境未启用 OIDC 令牌交换".into())
    }
    fn fetch_oidc_userinfo_email(&self, _access_token: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn fetch_desktop_summary(&self, email: &str, access_token: &str)
    -> Result<SummaryFetch, String>;
    fn fetch_subscription(&self, _access_token: &str) -> Result<SubscriptionFetch, String> {
        Ok(SubscriptionFetch::Unavailable)
    }
    fn redeem_cdk(&self, _access_token: &str, _code: &str) -> Result<RedeemFetch, String> {
        Err("当前环境暂不支持 CDK 兑换".into())
    }
    fn create_desktop_api_key(
        &self,
        access_token: &str,
        label: &str,
    ) -> Result<KeyCreateFetch, String>;
}

pub trait SessionStore: Send + Sync {
    fn read_session(&self) -> Result<Option<AccountSession>, String>;
    fn save_session(&self, session: &AccountSession) -> Result<(), String>;
    fn clear_session(&self) -> Result<(), String>;
}

#[derive(Clone, Default)]
pub struct MemorySessionStore(Arc<Mutex<Option<AccountSession>>>);

impl MemorySessionStore {
    pub fn with_session(session: AccountSession) -> Self {
        Self(Arc::new(Mutex::new(Some(session))))
    }
}

impl SessionStore for MemorySessionStore {
    fn read_session(&self) -> Result<Option<AccountSession>, String> {
        let guard = self
            .0
            .lock()
            .map_err(|_| "内存会话状态不可用".to_string())?;
        Ok(guard.clone())
    }

    fn save_session(&self, session: &AccountSession) -> Result<(), String> {
        let mut guard = self
            .0
            .lock()
            .map_err(|_| "内存会话状态不可用".to_string())?;
        *guard = Some(session.clone());
        Ok(())
    }

    fn clear_session(&self) -> Result<(), String> {
        let mut guard = self
            .0
            .lock()
            .map_err(|_| "内存会话状态不可用".to_string())?;
        *guard = None;
        Ok(())
    }
}

#[derive(Default)]
struct SandboxBackendState {
    pending_email: Option<String>,
    has_gateway_api_key: bool,
    issued_keys: u64,
    redeemed_pro: bool,
    subscription_ends_at: Option<String>,
}

#[derive(Default)]
pub struct SandboxAccountBackend(Mutex<SandboxBackendState>);

impl AccountBackend for SandboxAccountBackend {
    fn register_personal(&self, email: &str, _password: &str) -> Result<ParsedRegister, String> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        state.pending_email = Some(email.to_owned());
        Ok(ParsedRegister::VerifyRequired {
            email: email.to_owned(),
            retry_after_seconds: SANDBOX_RETRY_AFTER_SECONDS,
            message: "验证码已发送至邮箱（沙盒模式验证码为 123456）".into(),
        })
    }

    fn verify_email(&self, email: &str, code: &str) -> Result<AccountSession, String> {
        if code != SANDBOX_VERIFY_CODE {
            return Err("验证码无效或已过期（沙盒模式请使用 123456）".into());
        }
        let mut state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        state.pending_email = None;
        Ok(AccountSession {
            access_token: "sandbox-access-token".into(),
            refresh_token: "sandbox-refresh-token".into(),
            email: email.to_owned(),
            auth_origin: AuthOrigin::Direct,
        })
    }

    fn resend_code(&self, email: &str) -> Result<ResendResponse, String> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        state.pending_email = Some(email.to_owned());
        Ok(ResendResponse {
            email: email.to_owned(),
            retry_after_seconds: SANDBOX_RETRY_AFTER_SECONDS,
            message: "验证码已重新发送（沙盒模式验证码为 123456）".into(),
        })
    }

    fn login(&self, email: &str, password: &str) -> Result<ParsedLogin, String> {
        if password == "turnstile" {
            return Ok(ParsedLogin::TurnstileRequired {
                web_login_url: ACCOUNTS_ROOT.into(),
                message: "当前需要完成人机验证，请前往网页登录".into(),
            });
        }
        if password.chars().count() < 8 {
            return Err("邮箱或密码错误".into());
        }
        Ok(ParsedLogin::Authenticated(AccountSession {
            access_token: "sandbox-access-token".into(),
            refresh_token: "sandbox-refresh-token".into(),
            email: email.to_owned(),
            auth_origin: AuthOrigin::Direct,
        }))
    }

    fn refresh(&self, email: &str, refresh_token: &str) -> Result<RefreshFetch, String> {
        if refresh_token.trim().is_empty() {
            return Ok(RefreshFetch::Unauthorized);
        }
        Ok(RefreshFetch::Refreshed(AccountSession {
            access_token: "sandbox-access-token-refreshed".into(),
            refresh_token: "sandbox-refresh-token-refreshed".into(),
            email: email.to_owned(),
            auth_origin: AuthOrigin::Direct,
        }))
    }

    fn refresh_oidc(&self, refresh_token: &str) -> Result<OidcTokenFetch, String> {
        if refresh_token.trim().is_empty() {
            return Ok(OidcTokenFetch::Unauthorized);
        }
        Ok(OidcTokenFetch::Tokens {
            access_token: "sandbox-oidc-access-refreshed".into(),
            refresh_token: "sandbox-oidc-refresh-refreshed".into(),
        })
    }

    fn exchange_oidc_code(
        &self,
        _code: &str,
        _redirect_uri: &str,
        _code_verifier: &str,
    ) -> Result<OidcTokenFetch, String> {
        Ok(OidcTokenFetch::Tokens {
            access_token: "sandbox-oidc-access-token".into(),
            refresh_token: "sandbox-oidc-refresh-token".into(),
        })
    }

    fn fetch_oidc_userinfo_email(&self, _access_token: &str) -> Result<Option<String>, String> {
        Ok(Some("sandbox-sso@korvexor.cn".into()))
    }

    fn fetch_desktop_summary(
        &self,
        email: &str,
        access_token: &str,
    ) -> Result<SummaryFetch, String> {
        if access_token.trim().is_empty() {
            return Ok(SummaryFetch::Unauthorized);
        }
        let state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        let (tier, mode) = if state.redeemed_pro {
            ("std_monthly", "byok")
        } else {
            ("trial_7d", "trial")
        };
        Ok(SummaryFetch::Ok(AccountSummary {
            signed_in: true,
            email: (!email.trim().is_empty()).then(|| email.trim().to_owned()),
            tenant_id: Some("sandbox-tenant".into()),
            tenant_name: Some("Korvexor 体验空间".into()),
            tier: Some(tier.into()),
            workspace_mode: mode.into(),
            call_ready: true,
            has_byok_credential: state.redeemed_pro,
            has_gateway_api_key: state.has_gateway_api_key,
            trial_enabled: true,
            trial_provisioned: true,
            trial_total_tokens: SANDBOX_TRIAL_TOKENS,
            trial_used_tokens: 0,
            trial_remaining_tokens: SANDBOX_TRIAL_TOKENS,
            trial_expire_at: None,
            trial_exhausted: false,
            requests_30d: 0,
            saved_tokens_30d: 0,
            saved_pct_30d: 0.0,
            subscription_plan_name: Some(
                if state.redeemed_pro {
                    "旗舰月卡"
                } else {
                    "7天体验卡"
                }
                .into(),
            ),
            subscription_plan_name_en: Some(
                if state.redeemed_pro {
                    "Max Monthly"
                } else {
                    "7-Day Pass"
                }
                .into(),
            ),
            subscription_ends_at: state.subscription_ends_at.clone(),
            ..AccountSummary::signed_out()
        }))
    }

    fn fetch_subscription(&self, access_token: &str) -> Result<SubscriptionFetch, String> {
        if access_token.trim().is_empty() {
            return Ok(SubscriptionFetch::Unauthorized);
        }
        let state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        if state.redeemed_pro {
            Ok(SubscriptionFetch::Ok(SubscriptionSnapshot {
                plan_display_name: Some("旗舰月卡".into()),
                plan_display_name_en: Some("Max Monthly".into()),
                target_tier: Some("std_monthly".into()),
                ends_at: state.subscription_ends_at.clone(),
            }))
        } else {
            Ok(SubscriptionFetch::Unavailable)
        }
    }

    fn redeem_cdk(&self, access_token: &str, code: &str) -> Result<RedeemFetch, String> {
        if access_token.trim().is_empty() {
            return Ok(RedeemFetch::Unauthorized);
        }
        if code == SANDBOX_CDK_FORBIDDEN || code == "KVX-FORBIDDEN" {
            return Err(
                "当前账号无权在该工作区兑换套餐（需要工作区管理员权限），请联系管理员或切换个人工作区"
                    .into(),
            );
        }
        if code == SANDBOX_CDK_USED || code == "KVX-USED" {
            return Err("该兑换码已被使用".into());
        }
        if code != SANDBOX_CDK_PRO && code != "KVX-SANDBOX-PRO" {
            return Err("兑换码无效或已过期（沙盒模式请使用 KXV-SANDBOX-PRO）".into());
        }
        let mut state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        let effect = if state.redeemed_pro {
            "EXTENDED"
        } else {
            "ACTIVATED"
        };
        state.redeemed_pro = true;
        state.subscription_ends_at = Some("2027-01-22T00:00:00Z".into());
        Ok(RedeemFetch::Redeemed(ParsedRedeem {
            effect: effect.into(),
            duration_days: 30,
            current_period_end: state.subscription_ends_at.clone(),
            plan_display_name: Some("旗舰月卡（30天）".into()),
            code_prefix: Some("KXV-SANDBOX".into()),
            target_tier: Some("std_monthly".into()),
            trial_tokens_granted: None,
            trial_grant_skipped_reason: None,
        }))
    }

    fn create_desktop_api_key(
        &self,
        access_token: &str,
        label: &str,
    ) -> Result<KeyCreateFetch, String> {
        if access_token.trim().is_empty() {
            return Ok(KeyCreateFetch::Unauthorized);
        }
        let mut state = self
            .0
            .lock()
            .map_err(|_| "沙盒账号状态不可用".to_string())?;
        state.issued_keys += 1;
        state.has_gateway_api_key = true;
        let suffix = 123_455 + state.issued_keys;
        let prefix = if label.contains("Codex") {
            "kvx_sandbox_codex_key"
        } else if label.contains("Claude Code") {
            "kvx_sandbox_claudecode_key"
        } else if label.contains("Claude") {
            "kvx_sandbox_claude_key"
        } else if label.contains("Cursor") {
            "kvx_sandbox_cursor_key"
        } else if label.contains("OpenCode") {
            "kvx_sandbox_opencode_key"
        } else {
            "kvx_sandbox_desktop_key"
        };
        Ok(KeyCreateFetch::Created(format!("{prefix}_{suffix}")))
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
#[derive(Default)]
pub struct LiveAccountBackend;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
impl AccountBackend for LiveAccountBackend {
    fn register_personal(&self, email: &str, password: &str) -> Result<ParsedRegister, String> {
        super::live::register_personal(email, password)
    }

    fn verify_email(&self, email: &str, code: &str) -> Result<AccountSession, String> {
        super::live::verify_email(email, code)
    }

    fn resend_code(&self, email: &str) -> Result<ResendResponse, String> {
        super::live::resend_code(email)
    }

    fn login(&self, email: &str, password: &str) -> Result<ParsedLogin, String> {
        super::live::login(email, password)
    }

    fn refresh(&self, email: &str, refresh_token: &str) -> Result<RefreshFetch, String> {
        super::live::refresh(email, refresh_token)
    }

    fn refresh_oidc(&self, refresh_token: &str) -> Result<OidcTokenFetch, String> {
        super::live::refresh_oidc(refresh_token)
    }

    fn exchange_oidc_code(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<OidcTokenFetch, String> {
        super::live::exchange_oidc_code(code, redirect_uri, code_verifier)
    }

    fn fetch_oidc_userinfo_email(&self, access_token: &str) -> Result<Option<String>, String> {
        super::live::fetch_oidc_userinfo_email(access_token)
    }

    fn fetch_desktop_summary(
        &self,
        email: &str,
        access_token: &str,
    ) -> Result<SummaryFetch, String> {
        super::live::fetch_desktop_summary(email, access_token)
    }

    fn fetch_subscription(&self, access_token: &str) -> Result<SubscriptionFetch, String> {
        super::live::fetch_subscription(access_token)
    }

    fn redeem_cdk(&self, access_token: &str, code: &str) -> Result<RedeemFetch, String> {
        super::live::redeem_cdk(access_token, code)
    }

    fn create_desktop_api_key(
        &self,
        access_token: &str,
        label: &str,
    ) -> Result<KeyCreateFetch, String> {
        super::live::create_desktop_api_key(access_token, label)
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
#[derive(Default)]
pub struct KeyringSessionStore;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
impl SessionStore for KeyringSessionStore {
    fn read_session(&self) -> Result<Option<AccountSession>, String> {
        crate::desktop::read_account_session()
    }

    fn save_session(&self, session: &AccountSession) -> Result<(), String> {
        crate::desktop::save_account_session(session)
    }

    fn clear_session(&self) -> Result<(), String> {
        crate::desktop::clear_account_session()
    }
}

enum RefreshOutcome {
    Refreshed(AccountSession),
    SignedOut,
}

pub struct AccountService<B, S> {
    backend: B,
    store: S,
    refresh_lock: Mutex<()>,
    store_lock: Mutex<()>,
    session_epoch: AtomicU64,
}

pub type SandboxAccountService = AccountService<SandboxAccountBackend, MemorySessionStore>;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub type LiveAccountService = AccountService<LiveAccountBackend, KeyringSessionStore>;

impl SandboxAccountService {
    pub fn sandbox() -> Self {
        Self::new(
            SandboxAccountBackend::default(),
            MemorySessionStore::default(),
        )
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
impl LiveAccountService {
    pub fn live() -> Self {
        Self::new(LiveAccountBackend, KeyringSessionStore)
    }
}

impl<B: AccountBackend, S: SessionStore> AccountService<B, S> {
    pub fn new(backend: B, store: S) -> Self {
        Self {
            backend,
            store,
            refresh_lock: Mutex::new(()),
            store_lock: Mutex::new(()),
            session_epoch: AtomicU64::new(0),
        }
    }

    fn save_new_session(&self, session: &AccountSession) -> Result<(), String> {
        let _store = self
            .store_lock
            .lock()
            .map_err(|_| "账号状态同步不可用".to_string())?;
        self.session_epoch.fetch_add(1, Ordering::AcqRel);
        self.store.save_session(session)
    }

    fn clear_broken_session(&self) -> Result<(), String> {
        let _store = self
            .store_lock
            .lock()
            .map_err(|_| "账号状态同步不可用".to_string())?;
        self.session_epoch.fetch_add(1, Ordering::AcqRel);
        self.store.clear_session()
    }

    fn refresh_once(&self, stale: &AccountSession) -> Result<RefreshOutcome, String> {
        let _refresh = self
            .refresh_lock
            .lock()
            .map_err(|_| "账号状态同步不可用".to_string())?;
        let epoch = {
            let _store = self
                .store_lock
                .lock()
                .map_err(|_| "账号状态同步不可用".to_string())?;
            let epoch = self.session_epoch.load(Ordering::Acquire);
            let Some(current) = self.store.read_session()? else {
                return Ok(RefreshOutcome::SignedOut);
            };
            if !current.access_token.is_empty() && current.access_token != stale.access_token {
                return Ok(RefreshOutcome::Refreshed(current));
            }
            epoch
        };

        let refreshed = match stale.auth_origin {
            AuthOrigin::Direct => self.backend.refresh(&stale.email, &stale.refresh_token)?,
            AuthOrigin::Oidc => match self.backend.refresh_oidc(&stale.refresh_token)? {
                OidcTokenFetch::Tokens {
                    access_token,
                    refresh_token,
                } => RefreshFetch::Refreshed(AccountSession {
                    access_token,
                    refresh_token,
                    email: stale.email.clone(),
                    auth_origin: AuthOrigin::Oidc,
                }),
                OidcTokenFetch::Unauthorized => RefreshFetch::Unauthorized,
            },
        };

        let _store = self
            .store_lock
            .lock()
            .map_err(|_| "账号状态同步不可用".to_string())?;
        if self.session_epoch.load(Ordering::Acquire) != epoch {
            return Ok(RefreshOutcome::SignedOut);
        }
        match refreshed {
            RefreshFetch::Refreshed(new_session) => {
                self.store.save_session(&new_session)?;
                Ok(RefreshOutcome::Refreshed(new_session))
            }
            RefreshFetch::Unauthorized => {
                self.store.clear_session()?;
                Ok(RefreshOutcome::SignedOut)
            }
        }
    }

    fn enrich_summary_with_subscription(
        &self,
        access_token: &str,
        mut summary: AccountSummary,
    ) -> AccountSummary {
        if summary.degraded {
            return summary;
        }
        if let Ok(SubscriptionFetch::Ok(sub)) = self.backend.fetch_subscription(access_token) {
            if summary.subscription_plan_name.is_none() {
                summary.subscription_plan_name = sub.plan_display_name;
            }
            if summary.subscription_plan_name_en.is_none() {
                summary.subscription_plan_name_en = sub.plan_display_name_en;
            }
            if summary.subscription_ends_at.is_none() {
                summary.subscription_ends_at = sub.ends_at;
            }
            if summary.tier.is_none() {
                summary.tier = sub.target_tier;
            }
        }
        summary
    }

    fn summary_for_session(&self, session: &AccountSession) -> Result<AccountSummary, String> {
        match self
            .backend
            .fetch_desktop_summary(&session.email, &session.access_token)?
        {
            SummaryFetch::Ok(summary) | SummaryFetch::NotFoundFallback(summary) => {
                Ok(self.enrich_summary_with_subscription(&session.access_token, summary))
            }
            SummaryFetch::Unauthorized => match self.refresh_once(session)? {
                RefreshOutcome::SignedOut => Ok(AccountSummary::signed_out()),
                RefreshOutcome::Refreshed(new_session) => match self
                    .backend
                    .fetch_desktop_summary(&new_session.email, &new_session.access_token)?
                {
                    SummaryFetch::Ok(summary) | SummaryFetch::NotFoundFallback(summary) => Ok(
                        self.enrich_summary_with_subscription(&new_session.access_token, summary),
                    ),
                    SummaryFetch::Unauthorized => {
                        self.clear_broken_session()?;
                        Ok(AccountSummary::signed_out())
                    }
                },
            },
        }
    }

    fn fetch_summary_best_effort(&self, session: &AccountSession) -> AccountSummary {
        match self.summary_for_session(session) {
            Ok(summary) => summary,
            Err(_) => AccountSummary::basic_fallback(&session.email),
        }
    }

    /// Proactively refreshes the stored access token when its remaining TTL is `<= 2h`
    /// or `<= 20%` of its lifetime. Serialized via `refresh_lock`. Never clears the stored
    /// session on transient network/timeout errors — only on explicit `401`/`Unauthorized`
    /// from the refresh endpoint.
    pub fn refresh_if_expiring_soon(&self) -> Result<bool, String> {
        self.refresh_if_expiring_soon_at(unix_now_secs())
    }

    pub(crate) fn refresh_if_expiring_soon_at(&self, now_unix: u64) -> Result<bool, String> {
        let Some(session) = self.store.read_session()? else {
            return Ok(false);
        };
        if !token_needs_proactive_refresh(&session.access_token, now_unix) {
            return Ok(false);
        }
        match self.refresh_once(&session)? {
            RefreshOutcome::Refreshed(_) => Ok(true),
            RefreshOutcome::SignedOut => Ok(false),
        }
    }

    pub fn summary(&self) -> Result<AccountSummary, String> {
        let _ = self.refresh_if_expiring_soon();
        let Some(session) = self.store.read_session()? else {
            return Ok(AccountSummary::signed_out());
        };
        self.summary_for_session(&session)
    }

    pub fn register(&self, email: &str, password: &str) -> Result<RegisterResponse, String> {
        let email = validate_email(email)?;
        let password = validate_password(password)?;
        match self.backend.register_personal(&email, password)? {
            ParsedRegister::Authenticated(session) => {
                self.save_new_session(&session)?;
                let summary = self.fetch_summary_best_effort(&session);
                Ok(RegisterResponse {
                    status: "signed_in".into(),
                    email: session.email,
                    retry_after_seconds: 0,
                    message: "注册成功并已登录".into(),
                    summary: Some(summary),
                })
            }
            ParsedRegister::VerifyRequired {
                email,
                retry_after_seconds,
                message,
            } => Ok(RegisterResponse {
                status: "verify_required".into(),
                email,
                retry_after_seconds,
                message,
                summary: None,
            }),
            ParsedRegister::EmailExists { message } => Ok(RegisterResponse {
                status: "email_exists".into(),
                email,
                retry_after_seconds: 0,
                message,
                summary: None,
            }),
        }
    }

    pub fn verify_email(&self, email: &str, code: &str) -> Result<AccountSummary, String> {
        let email = validate_email(email)?;
        let code = validate_verify_code(code)?;
        let session = self.backend.verify_email(&email, &code)?;
        self.save_new_session(&session)?;
        Ok(self.fetch_summary_best_effort(&session))
    }

    pub fn resend_code(&self, email: &str) -> Result<ResendResponse, String> {
        let email = validate_email(email)?;
        self.backend.resend_code(&email)
    }

    pub fn login(&self, email: &str, password: &str) -> Result<LoginResponse, String> {
        let email = validate_email(email)?;
        if password.is_empty() {
            return Err("请输入密码".into());
        }
        match self.backend.login(&email, password)? {
            ParsedLogin::Authenticated(session) => {
                self.save_new_session(&session)?;
                let summary = match self.summary_for_session(&session) {
                    Ok(summary) if !summary.signed_in => {
                        return Err("登录凭据校验失败，请重试".into());
                    }
                    Ok(summary) => summary,
                    Err(_) => AccountSummary::basic_fallback(&session.email),
                };
                Ok(LoginResponse {
                    status: "signed_in".into(),
                    email: session.email,
                    retry_after_seconds: None,
                    web_login_url: None,
                    message: "登录成功".into(),
                    summary: Some(summary),
                })
            }
            ParsedLogin::TurnstileRequired {
                web_login_url,
                message,
            } => Ok(LoginResponse {
                status: "turnstile_required".into(),
                email,
                retry_after_seconds: None,
                web_login_url: Some(web_login_url),
                message,
                summary: None,
            }),
            ParsedLogin::VerifyRequired {
                email,
                retry_after_seconds,
                message,
            } => Ok(LoginResponse {
                status: "verify_required".into(),
                email,
                retry_after_seconds: Some(retry_after_seconds),
                web_login_url: None,
                message,
                summary: None,
            }),
        }
    }

    /// Completes an OIDC PKCE authorization code exchange, resolves the user email via
    /// `GET /oauth/userinfo` (with `/v1/desktop/summary` fallback), and persists the session
    /// with `AuthOrigin::Oidc`.
    pub fn complete_oidc_exchange(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<AccountSummary, String> {
        let (access_token, refresh_token) =
            match self
                .backend
                .exchange_oidc_code(code, redirect_uri, code_verifier)?
            {
                OidcTokenFetch::Tokens {
                    access_token,
                    refresh_token,
                } => (access_token, refresh_token),
                OidcTokenFetch::Unauthorized => {
                    return Err("浏览器登录授权已失效，请重新登录".into());
                }
            };
        let resolved_email = self
            .backend
            .fetch_oidc_userinfo_email(&access_token)
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut session = AccountSession {
            access_token,
            refresh_token,
            email: resolved_email,
            auth_origin: AuthOrigin::Oidc,
        };
        // Persist the new session BEFORE fetching summary so any 401 refresh path sees
        // the saved session instead of an empty store.
        self.save_new_session(&session)?;
        let summary = self.fetch_summary_best_effort(&session);
        if session.email.is_empty()
            && let Some(summary_email) = summary.email.as_deref()
        {
            session.email = summary_email.to_owned();
            let _ = self.save_new_session(&session);
        }
        Ok(summary)
    }

    pub fn login_with_oidc<F>(
        &self,
        cancel: &AtomicBool,
        open_browser: F,
    ) -> Result<AccountSummary, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let pkce = super::oidc::PkcePair::generate();
        let listener = super::oidc::LoopbackAuthListener::bind()?;
        let redirect_uri = listener.redirect_uri().to_owned();
        let auth_url = super::oidc::build_authorize_url(&redirect_uri, &pkce)?;
        open_browser(&auth_url)?;
        let code = listener.wait_for_code_cancellable(
            &pkce.state,
            std::time::Duration::from_secs(180),
            cancel,
        )?;
        self.complete_oidc_exchange(&code, &redirect_uri, &pkce.code_verifier)
    }

    pub fn redeem_cdk(&self, raw_code: &str) -> Result<RedeemOutcome, String> {
        let code = validate_cdk_code(raw_code)?;
        let Some(session) = self.store.read_session()? else {
            return Err("请先登录 Korvexor 账号后再兑换 CDK".into());
        };
        let redeemed = match self.backend.redeem_cdk(&session.access_token, &code)? {
            RedeemFetch::Redeemed(parsed) => parsed,
            RedeemFetch::Unauthorized => match self.refresh_once(&session)? {
                RefreshOutcome::SignedOut => return Err("登录状态已过期，请重新登录".into()),
                RefreshOutcome::Refreshed(new_session) => {
                    match self.backend.redeem_cdk(&new_session.access_token, &code)? {
                        RedeemFetch::Redeemed(parsed) => parsed,
                        RedeemFetch::Unauthorized => {
                            self.clear_broken_session()?;
                            return Err("登录状态已过期，请重新登录".into());
                        }
                    }
                }
            },
        };
        let mut summary = match self.store.read_session()? {
            Some(current) => self.fetch_summary_best_effort(&current),
            None => AccountSummary::signed_out(),
        };
        if let Some(plan) = &redeemed.plan_display_name {
            summary.subscription_plan_name = Some(plan.clone());
        }
        if let Some(end) = &redeemed.current_period_end {
            summary.subscription_ends_at = Some(end.clone());
        }
        if let Some(tier) = &redeemed.target_tier {
            summary.tier = Some(tier.clone());
        }
        let message = format_redeem_message(&redeemed);
        Ok(RedeemOutcome {
            effect: redeemed.effect,
            duration_days: redeemed.duration_days,
            current_period_end: redeemed.current_period_end,
            plan_display_name: redeemed.plan_display_name,
            code_prefix: redeemed.code_prefix,
            trial_tokens_granted: redeemed.trial_tokens_granted,
            trial_grant_skipped_reason: redeemed.trial_grant_skipped_reason,
            summary,
            message,
        })
    }

    pub fn logout(&self) -> Result<AccountSummary, String> {
        {
            let _store = self
                .store_lock
                .lock()
                .map_err(|_| "账号状态同步不可用".to_string())?;
            self.session_epoch.fetch_add(1, Ordering::AcqRel);
            self.store.clear_session()?;
        }
        Ok(AccountSummary::signed_out())
    }

    pub fn issue_gateway_api_key(&self, label: &str) -> Result<String, String> {
        let Some(session) = self.store.read_session()? else {
            return Err("请先登录 Korvexor 账号".into());
        };
        match self
            .backend
            .create_desktop_api_key(&session.access_token, label)?
        {
            KeyCreateFetch::Created(secret) => Ok(secret),
            KeyCreateFetch::Unauthorized => match self.refresh_once(&session)? {
                RefreshOutcome::SignedOut => Err("登录状态已过期，请重新登录".into()),
                RefreshOutcome::Refreshed(new_session) => match self
                    .backend
                    .create_desktop_api_key(&new_session.access_token, label)?
                {
                    KeyCreateFetch::Created(secret) => Ok(secret),
                    KeyCreateFetch::Unauthorized => {
                        self.clear_broken_session()?;
                        Err("登录状态已过期，请重新登录".into())
                    }
                },
            },
        }
    }

    pub fn auto_apply(
        &self,
        desktop: &mut Desktop,
        client: Option<Client>,
    ) -> Result<AutoApplyOutcome, String> {
        let preloaded_status = client.is_none().then(|| desktop.status());
        self.auto_apply_with(
            client,
            || Ok(preloaded_status.expect("status preloaded when client is None")),
            |target, secret| desktop.apply(target, secret),
        )
    }

    pub fn auto_apply_with<SStatus, SApply>(
        &self,
        client: Option<Client>,
        read_status: SStatus,
        mut apply_client: SApply,
    ) -> Result<AutoApplyOutcome, String>
    where
        SStatus: FnOnce() -> Result<Status, String>,
        SApply: FnMut(Client, &str) -> Result<Action, String>,
    {
        if self.store.read_session()?.is_none() {
            return Err("请先登录 Korvexor 账号".into());
        }

        let targets = match client {
            Some(target) => vec![target],
            None => {
                let status = read_status()?;
                let targets: Vec<Client> = status
                    .clients
                    .into_iter()
                    .filter(|c| c.installed && !c.configured)
                    .map(|c| c.client)
                    .collect();
                if targets.is_empty() {
                    return Err("当前没有需要自动配置的已安装客户端".into());
                }
                targets
            }
        };

        let mut applied = Vec::with_capacity(targets.len());
        let mut succeeded = 0usize;
        let single_target = client.is_some();

        for target in targets {
            let result = (|| -> Result<Action, String> {
                let secret = self.issue_gateway_api_key(client_key_label(target))?;
                let action = apply_client(target, &secret)?;
                drop(secret);
                Ok(action)
            })();
            match result {
                Ok(action) => {
                    succeeded += 1;
                    applied.push(AutoApplyItem {
                        client: target,
                        state: action.state.to_owned(),
                        message: action.message,
                        profile_path: action.profile_path,
                    });
                }
                Err(error) if single_target => return Err(error),
                Err(error) => {
                    applied.push(AutoApplyItem {
                        client: target,
                        state: "error".into(),
                        message: error,
                        profile_path: None,
                    });
                }
            }
        }

        if succeeded == 0 {
            if applied.len() == 1 {
                return Err(applied.pop().expect("single failed item").message);
            }
            let summary_err = applied
                .iter()
                .map(|item| format!("{}: {}", item.client.id(), item.message))
                .collect::<Vec<_>>()
                .join("；");
            return Err(summary_err);
        }

        let summary = match self.store.read_session()? {
            Some(session) => self.fetch_summary_best_effort(&session),
            None => AccountSummary::signed_out(),
        };
        let failed = applied.len() - succeeded;
        let message = if applied.len() == 1 {
            applied[0].message.clone()
        } else if failed == 0 {
            format!("已完成 {} 个客户端的自动配置", applied.len())
        } else {
            format!("部分客户端已自动配置，另有 {failed} 个客户端未完成")
        };

        Ok(AutoApplyOutcome {
            applied,
            summary,
            message,
        })
    }

    pub fn resolve_download_key(
        &self,
        desktop: &Desktop,
        client: Client,
        supplied: Option<&str>,
    ) -> Result<String, String> {
        self.resolve_download_key_with(
            client,
            supplied,
            |c, k| desktop.saved_download_key(c, k),
            |c, secret| desktop.cache_key_if_absent(c, secret),
        )
    }

    pub fn resolve_download_key_with<SRead, SCache>(
        &self,
        client: Client,
        supplied: Option<&str>,
        read_saved: SRead,
        cache_if_absent: SCache,
    ) -> Result<String, String>
    where
        SRead: FnOnce(Client, Option<&str>) -> Result<Option<String>, String>,
        SCache: FnOnce(Client, &str) -> Result<(), String>,
    {
        if let Some(existing) = read_saved(client, supplied)? {
            return Ok(existing);
        }
        if self.store.read_session()?.is_none() {
            return Err("请输入 Gateway API Key，或先登录 Korvexor 账号".into());
        }
        let secret = self.issue_gateway_api_key(client_key_label(client))?;
        let _ = cache_if_absent(client, &secret);
        Ok(secret)
    }

    pub fn refresh_download_key(&self, client: Client) -> Result<Option<String>, String> {
        if self.store.read_session()?.is_none() {
            return Ok(None);
        }
        let secret = self.issue_gateway_api_key(client_key_label(client))?;
        Ok(Some(secret))
    }
}

#[cfg(test)]
mod proactive_refresh_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn make_jwt(iat: u64, exp: u64) -> String {
        fn b64url(bytes: &[u8]) -> String {
            const TABLE: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
            let mut out = String::new();
            let (chunks, rem) = bytes.as_chunks::<3>();
            for c in chunks {
                let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
                out.push(TABLE[((n >> 18) & 63) as usize] as char);
                out.push(TABLE[((n >> 12) & 63) as usize] as char);
                out.push(TABLE[((n >> 6) & 63) as usize] as char);
                out.push(TABLE[(n & 63) as usize] as char);
            }
            match rem {
                [a] => {
                    let n = (*a as u32) << 16;
                    out.push(TABLE[((n >> 18) & 63) as usize] as char);
                    out.push(TABLE[((n >> 12) & 63) as usize] as char);
                }
                [a, b] => {
                    let n = ((*a as u32) << 16) | ((*b as u32) << 8);
                    out.push(TABLE[((n >> 18) & 63) as usize] as char);
                    out.push(TABLE[((n >> 12) & 63) as usize] as char);
                    out.push(TABLE[((n >> 6) & 63) as usize] as char);
                }
                _ => {}
            }
            out
        }
        let payload = format!(r#"{{"iat":{iat},"exp":{exp}}}"#);
        format!("{}.{}.sig", b64url(br#"{"alg":"RS256"}"#), b64url(payload.as_bytes()))
    }

    enum RefreshBehavior {
        Success(String),
        TransientError,
        Unauthorized,
    }

    struct StubBackend {
        behavior: RefreshBehavior,
        refresh_calls: AtomicUsize,
    }

    impl AccountBackend for StubBackend {
        fn register_personal(&self, _: &str, _: &str) -> Result<ParsedRegister, String> {
            unimplemented!()
        }
        fn verify_email(&self, _: &str, _: &str) -> Result<AccountSession, String> {
            unimplemented!()
        }
        fn resend_code(&self, _: &str) -> Result<ResendResponse, String> {
            unimplemented!()
        }
        fn login(&self, _: &str, _: &str) -> Result<ParsedLogin, String> {
            unimplemented!()
        }
        fn refresh(&self, email: &str, _: &str) -> Result<RefreshFetch, String> {
            self.refresh_calls.fetch_add(1, Ordering::AcqRel);
            match &self.behavior {
                RefreshBehavior::Success(new_token) => Ok(RefreshFetch::Refreshed(AccountSession {
                    access_token: new_token.clone(),
                    refresh_token: "new_refresh".into(),
                    email: email.to_owned(),
                    auth_origin: AuthOrigin::Direct,
                })),
                RefreshBehavior::TransientError => Err("连接超时".into()),
                RefreshBehavior::Unauthorized => Ok(RefreshFetch::Unauthorized),
            }
        }
        fn fetch_desktop_summary(&self, email: &str, _: &str) -> Result<SummaryFetch, String> {
            Ok(SummaryFetch::Ok(AccountSummary {
                signed_in: true,
                email: Some(email.to_owned()),
                ..AccountSummary::signed_out()
            }))
        }
        fn create_desktop_api_key(&self, _: &str, _: &str) -> Result<KeyCreateFetch, String> {
            unimplemented!()
        }
    }

    #[test]
    fn proactive_refresh_triggers_only_when_within_threshold_and_preserves_session_on_network_error() {
        let fresh_token = make_jwt(1_000_000, 1_100_000);
        let refreshed_token = make_jwt(1_080_000, 1_180_000);

        // 1. Not expiring soon -> no refresh call.
        let store = MemorySessionStore::with_session(AccountSession {
            access_token: fresh_token.clone(),
            refresh_token: "ref_1".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        });
        let service = AccountService::new(
            StubBackend {
                behavior: RefreshBehavior::Success(refreshed_token.clone()),
                refresh_calls: AtomicUsize::new(0),
            },
            store.clone(),
        );
        assert!(!service.refresh_if_expiring_soon_at(1_050_000).unwrap());
        assert_eq!(service.backend.refresh_calls.load(Ordering::Acquire), 0);

        // 2. Within 20% threshold -> refreshes and persists new session.
        assert!(service.refresh_if_expiring_soon_at(1_080_000).unwrap());
        assert_eq!(service.backend.refresh_calls.load(Ordering::Acquire), 1);
        assert_eq!(
            store.read_session().unwrap().unwrap().access_token,
            refreshed_token
        );

        // 3. Transient network error -> returns Err and NEVER clears session!
        let store_err = MemorySessionStore::with_session(AccountSession {
            access_token: fresh_token.clone(),
            refresh_token: "ref_2".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        });
        let service_err = AccountService::new(
            StubBackend {
                behavior: RefreshBehavior::TransientError,
                refresh_calls: AtomicUsize::new(0),
            },
            store_err.clone(),
        );
        assert!(service_err.refresh_if_expiring_soon_at(1_095_000).is_err());
        let preserved = store_err
            .read_session()
            .unwrap()
            .expect("session must NOT be cleared on transient network error");
        assert_eq!(preserved.access_token, fresh_token);

        // 4. Explicit 401 Unauthorized -> clears session.
        let store_unauth = MemorySessionStore::with_session(AccountSession {
            access_token: fresh_token,
            refresh_token: "ref_3".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        });
        let service_unauth = AccountService::new(
            StubBackend {
                behavior: RefreshBehavior::Unauthorized,
                refresh_calls: AtomicUsize::new(0),
            },
            store_unauth.clone(),
        );
        assert!(!service_unauth.refresh_if_expiring_soon_at(1_095_000).unwrap());
        assert!(store_unauth.read_session().unwrap().is_none());
    }

    #[test]
    fn complete_oidc_exchange_persists_session_before_fetching_summary() {
        struct ObservingBackend {
            store: MemorySessionStore,
            saw_saved_during_summary: AtomicBool,
        }

        impl AccountBackend for ObservingBackend {
            fn register_personal(&self, _: &str, _: &str) -> Result<ParsedRegister, String> {
                unimplemented!()
            }
            fn verify_email(&self, _: &str, _: &str) -> Result<AccountSession, String> {
                unimplemented!()
            }
            fn resend_code(&self, _: &str) -> Result<ResendResponse, String> {
                unimplemented!()
            }
            fn login(&self, _: &str, _: &str) -> Result<ParsedLogin, String> {
                unimplemented!()
            }
            fn refresh(&self, _: &str, _: &str) -> Result<RefreshFetch, String> {
                unimplemented!()
            }
            fn exchange_oidc_code(
                &self,
                _: &str,
                _: &str,
                _: &str,
            ) -> Result<OidcTokenFetch, String> {
                Ok(OidcTokenFetch::Tokens {
                    access_token: "oidc_access_1".into(),
                    refresh_token: "oidc_refresh_1".into(),
                })
            }
            fn fetch_oidc_userinfo_email(&self, _: &str) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn fetch_desktop_summary(
                &self,
                _: &str,
                _: &str,
            ) -> Result<SummaryFetch, String> {
                if self.store.read_session().unwrap().is_some() {
                    self.saw_saved_during_summary.store(true, Ordering::Release);
                }
                Ok(SummaryFetch::Ok(AccountSummary::basic_fallback(
                    "sso@example.com",
                )))
            }
            fn create_desktop_api_key(&self, _: &str, _: &str) -> Result<KeyCreateFetch, String> {
                unimplemented!()
            }
        }

        let store = MemorySessionStore::default();
        let backend = ObservingBackend {
            store: store.clone(),
            saw_saved_during_summary: AtomicBool::new(false),
        };
        let service = AccountService::new(backend, store.clone());
        let summary = service
            .complete_oidc_exchange("code", "http://127.0.0.1/cb", "verifier")
            .expect("oidc exchange should succeed");
        assert!(summary.signed_in);
        assert!(
            service
                .backend
                .saw_saved_during_summary
                .load(Ordering::Acquire),
            "session MUST be saved before fetch_summary_best_effort is called"
        );
        assert_eq!(
            store.read_session().unwrap().unwrap().email,
            "sso@example.com"
        );
    }
}
