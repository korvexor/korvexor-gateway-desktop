use super::{
    ACCOUNTS_ROOT, AccountSession, AccountSummary, KeyCreateFetch, ParsedLogin, ParsedRegister,
    RefreshFetch, RegisterResponse, ResendResponse, SummaryFetch, LoginResponse, validate_email,
    validate_password, validate_verify_code,
};
use crate::desktop::{Action, Client, Desktop, Status};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const SANDBOX_VERIFY_CODE: &str = "123456";
const SANDBOX_RETRY_AFTER_SECONDS: u64 = 60;
const SANDBOX_TRIAL_TOKENS: u64 = 100_000;

pub fn client_key_label(client: Client) -> &'static str {
    match client {
        Client::Codex => "Korvexor Desktop (Codex)",
        Client::Claude => "Korvexor Desktop (Claude)",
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
    fn fetch_desktop_summary(&self, email: &str, access_token: &str) -> Result<SummaryFetch, String>;
    fn create_desktop_api_key(&self, access_token: &str, label: &str) -> Result<KeyCreateFetch, String>;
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
        }))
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
        Ok(SummaryFetch::Ok(AccountSummary {
            signed_in: true,
            email: (!email.trim().is_empty()).then(|| email.trim().to_owned()),
            tenant_id: Some("sandbox-tenant".into()),
            tenant_name: Some("Korvexor 体验空间".into()),
            tier: Some("trial".into()),
            workspace_mode: "trial".into(),
            call_ready: true,
            has_byok_credential: false,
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
            ..AccountSummary::signed_out()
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
        } else if label.contains("Claude") {
            "kvx_sandbox_claude_key"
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

    fn fetch_desktop_summary(
        &self,
        email: &str,
        access_token: &str,
    ) -> Result<SummaryFetch, String> {
        super::live::fetch_desktop_summary(email, access_token)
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
        Self::new(SandboxAccountBackend::default(), MemorySessionStore::default())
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
        let refreshed = self.backend.refresh(&stale.email, &stale.refresh_token)?;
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

    fn summary_for_session(&self, session: &AccountSession) -> Result<AccountSummary, String> {
        match self
            .backend
            .fetch_desktop_summary(&session.email, &session.access_token)?
        {
            SummaryFetch::Ok(summary) | SummaryFetch::NotFoundFallback(summary) => Ok(summary),
            SummaryFetch::Unauthorized => match self.refresh_once(session)? {
                RefreshOutcome::SignedOut => Ok(AccountSummary::signed_out()),
                RefreshOutcome::Refreshed(new_session) => match self
                    .backend
                    .fetch_desktop_summary(&new_session.email, &new_session.access_token)?
                {
                    SummaryFetch::Ok(summary) | SummaryFetch::NotFoundFallback(summary) => {
                        Ok(summary)
                    }
                    SummaryFetch::Unauthorized => Err("登录状态已过期，请重新登录".into()),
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

    pub fn summary(&self) -> Result<AccountSummary, String> {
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
                let summary = self.fetch_summary_best_effort(&session);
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
                    KeyCreateFetch::Unauthorized => Err("登录状态已过期，请重新登录".into()),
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
}
