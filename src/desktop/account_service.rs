#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
use crate::account::LiveAccountService;
#[cfg(feature = "desktop")]
use crate::account::validate_external_url;
use crate::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RedeemOutcome, RegisterResponse,
    ResendResponse, SandboxAccountService,
};
use crate::desktop::{Client, Desktop};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AccountRuntime {
    sandbox: Arc<SandboxAccountService>,
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    live: Arc<LiveAccountService>,
}

impl Default for AccountRuntime {
    fn default() -> Self {
        Self {
            sandbox: Arc::new(SandboxAccountService::sandbox()),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            live: Arc::new(LiveAccountService::live()),
        }
    }
}

macro_rules! dispatch {
    ($self:expr, $sandbox:expr, $method:ident ( $($arg:expr),* $(,)? )) => {{
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            if $sandbox {
                $self.sandbox.$method($($arg),*)
            } else {
                $self.live.$method($($arg),*)
            }
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = $sandbox;
            $self.sandbox.$method($($arg),*)
        }
    }};
}

fn is_sandbox(desktop: &Arc<Mutex<Desktop>>) -> Result<bool, String> {
    Ok(desktop.lock().map_err(|_| "桌面服务不可用")?.is_sandbox())
}

#[cfg(feature = "desktop")]
pub fn open_account_link(url: &str) -> Result<(), String> {
    let valid = validate_external_url(url)?;
    open::that_detached(valid).map_err(|_| "无法打开链接".into())
}

