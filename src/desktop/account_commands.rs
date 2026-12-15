use super::{AppActivity, Shared};
#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
use gateway_desktop::account::LiveAccountService;
use gateway_desktop::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RegisterResponse, ResendResponse,
    SandboxAccountService, validate_external_url,
};
use gateway_desktop::desktop::Client;
use std::sync::Arc;
use tauri::State;

#[derive(Clone)]
pub(super) struct AccountState {
    sandbox: Arc<SandboxAccountService>,
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    live: Arc<LiveAccountService>,
}

impl Default for AccountState {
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

fn is_sandbox(desktop: &Shared) -> Result<bool, String> {
    Ok(desktop.lock().map_err(|_| "桌面服务不可用")?.is_sandbox())
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
impl AccountState {
    pub(super) fn resolve_live_download_key(
        &self,
        desktop: &Shared,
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
}

#[tauri::command]
pub(super) async fn account_summary(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
) -> Result<AccountSummary, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, summary())
    })
    .await
    .map_err(|_| "无法获取账号状态")?
}

#[tauri::command]
pub(super) async fn account_register(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
    email: String,
    password: String,
) -> Result<RegisterResponse, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, register(&email, &password))
    })
    .await
    .map_err(|_| "注册任务未完成")?
}

#[tauri::command]
pub(super) async fn account_verify_email(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
    email: String,
    code: String,
) -> Result<AccountSummary, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, verify_email(&email, &code))
    })
    .await
    .map_err(|_| "邮箱验证任务未完成")?
}

#[tauri::command]
pub(super) async fn account_resend_code(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
    email: String,
) -> Result<ResendResponse, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, resend_code(&email))
    })
    .await
    .map_err(|_| "重发验证码任务未完成")?
}

#[tauri::command]
pub(super) async fn account_login(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
    email: String,
    password: String,
) -> Result<LoginResponse, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, login(&email, &password))
    })
    .await
    .map_err(|_| "登录任务未完成")?
}

#[tauri::command]
pub(super) async fn account_logout(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
) -> Result<AccountSummary, String> {
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let sandbox = is_sandbox(&desktop)?;
        dispatch!(state, sandbox, logout())
    })
    .await
    .map_err(|_| "退出登录任务未完成")?
}

#[tauri::command]
pub(super) async fn account_auto_apply(
    state: State<'_, AccountState>,
    desktop: State<'_, Shared>,
    activity: State<'_, AppActivity>,
    client: Option<Client>,
) -> Result<AutoApplyOutcome, String> {
    let guard = activity.begin()?;
    let state = state.inner().clone();
    let desktop = Arc::clone(desktop.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let sandbox = is_sandbox(&desktop)?;
        let read_status = || Ok(desktop.lock().map_err(|_| "桌面服务不可用")?.status());
        let apply_client = |target: Client, secret: &str| {
            desktop
                .lock()
                .map_err(|_| "桌面服务不可用")?
                .apply(target, secret)
        };
        dispatch!(
            state,
            sandbox,
            auto_apply_with(client, read_status, apply_client)
        )
    })
    .await
    .map_err(|_| "自动配置任务未完成")?
}

#[tauri::command]
pub(super) fn open_account_link(url: String) -> Result<(), String> {
    let valid = validate_external_url(&url)?;
    open::that(valid).map_err(|_| "无法打开链接".into())
}