impl AccountRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn summary(&self, desktop: &Arc<Mutex<Desktop>>) -> Result<AccountSummary, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, summary())
    }

    pub fn refresh_if_expiring_soon(&self, desktop: &Arc<Mutex<Desktop>>) -> Result<bool, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, refresh_if_expiring_soon())
    }

    pub fn register(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        email: &str,
        password: &str,
    ) -> Result<RegisterResponse, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, register(email, password))
    }

    pub fn verify_email(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        email: &str,
        code: &str,
    ) -> Result<AccountSummary, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, verify_email(email, code))
    }

    pub fn resend_code(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        email: &str,
    ) -> Result<ResendResponse, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, resend_code(email))
    }

    pub fn login(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        email: &str,
        password: &str,
    ) -> Result<LoginResponse, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, login(email, password))
    }

    pub fn login_with_oidc(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        cancel: &AtomicBool,
    ) -> Result<AccountSummary, String> {
        self.login_with_oidc_with_url_slot(desktop, cancel, None)
    }

    pub fn login_with_oidc_with_url_slot(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        cancel: &AtomicBool,
        auth_url_slot: Option<&Arc<Mutex<Option<String>>>>,
    ) -> Result<AccountSummary, String> {
        let sandbox = is_sandbox(desktop)?;
        if sandbox {
            return self
                .sandbox
                .complete_oidc_exchange("sandbox-code", "http://127.0.0.1/callback", "sandbox");
        }
        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            return self.live.login_with_oidc(cancel, |url| {
                if let Some(slot) = auth_url_slot
                    && let Ok(mut guard) = slot.lock()
                {
                    *guard = Some(url.to_owned());
                }
                open::that_detached(url).map_err(|_| "无法打开系统浏览器完成登录".to_string())
            });
        }
        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = (cancel, auth_url_slot);
            self.sandbox
                .complete_oidc_exchange("sandbox-code", "http://127.0.0.1/callback", "sandbox")
        }
    }

    pub fn redeem_cdk(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        code: &str,
    ) -> Result<RedeemOutcome, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, redeem_cdk(code))
    }

    pub fn logout(&self, desktop: &Arc<Mutex<Desktop>>) -> Result<AccountSummary, String> {
        let sandbox = is_sandbox(desktop)?;
        dispatch!(self, sandbox, logout())
    }

    pub fn auto_apply(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        client: Option<Client>,
    ) -> Result<AutoApplyOutcome, String> {
        let sandbox = is_sandbox(desktop)?;
        let read_status = || Ok(desktop.lock().map_err(|_| "桌面服务不可用")?.status());
        let apply_client = |target: Client, secret: &str| {
            desktop
                .lock()
                .map_err(|_| "桌面服务不可用")?
                .apply(target, secret)
        };
        dispatch!(
            self,
            sandbox,
            auto_apply_with(client, read_status, apply_client)
        )
    }

    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    pub fn resolve_live_download_key(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        client: Client,
        supplied: Option<&str>,
    ) -> Result<String, String> {
        let read_saved = |target: Client, key: Option<&str>| {
            desktop
                .lock()
                .map_err(|_| "桌面服务不可用")?
                .saved_download_key(target, key)
        };
        let cache_if_absent = |target: Client, secret: &str| {
            desktop
                .lock()
                .map_err(|_| "桌面服务不可用")?
                .cache_key_if_absent(target, secret)
        };
        self.live
            .resolve_download_key_with(client, supplied, read_saved, cache_if_absent)
    }

    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    pub fn refresh_live_download_key(&self, client: Client) -> Result<Option<String>, String> {
        self.live.refresh_download_key(client)
    }

    #[cfg(feature = "desktop")]
    pub fn open_account_link(url: &str) -> Result<(), String> {
        open_account_link(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox_desktop() -> Arc<Mutex<Desktop>> {
        Arc::new(Mutex::new(
            Desktop::sandbox().expect("sandbox desktop should initialize"),
        ))
    }

    #[test]
    fn sandbox_summary_starts_signed_out() {
        let runtime = AccountRuntime::new();
        let desktop = sandbox_desktop();

        let summary = runtime.summary(&desktop).expect("summary should succeed");
        assert!(!summary.signed_in);
        assert_eq!(summary.workspace_mode, "signed_out");
    }

    #[test]
    fn sandbox_register_verify_resend_and_logout_flow() {
        let runtime = AccountRuntime::new();
        let desktop = sandbox_desktop();

        let reg = runtime
            .register(&desktop, "alice@example.com", "Password123!")
            .expect("register should succeed");
        assert_eq!(reg.status, "verify_required");
        assert_eq!(reg.email, "alice@example.com");

        let resend = runtime
            .resend_code(&desktop, "alice@example.com")
            .expect("resend should succeed");
        assert_eq!(resend.email, "alice@example.com");

        let err = runtime
            .verify_email(&desktop, "alice@example.com", "000000")
            .expect_err("wrong verification code must fail");
        assert!(err.contains("123456"));

        let verified = runtime
            .verify_email(&desktop, "alice@example.com", "123456")
            .expect("verify_email should succeed");
        assert!(verified.signed_in);
        assert_eq!(verified.email.as_deref(), Some("alice@example.com"));

        let summary = runtime.summary(&desktop).expect("summary should succeed");
        assert!(summary.signed_in);

        let signed_out = runtime.logout(&desktop).expect("logout should succeed");
        assert!(!signed_out.signed_in);
        assert_eq!(signed_out.workspace_mode, "signed_out");
    }

    #[test]
    fn sandbox_oidc_login_and_cdk_redemption_flow() {
        let runtime = AccountRuntime::new();
        let desktop = sandbox_desktop();
        let cancel = AtomicBool::new(false);

        let summary = runtime
            .login_with_oidc(&desktop, &cancel)
            .expect("sandbox OIDC login should succeed");
        assert!(summary.signed_in);
        assert_eq!(summary.email.as_deref(), Some("sandbox-sso@korvexor.cn"));

        let redeemed = runtime
            .redeem_cdk(&desktop, " ｋｘｖ－ｓａｎｄｂｏｘ－ｐｒｏ ")
            .expect("sandbox CDK redeem should succeed");
        assert_eq!(redeemed.effect, "ACTIVATED");
        assert_eq!(redeemed.duration_days, 30);
        assert_eq!(redeemed.summary.tier.as_deref(), Some("std_monthly"));
        assert!(redeemed.message.contains("旗舰月卡（30天）"));
    }

    #[test]
    fn sandbox_login_and_auto_apply_flow() {
        let runtime = AccountRuntime::new();
        let desktop = sandbox_desktop();

        let login = runtime
            .login(&desktop, "bob@example.com", "Password123!")
            .expect("login should succeed");
        assert_eq!(login.status, "signed_in");
        assert!(login.summary.as_ref().is_some_and(|s| s.signed_in));

        let outcome = runtime
            .auto_apply(&desktop, Some(Client::Codex))
            .expect("auto_apply should succeed");
        assert_eq!(outcome.applied.len(), 1);
        assert_eq!(outcome.applied[0].client, Client::Codex);
        assert!(outcome.summary.has_gateway_api_key);

        let status = desktop.lock().unwrap().status();
        let codex = status
            .clients
            .iter()
            .find(|c| c.client == Client::Codex)
            .expect("codex state present");
        assert!(codex.configured);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn open_account_link_rejects_untrusted_url() {
        let err = AccountRuntime::open_account_link("https://evil.example.com/login")
            .expect_err("untrusted host must be rejected");
        assert!(err.contains("Korvexor"));
    }
}
