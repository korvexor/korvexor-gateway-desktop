use crate::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RedeemOutcome, RegisterResponse,
    ResendResponse,
};
use crate::desktop::account_service::AccountRuntime;
use crate::desktop::autostart::{self, AutostartStatus};
use crate::desktop::installer_jobs::{InstallProgress, InstallerJobs};
use crate::desktop::paths;
use crate::desktop::settings::{self, AppSettings};
use crate::desktop::updater::{
    InstallOutcome, PendingUpdate, StagedUpdate, UpdateCancel, UpdateCheckOutcome, UpdateProgress,
    UpdateRuntime,
};
use crate::desktop::{Action, Client, Desktop, Status};
pub use crate::storage::{
    DiagnosticClientSummaryItem, DiagnosticReportPreview, DiagnosticReportUploadResult,
    NewDiagnosticEvent,
};
use crate::ui::model::{ClientOperation, WEBSITE_URL};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, TryLockError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const AUTO_REFRESH_ACTIVE_INTERVAL_SECS: u64 = 45;
pub const AUTO_REFRESH_HIDDEN_INTERVAL_SECS: u64 = 300;
pub const FOCUS_REFRESH_DEBOUNCE_SECS: u64 = 15;
pub const PROACTIVE_TOKEN_REFRESH_INTERVAL_SECS: u64 = 15 * 60;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportDir {
    AppData,
    Logs,
    Downloads,
    Updates,
    Cache,
}

#[derive(Clone, Default)]
pub struct AppActivity(Arc<AtomicBool>);

pub struct ActivityGuard(Arc<AtomicBool>);

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl AppActivity {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&self) -> Result<ActivityGuard, String> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ActivityGuard(Arc::clone(&self.0)))
            .map_err(|_| "请等待当前操作完成".into())
    }

    pub fn in_progress(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

pub enum WorkerCommand {
    RefreshStatus,
    AutoRefresh {
        include_account: bool,
        account_epoch: u64,
    },
    OperateClient {
        client: Client,
        operation: ClientOperation,
        key: Option<String>,
    },
    RefreshAccount {
        epoch: u64,
    },
    Register {
        email: String,
        password: String,
    },
    VerifyEmail {
        email: String,
        code: String,
    },
    ResendCode {
        email: String,
    },
    Login {
        email: String,
        password: String,
    },
    StartOidcLogin,
    ReopenOidcBrowser,
    CancelOidcLogin,
    RedeemCdk {
        code: String,
    },
    Logout,
    AutoApply {
        client: Option<Client>,
    },
    RunAllDiagnostics,
    LoadCursorSetupKey,
    OpenConfigDir {
        client: Client,
    },
    LaunchClient {
        client: Client,
    },
    HydrateInstallers,
    PrepareInstaller {
        client: Client,
        key: Option<String>,
    },
    CancelInstaller {
        client: Client,
    },
    OpenInstaller {
        client: Client,
    },
    LoadSettings,
    SaveSettings(AppSettings),
    SetLaunchOnStartup(bool),
    OpenSupportDir(SupportDir),
    HydrateStagedUpdate,
    CheckUpdate {
        manual: bool,
    },
    DownloadUpdate {
        update: PendingUpdate,
    },
    CancelUpdateDownload,
    ApplyStagedUpdate {
        version: String,
    },
    SkipUpdateVersion(String),
    InstallUpdate {
        version: String,
    },
    CancelUpdate,
    OpenAccountLink {
        url: String,
    },
    OpenDownload {
        client: Client,
    },
    OpenWebsite,
    PreviewDiagnosticReport {
        consent_mode: String,
        locale: String,
    },
    UploadDiagnosticReport {
        payload_json: String,
    },
    ClearDiagnosticEvents,
}

impl fmt::Debug for WorkerCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RefreshStatus => write!(f, "RefreshStatus"),
            Self::AutoRefresh {
                include_account,
                account_epoch,
            } => f
                .debug_struct("AutoRefresh")
                .field("include_account", include_account)
                .field("account_epoch", account_epoch)
                .finish(),
            Self::OperateClient {
                client,
                operation,
                key,
            } => f
                .debug_struct("OperateClient")
                .field("client", client)
                .field("operation", operation)
                .field("key", &key.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::RefreshAccount { epoch } => f
                .debug_struct("RefreshAccount")
                .field("epoch", epoch)
                .finish(),
            Self::Register { email, .. } => f
                .debug_struct("Register")
                .field("email", email)
                .field("password", &"[REDACTED]")
                .finish(),
            Self::VerifyEmail { email, .. } => f
                .debug_struct("VerifyEmail")
                .field("email", email)
                .field("code", &"[REDACTED]")
                .finish(),
            Self::ResendCode { email } => {
                f.debug_struct("ResendCode").field("email", email).finish()
            }
            Self::Login { email, .. } => f
                .debug_struct("Login")
                .field("email", email)
                .field("password", &"[REDACTED]")
                .finish(),
            Self::StartOidcLogin => write!(f, "StartOidcLogin"),
            Self::ReopenOidcBrowser => write!(f, "ReopenOidcBrowser"),
            Self::CancelOidcLogin => write!(f, "CancelOidcLogin"),
            Self::RedeemCdk { .. } => f
                .debug_struct("RedeemCdk")
                .field("code", &"[REDACTED]")
                .finish(),
            Self::Logout => write!(f, "Logout"),
            Self::AutoApply { client } => {
                f.debug_struct("AutoApply").field("client", client).finish()
            }
            Self::RunAllDiagnostics => write!(f, "RunAllDiagnostics"),
            Self::LoadCursorSetupKey => write!(f, "LoadCursorSetupKey"),
            Self::OpenConfigDir { client } => f
                .debug_struct("OpenConfigDir")
                .field("client", client)
                .finish(),
            Self::LaunchClient { client } => f
                .debug_struct("LaunchClient")
                .field("client", client)
                .finish(),
            Self::HydrateInstallers => write!(f, "HydrateInstallers"),
            Self::PrepareInstaller { client, key } => f
                .debug_struct("PrepareInstaller")
                .field("client", client)
                .field("key", &key.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::CancelInstaller { client } => f
                .debug_struct("CancelInstaller")
                .field("client", client)
                .finish(),
            Self::OpenInstaller { client } => f
                .debug_struct("OpenInstaller")
                .field("client", client)
                .finish(),
            Self::LoadSettings => write!(f, "LoadSettings"),
            Self::SaveSettings(settings) => {
                f.debug_tuple("SaveSettings").field(settings).finish()
            }
            Self::SetLaunchOnStartup(enabled) => {
                f.debug_tuple("SetLaunchOnStartup").field(enabled).finish()
            }
            Self::OpenSupportDir(dir) => f.debug_tuple("OpenSupportDir").field(dir).finish(),
            Self::HydrateStagedUpdate => write!(f, "HydrateStagedUpdate"),
            Self::CheckUpdate { manual } => f
                .debug_struct("CheckUpdate")
                .field("manual", manual)
                .finish(),
            Self::DownloadUpdate { update } => f
                .debug_struct("DownloadUpdate")
                .field("version", &update.version)
                .finish(),
            Self::CancelUpdateDownload => write!(f, "CancelUpdateDownload"),
            Self::ApplyStagedUpdate { version } => f
                .debug_struct("ApplyStagedUpdate")
                .field("version", version)
                .finish(),
            Self::SkipUpdateVersion(version) => {
                f.debug_tuple("SkipUpdateVersion").field(version).finish()
            }
            Self::InstallUpdate { version } => f
                .debug_struct("InstallUpdate")
                .field("version", version)
                .finish(),
            Self::CancelUpdate => write!(f, "CancelUpdate"),
            Self::OpenAccountLink { url } => {
                f.debug_struct("OpenAccountLink").field("url", url).finish()
            }
            Self::OpenDownload { client } => f
                .debug_struct("OpenDownload")
                .field("client", client)
                .finish(),
            Self::OpenWebsite => write!(f, "OpenWebsite"),
            Self::PreviewDiagnosticReport {
                consent_mode,
                locale,
            } => f
                .debug_struct("PreviewDiagnosticReport")
                .field("consent_mode", consent_mode)
                .field("locale", locale)
                .finish(),
            Self::UploadDiagnosticReport { payload_json } => f
                .debug_struct("UploadDiagnosticReport")
                .field("payload_bytes", &payload_json.len())
                .finish(),
            Self::ClearDiagnosticEvents => write!(f, "ClearDiagnosticEvents"),
        }
    }
}

fn is_plain_real_dir(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

fn open_verified_directory(target: &Path, err_msg: &str) -> Result<(), String> {
    if !is_plain_real_dir(target) {
        return Err(err_msg.to_string());
    }
    #[cfg(windows)]
    {
        let explorer = paths::system_windows_dir()
            .map_err(|_| err_msg.to_string())?
            .join("explorer.exe");
        std::process::Command::new(explorer)
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|_| err_msg.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        if target.extension().and_then(|e| e.to_str()) == Some("app") {
            return Err(err_msg.to_string());
        }
        std::process::Command::new("/usr/bin/open")
            .args(["-a", "Finder"])
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|_| err_msg.to_string())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        open::that_detached(target).map_err(|_| err_msg.to_string())
    }
}

pub enum AppEvent {
    StatusLoaded(Result<Status, String>),
    AutoRefreshCompleted {
        status: Status,
        account: Option<Box<AccountSummary>>,
        account_epoch: u64,
        completed_at_unix: u64,
    },
    ClientOperated {
        client: Client,
        operation: ClientOperation,
        result: Result<(Action, Status), String>,
        fallback_status: Option<Status>,
    },
    AccountLoaded {
        epoch: u64,
        result: Result<Box<AccountSummary>, String>,
    },
    Registered {
        email: String,
        result: Result<Box<RegisterResponse>, String>,
        status: Option<Status>,
    },
    EmailVerified {
        result: Result<Box<AccountSummary>, String>,
        status: Option<Status>,
    },
    CodeResent(Result<ResendResponse, String>),
    LoggedIn {
        result: Result<Box<LoginResponse>, String>,
        status: Option<Status>,
    },
    OidcLoggedIn {
        result: Result<Box<AccountSummary>, String>,
        status: Option<Status>,
    },
    CdkRedeemed {
        result: Result<Box<RedeemOutcome>, String>,
        session_expired: bool,
    },
    LoggedOut(Result<Box<AccountSummary>, String>),
    AutoApplied {
        client: Option<Client>,
        result: Result<Box<AutoApplyOutcome>, String>,
        status: Option<Status>,
        summary: Option<Box<AccountSummary>>,
    },
    DiagnosticClientFinished {
        client: Client,
        result: Result<Action, String>,
    },
    DiagnosticsAllFinished {
        status: Option<Status>,
    },
    CursorSetupKeyLoaded {
        result: Result<Option<String>, String>,
    },
    InstallerHydrated {
        client: Client,
        progress: Option<InstallProgress>,
    },
    InstallerProgress {
        client: Client,
        progress: InstallProgress,
    },
    InstallerPrepared {
        client: Client,
        result: Result<InstallProgress, String>,
        fallback_progress: Option<InstallProgress>,
        status: Option<Status>,
    },
    InstallerCancelled {
        client: Client,
        result: Result<bool, String>,
    },
    InstallerOpened {
        client: Client,
        result: Result<InstallProgress, String>,
    },
    SettingsLoaded {
        settings: AppSettings,
        autostart: AutostartStatus,
    },
    SettingsSaved(Result<AppSettings, String>),
    AutostartUpdated {
        result: Result<AutostartStatus, String>,
        settings: AppSettings,
    },
    StagedUpdateHydrated(Option<StagedUpdate>),
    UpdateChecked {
        manual: bool,
        result: Result<UpdateCheckOutcome, String>,
    },
    UpdateDownloadProgress {
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    UpdateDownloadFinished {
        version: String,
        result: Result<StagedUpdate, String>,
    },
    UpdateProgress(UpdateProgress),
    UpdateInstalled(InstallOutcome),
    UpdateInstallFailed(String),
    ExternalLinkOpened {
        client: Option<Client>,
        result: Result<(), String>,
    },
    DiagnosticReportPreviewReady(Result<DiagnosticReportPreview, String>),
    DiagnosticReportUploaded(Result<DiagnosticReportUploadResult, String>),
    DiagnosticEventsCleared(Result<usize, String>),
}

fn cache_account_summary(desktop: &Arc<Mutex<Desktop>>, summary: &AccountSummary) {
    let Ok(service) = desktop.lock() else {
        return;
    };
    if service.is_sandbox() {
        return;
    }
    let store = service.state_store();
    if summary.signed_in && !summary.degraded {
        let _ = store.save_account_summary(summary);
    } else if !summary.signed_in {
        let _ = store.clear_account_summary();
    }
}

fn record_diag_error(
    desktop: &Arc<Mutex<Desktop>>,
    component: &str,
    error_code: &str,
    client: Option<Client>,
    message: &str,
) {
    let Ok(service) = desktop.lock() else {
        return;
    };
    let store = service.state_store();
    let _ = store.record_diagnostic_event(&NewDiagnosticEvent {
        level: "error".into(),
        component: component.into(),
        error_code: error_code.into(),
        message: message.into(),
        client: client.map(|c| c.id().to_owned()),
        http_status: None,
        latency_ms: None,
    });
}

pub struct Worker {
    desktop: Arc<Mutex<Desktop>>,
    account: AccountRuntime,
    installers: InstallerJobs,
    updater: UpdateRuntime,
    update_cancel: UpdateCancel,
    update_download_active: Arc<AtomicBool>,
    installer_download_active: Arc<AtomicBool>,
    auto_refresh_active: Arc<AtomicBool>,
    oidc_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    oidc_auth_url: Arc<Mutex<Option<String>>>,
    activity: AppActivity,
    installed_executable: Option<PathBuf>,
    tx: mpsc::Sender<AppEvent>,
    ctx: egui::Context,
    token_refresh_stop: Arc<(Mutex<bool>, Condvar)>,
    token_refresh_handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn new(
        desktop: Arc<Mutex<Desktop>>,
        installed_executable: Option<PathBuf>,
        tx: mpsc::Sender<AppEvent>,
        ctx: egui::Context,
    ) -> Self {
        let account = AccountRuntime::new();
        let token_refresh_stop = Arc::new((Mutex::new(false), Condvar::new()));
        let token_refresh_handle = Self::spawn_proactive_token_refresher(
            Arc::clone(&desktop),
            account.clone(),
            Arc::clone(&token_refresh_stop),
            Duration::from_secs(PROACTIVE_TOKEN_REFRESH_INTERVAL_SECS),
        );
        Self {
            desktop,
            account,
            installers: InstallerJobs::new(),
            updater: UpdateRuntime::new(),
            update_cancel: UpdateCancel::new(),
            update_download_active: Arc::new(AtomicBool::new(false)),
            installer_download_active: Arc::new(AtomicBool::new(false)),
            auto_refresh_active: Arc::new(AtomicBool::new(false)),
            oidc_cancel: Arc::new(Mutex::new(None)),
            oidc_auth_url: Arc::new(Mutex::new(None)),
            activity: AppActivity::new(),
            installed_executable,
            tx,
            ctx,
            token_refresh_stop,
            token_refresh_handle,
        }
    }

    fn spawn_proactive_token_refresher(
        desktop: Arc<Mutex<Desktop>>,
        account: AccountRuntime,
        stop_signal: Arc<(Mutex<bool>, Condvar)>,
        interval: Duration,
    ) -> Option<JoinHandle<()>> {
        std::thread::Builder::new()
            .name("korvexor-token-refresh".into())
            .spawn(move || {
                let (lock, cvar) = &*stop_signal;
                let mut stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !*stopped {
                    let (guard, _) = cvar
                        .wait_timeout(stopped, interval)
                        .unwrap_or_else(|e| e.into_inner());
                    stopped = guard;
                    if *stopped {
                        break;
                    }
                    drop(stopped);
                    let _ = account.refresh_if_expiring_soon(&desktop);
                    stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                }
            })
            .ok()
    }

    pub fn in_progress(&self) -> bool {
        self.activity.in_progress()
    }

    pub fn is_update_downloading(&self) -> bool {
        self.update_download_active.load(Ordering::Acquire)
    }

    pub fn is_installer_downloading(&self) -> bool {
        self.installer_download_active.load(Ordering::Acquire)
    }

    pub fn is_auto_refreshing(&self) -> bool {
        self.auto_refresh_active.load(Ordering::Acquire)
    }

    pub fn cancel_background_update_download(&self) {
        self.update_cancel.cancel();
    }

    fn emit(tx: &mpsc::Sender<AppEvent>, ctx: &egui::Context, event: AppEvent) {
        let _ = tx.send(event);
        ctx.request_repaint();
    }

    pub fn dispatch(&self, command: WorkerCommand) {
        match command {
            WorkerCommand::RefreshStatus => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .map(|d| d.status());
                    Self::emit(&tx, &ctx, AppEvent::StatusLoaded(result));
                });
            }

            WorkerCommand::AutoRefresh {
                include_account,
                account_epoch,
            } => {
                // Non-intrusive background refresh: NEVER acquires `AppActivity`, skips silently
                // when an explicit user operation or another auto-refresh is already running.
                if self.activity.in_progress() {
                    return;
                }
                if self
                    .auto_refresh_active
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return;
                }
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let active_flag = Arc::clone(&self.auto_refresh_active);
                let activity = self.activity.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    struct FlagReset(Arc<AtomicBool>);
                    impl Drop for FlagReset {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Release);
                        }
                    }
                    let _reset = FlagReset(active_flag);

                    let status = match desktop.try_lock() {
                        Ok(service) => service.status(),
                        Err(TryLockError::WouldBlock) | Err(TryLockError::Poisoned(_)) => return,
                    };
                    if activity.in_progress() {
                        return;
                    }
                    let account_summary = if include_account {
                        let summary = account.summary(&desktop).ok();
                        if let Some(ref s) = summary {
                            cache_account_summary(&desktop, s);
                        }
                        summary.map(Box::new)
                    } else {
                        None
                    };
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::AutoRefreshCompleted {
                            status,
                            account: account_summary,
                            account_epoch,
                            completed_at_unix: unix_now_secs(),
                        },
                    );
                });
            }

            WorkerCommand::OperateClient {
                client,
                operation,
                key,
            } => {
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(error) => {
                        Self::emit(
                            &self.tx,
                            &self.ctx,
                            AppEvent::ClientOperated {
                                client,
                                operation,
                                result: Err(error),
                                fallback_status: None,
                            },
                        );
                        return;
                    }
                };
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let (result, fallback_status) = {
                        match desktop.lock() {
                            Ok(mut service) => {
                                let op_result = match operation {
                                    ClientOperation::Apply => match key
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|k| !k.is_empty())
                                    {
                                        Some(secret) => service.apply(client, secret),
                                        None => service.apply_using_saved_key(client),
                                    },
                                    ClientOperation::TestInference => {
                                        service.test_inference(client)
                                    }
                                    ClientOperation::Restart => Ok(service.restart(client)),
                                    ClientOperation::Restore => service.restore(client),
                                    ClientOperation::ConfirmImport => {
                                        service.confirm_manual_import(client)
                                    }
                                    ClientOperation::ConfirmRestore => {
                                        service.confirm_manual_restore(client)
                                    }
                                };
                                let status = service.status();
                                match op_result {
                                    Ok(action) => (Ok((action, status)), None),
                                    Err(error) => {
                                        let code = match operation {
                                            ClientOperation::TestInference => "GATEWAY_TEST_FAILED",
                                            ClientOperation::Apply => "CLIENT_APPLY_FAILED",
                                            ClientOperation::Restore => "CLIENT_RESTORE_FAILED",
                                            _ => "CLIENT_OP_FAILED",
                                        };
                                        let _ = service.state_store().record_diagnostic_event(
                                            &NewDiagnosticEvent {
                                                level: "error".into(),
                                                component: "gateway".into(),
                                                error_code: code.into(),
                                                message: error.clone(),
                                                client: Some(client.id().to_owned()),
                                                http_status: None,
                                                latency_ms: None,
                                            },
                                        );
                                        (Err(error), Some(status))
                                    }
                                }
                            }
                            Err(_) => (Err("桌面服务不可用".into()), None),
                        }
                    };
                    drop(guard);
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ClientOperated {
                            client,
                            operation,
                            result,
                            fallback_status,
                        },
                    );
                });
            }

            WorkerCommand::RefreshAccount { epoch } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = match account.summary(&desktop) {
                        Ok(summary) => {
                            cache_account_summary(&desktop, &summary);
                            Ok(Box::new(summary))
                        }
                        Err(error) => {
                            record_diag_error(&desktop, "auth", "ACCOUNT_REFRESH_FAILED", None, &error);
                            let cached = desktop
                                .lock()
                                .ok()
                                .and_then(|d| d.cached_account_summary())
                                .map(|mut s| {
                                    s.degraded = true;
                                    Box::new(s)
                                });
                            match cached {
                                Some(summary) => Ok(summary),
                                None => Err(error),
                            }
                        }
                    };
                    Self::emit(&tx, &ctx, AppEvent::AccountLoaded { epoch, result });
                });
            }

            WorkerCommand::Register { email, password } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.register(&desktop, &email, &password).map(Box::new);
                    let status = if let Ok(ref resp) = result
                        && matches!(resp.status.as_str(), "signed_in" | "verified_immediately")
                    {
                        desktop.lock().ok().map(|d| d.status())
                    } else {
                        None
                    };
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::Registered {
                            email,
                            result,
                            status,
                        },
                    );
                });
            }

            WorkerCommand::VerifyEmail { email, code } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.verify_email(&desktop, &email, &code).map(Box::new);
                    let status = if result.is_ok() {
                        desktop.lock().ok().map(|d| d.status())
                    } else {
                        None
                    };
                    Self::emit(&tx, &ctx, AppEvent::EmailVerified { result, status });
                });
            }

            WorkerCommand::ResendCode { email } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.resend_code(&desktop, &email);
                    Self::emit(&tx, &ctx, AppEvent::CodeResent(result));
                });
            }

            WorkerCommand::Login { email, password } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.login(&desktop, &email, &password).map(Box::new);
                    match &result {
                        Ok(resp) => {
                            if let Some(ref summary) = resp.summary {
                                cache_account_summary(&desktop, summary);
                            }
                        }
                        Err(error) => {
                            record_diag_error(&desktop, "auth", "LOGIN_FAILED", None, error);
                        }
                    }
                    let status = if let Ok(ref resp) = result
                        && resp.status == "signed_in"
                    {
                        desktop.lock().ok().map(|d| d.status())
                    } else {
                        None
                    };
                    Self::emit(&tx, &ctx, AppEvent::LoggedIn { result, status });
                });
            }

            WorkerCommand::StartOidcLogin => {
                let cancel_flag = Arc::new(AtomicBool::new(false));
                if let Ok(mut slot) = self.oidc_cancel.lock()
                    && let Some(prev) = slot.replace(Arc::clone(&cancel_flag))
                {
                    prev.store(true, Ordering::Release);
                }
                if let Ok(mut url_slot) = self.oidc_auth_url.lock() {
                    *url_slot = None;
                }
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let oidc_cancel_slot = Arc::clone(&self.oidc_cancel);
                let oidc_url_slot = Arc::clone(&self.oidc_auth_url);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account
                        .login_with_oidc_with_url_slot(&desktop, &cancel_flag, Some(&oidc_url_slot))
                        .map(Box::new);
                    match &result {
                        Ok(summary) => cache_account_summary(&desktop, summary),
                        Err(error) => {
                            record_diag_error(&desktop, "auth", "OIDC_LOGIN_FAILED", None, error);
                        }
                    }
                    if let Ok(mut slot) = oidc_cancel_slot.lock()
                        && slot
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &cancel_flag))
                    {
                        *slot = None;
                        if let Ok(mut url_slot) = oidc_url_slot.lock() {
                            *url_slot = None;
                        }
                    }
                    let status = if result.is_ok() {
                        desktop.lock().ok().map(|d| d.status())
                    } else {
                        None
                    };
                    Self::emit(&tx, &ctx, AppEvent::OidcLoggedIn { result, status });
                });
            }

            WorkerCommand::ReopenOidcBrowser => {
                let url = self
                    .oidc_auth_url
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone());
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = match url {
                        Some(target) => AccountRuntime::open_account_link(&target),
                        None => AccountRuntime::open_account_link(crate::account::ACCOUNTS_ROOT),
                    };
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: None,
                            result,
                        },
                    );
                });
            }

            WorkerCommand::CancelOidcLogin => {
                if let Ok(mut slot) = self.oidc_cancel.lock()
                    && let Some(flag) = slot.take()
                {
                    flag.store(true, Ordering::Release);
                }
                if let Ok(mut url_slot) = self.oidc_auth_url.lock() {
                    *url_slot = None;
                }
            }

            WorkerCommand::RedeemCdk { code } => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.redeem_cdk(&desktop, &code).map(Box::new);
                    let session_expired = match &result {
                        Ok(_) => false,
                        Err(msg) => {
                            let msg_indicates_expired = msg.contains("登录状态已过期")
                                || msg.contains("请重新登录")
                                || msg.contains("请先登录");
                            let store_cleared = {
                                #[cfg(all(
                                    feature = "live",
                                    any(windows, target_os = "macos"),
                                    not(debug_assertions)
                                ))]
                                {
                                    desktop.lock().ok().is_some_and(|d| {
                                        !d.is_sandbox() && d.cached_account_email().is_none()
                                    })
                                }
                                #[cfg(not(all(
                                    feature = "live",
                                    any(windows, target_os = "macos"),
                                    not(debug_assertions)
                                )))]
                                {
                                    false
                                }
                            };
                            msg_indicates_expired || store_cleared
                        }
                    };
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::CdkRedeemed {
                            result,
                            session_expired,
                        },
                    );
                });
            }

            WorkerCommand::Logout => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.logout(&desktop).map(Box::new);
                    if let Ok(ref summary) = result {
                        cache_account_summary(&desktop, summary);
                    }
                    Self::emit(&tx, &ctx, AppEvent::LoggedOut(result));
                });
            }

            WorkerCommand::AutoApply { client } => {
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(error) => {
                        Self::emit(
                            &self.tx,
                            &self.ctx,
                            AppEvent::AutoApplied {
                                client,
                                result: Err(error),
                                status: None,
                                summary: None,
                            },
                        );
                        return;
                    }
                };
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.auto_apply(&desktop, client).map(Box::new);
                    let status = desktop.lock().ok().map(|d| d.status());
                    let summary = account.summary(&desktop).ok().map(Box::new);
                    drop(guard);
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::AutoApplied {
                            client,
                            result,
                            status,
                            summary,
                        },
                    );
                });
            }

            WorkerCommand::RunAllDiagnostics => {
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(_) => {
                        Self::emit(
                            &self.tx,
                            &self.ctx,
                            AppEvent::DiagnosticsAllFinished { status: None },
                        );
                        return;
                    }
                };
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let targets: Vec<Client> = desktop
                        .lock()
                        .ok()
                        .map(|d| {
                            d.status()
                                .clients
                                .into_iter()
                                .filter(|c| c.key_mask.is_some())
                                .map(|c| c.client)
                                .collect()
                        })
                        .unwrap_or_default();
                    for client in targets {
                        let result = match desktop.lock() {
                            Ok(mut service) => service.test_inference(client),
                            Err(_) => Err("桌面服务不可用".into()),
                        };
                        Self::emit(
                            &tx,
                            &ctx,
                            AppEvent::DiagnosticClientFinished { client, result },
                        );
                    }
                    let status = desktop.lock().ok().map(|d| d.status());
                    drop(guard);
                    Self::emit(&tx, &ctx, AppEvent::DiagnosticsAllFinished { status });
                });
            }

            WorkerCommand::LoadCursorSetupKey => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .and_then(|d| d.active_key_for_guided_setup(Client::Cursor));
                    Self::emit(&tx, &ctx, AppEvent::CursorSetupKeyLoaded { result });
                });
            }

            WorkerCommand::OpenConfigDir { client } => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .and_then(|d| d.config_dir_for_client(client))
                        .and_then(|dir| {
                            let target = if is_plain_real_dir(&dir) {
                                dir
                            } else {
                                dir.parent().unwrap_or(&dir).to_path_buf()
                            };
                            open_verified_directory(&target, "无法打开配置目录")
                        });
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: Some(client),
                            result,
                        },
                    );
                });
            }

            WorkerCommand::LaunchClient { client } => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .and_then(|d| d.launch_client(client));
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: Some(client),
                            result,
                        },
                    );
                });
            }

            WorkerCommand::HydrateInstallers => {
                let desktop = Arc::clone(&self.desktop);
                let installers = self.installers.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    if is_sandbox {
                        return;
                    }
                    let downloads = paths::download_dir().ok();
                    for client in Client::ALL
                        .into_iter()
                        .filter(|c| c.supports_relay_installer())
                    {
                        if let Ok(progress) = installers.progress(downloads.as_deref(), client) {
                            Self::emit(
                                &tx,
                                &ctx,
                                AppEvent::InstallerHydrated { client, progress },
                            );
                        }
                    }
                });
            }

            WorkerCommand::PrepareInstaller { client, key } => {
                // Non-blocking background download: uses its own AtomicBool separate from
                // global AppActivity so downloads never lock out Configure, Test, or Refresh.
                if self
                    .installer_download_active
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    let downloads = paths::download_dir().ok();
                    let fallback_progress = self
                        .installers
                        .progress(downloads.as_deref(), client)
                        .ok()
                        .flatten();
                    Self::emit(
                        &self.tx,
                        &self.ctx,
                        AppEvent::InstallerPrepared {
                            client,
                            result: Err("已有安装包正在下载，请稍候".into()),
                            fallback_progress,
                            status: None,
                        },
                    );
                    return;
                }
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let installers = self.installers.clone();
                let download_active = Arc::clone(&self.installer_download_active);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    struct FlagReset(Arc<AtomicBool>);
                    impl Drop for FlagReset {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Release);
                        }
                    }
                    let _reset = FlagReset(download_active);

                    let downloads_dir = match paths::download_dir() {
                        Ok(dir) => dir,
                        Err(error) => {
                            let fallback_progress =
                                installers.progress(None, client).ok().flatten();
                            Self::emit(
                                &tx,
                                &ctx,
                                AppEvent::InstallerPrepared {
                                    client,
                                    result: Err(error),
                                    fallback_progress,
                                    status: None,
                                },
                            );
                            return;
                        }
                    };
                    let tx_progress = tx.clone();
                    let ctx_progress = ctx.clone();
                    let result = installers.prepare(
                        &desktop,
                        &account,
                        &downloads_dir,
                        client,
                        key.as_deref(),
                        move |progress| {
                            Self::emit(
                                &tx_progress,
                                &ctx_progress,
                                AppEvent::InstallerProgress { client, progress },
                            );
                        },
                    );
                    let fallback_progress = if result.is_err() {
                        installers
                            .progress(Some(&downloads_dir), client)
                            .ok()
                            .flatten()
                    } else {
                        None
                    };
                    let status = desktop.lock().ok().map(|d| d.status());
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::InstallerPrepared {
                            client,
                            result,
                            fallback_progress,
                            status,
                        },
                    );
                });
            }

            WorkerCommand::CancelInstaller { client } => {
                let result = self.installers.cancel(client);
                Self::emit(
                    &self.tx,
                    &self.ctx,
                    AppEvent::InstallerCancelled { client, result },
                );
            }

            WorkerCommand::OpenInstaller { client } => {
                let installers = self.installers.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let downloads = paths::download_dir().ok();
                    let result = installers.open(downloads.as_deref(), client);
                    Self::emit(&tx, &ctx, AppEvent::InstallerOpened { client, result });
                });
            }

            WorkerCommand::LoadSettings => {
                let desktop = Arc::clone(&self.desktop);
                let installed_executable = self.installed_executable.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    let loaded = settings::load_settings(is_sandbox);
                    let autostart_status = autostart::reconcile_autostart(
                        installed_executable.as_deref(),
                        loaded.launch_on_startup,
                    );
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::SettingsLoaded {
                            settings: loaded,
                            autostart: autostart_status,
                        },
                    );
                });
            }

            WorkerCommand::SaveSettings(next) => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    let result = settings::save_settings(is_sandbox, &next);
                    Self::emit(&tx, &ctx, AppEvent::SettingsSaved(result));
                });
            }

            WorkerCommand::SetLaunchOnStartup(enabled) => {
                let desktop = Arc::clone(&self.desktop);
                let installed_executable = self.installed_executable.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    let mut current = settings::load_settings(is_sandbox);
                    let result = autostart::set_autostart(installed_executable.as_deref(), enabled);
                    if let Ok(ref status) = result {
                        current.launch_on_startup = status.is_enabled();
                        if let Ok(saved) = settings::save_settings(is_sandbox, &current) {
                            current = saved;
                        }
                    }
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::AutostartUpdated {
                            result,
                            settings: current,
                        },
                    );
                });
            }

            WorkerCommand::OpenSupportDir(dir) => {
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let open_dir = |subdir: Result<PathBuf, String>, err_msg: &str| {
                        let root = paths::data_root_dir().ok();
                        subdir.and_then(|path| {
                            let target = if is_plain_real_dir(&path) {
                                path
                            } else if let Some(root) = root.filter(|r| is_plain_real_dir(r)) {
                                root
                            } else {
                                path.parent().unwrap_or(&path).to_path_buf()
                            };
                            open_verified_directory(&target, err_msg)
                        })
                    };
                    let result = match dir {
                        SupportDir::AppData => open_dir(paths::data_root_dir(), "无法打开应用数据目录"),
                        SupportDir::Logs => open_dir(paths::logs_dir(), "无法打开日志目录"),
                        SupportDir::Downloads => open_dir(paths::downloads_dir(), "无法打开下载目录"),
                        SupportDir::Updates => open_dir(paths::updates_staging_dir(), "无法打开更新目录"),
                        SupportDir::Cache => open_dir(paths::cache_dir(), "无法打开缓存目录"),
                    };
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: None,
                            result,
                        },
                    );
                });
            }

            WorkerCommand::HydrateStagedUpdate => {
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let staged = updater.hydrate_staged_update(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                    );
                    Self::emit(&tx, &ctx, AppEvent::StagedUpdateHydrated(staged));
                });
            }

            WorkerCommand::CheckUpdate { manual } => {
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = updater.check_update_v2(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                    );
                    Self::emit(&tx, &ctx, AppEvent::UpdateChecked { manual, result });
                });
            }

            WorkerCommand::DownloadUpdate { update } => {
                // Non-blocking background download: uses its own AtomicBool separate from AppActivity
                // so client operations and window close are NEVER blocked.
                if self
                    .update_download_active
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return;
                }
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let update_cancel = self.update_cancel.clone();
                let download_active = Arc::clone(&self.update_download_active);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                let version = update.version.clone();
                std::thread::spawn(move || {
                    let tx_progress = tx.clone();
                    let ctx_progress = ctx.clone();
                    let version_progress = version.clone();
                    let result = updater.download_update(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                        &update,
                        &update_cancel,
                        move |progress| {
                            Self::emit(
                                &tx_progress,
                                &ctx_progress,
                                AppEvent::UpdateDownloadProgress {
                                    version: version_progress.clone(),
                                    downloaded: progress.downloaded,
                                    total: progress.total,
                                },
                            );
                        },
                    );
                    download_active.store(false, Ordering::Release);
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::UpdateDownloadFinished { version, result },
                    );
                });
            }

            WorkerCommand::CancelUpdateDownload | WorkerCommand::CancelUpdate => {
                self.update_cancel.cancel();
            }

            WorkerCommand::ApplyStagedUpdate { version } => {
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(error) => {
                        Self::emit(&self.tx, &self.ctx, AppEvent::UpdateInstallFailed(error));
                        return;
                    }
                };
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let desktop = Arc::clone(&self.desktop);
                let installers = self.installers.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = updater.apply_staged_update(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                        &version,
                        &desktop,
                        &installers,
                    );
                    drop(guard);
                    match result {
                        Ok(outcome) => Self::emit(&tx, &ctx, AppEvent::UpdateInstalled(outcome)),
                        Err(error) => Self::emit(&tx, &ctx, AppEvent::UpdateInstallFailed(error)),
                    }
                });
            }

            WorkerCommand::SkipUpdateVersion(version) => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    let mut current = settings::load_settings(is_sandbox);
                    current.skipped_version = Some(version);
                    let result = settings::save_settings(is_sandbox, &current);
                    Self::emit(&tx, &ctx, AppEvent::SettingsSaved(result));
                });
            }

            WorkerCommand::InstallUpdate { version } => {
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(error) => {
                        Self::emit(&self.tx, &self.ctx, AppEvent::UpdateInstallFailed(error));
                        return;
                    }
                };
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let desktop = Arc::clone(&self.desktop);
                let installers = self.installers.clone();
                let update_cancel = self.update_cancel.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let tx_progress = tx.clone();
                    let ctx_progress = ctx.clone();
                    let result = updater.install_update(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                        &version,
                        &desktop,
                        &installers,
                        &update_cancel,
                        move |progress| {
                            Self::emit(
                                &tx_progress,
                                &ctx_progress,
                                AppEvent::UpdateProgress(progress),
                            );
                        },
                    );
                    drop(guard);
                    match result {
                        Ok(outcome) => Self::emit(&tx, &ctx, AppEvent::UpdateInstalled(outcome)),
                        Err(error) => Self::emit(&tx, &ctx, AppEvent::UpdateInstallFailed(error)),
                    }
                });
            }

            WorkerCommand::OpenAccountLink { url } => {
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = AccountRuntime::open_account_link(&url);
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: None,
                            result,
                        },
                    );
                });
            }

            WorkerCommand::OpenDownload { client } => {
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = open::that_detached(client.download())
                        .map_err(|_| "无法打开官方下载链接".to_string());
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: Some(client),
                            result,
                        },
                    );
                });
            }

            WorkerCommand::OpenWebsite => {
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = open::that_detached(WEBSITE_URL)
                        .map_err(|_| "无法打开官网链接".to_string());
                    Self::emit(
                        &tx,
                        &ctx,
                        AppEvent::ExternalLinkOpened {
                            client: None,
                            result,
                        },
                    );
                });
            }

            WorkerCommand::PreviewDiagnosticReport {
                consent_mode,
                locale,
            } => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .and_then(|service| {
                            let status = service.status();
                            let client_summary: Vec<DiagnosticClientSummaryItem> = status
                                .clients
                                .into_iter()
                                .map(|c| {
                                    DiagnosticClientSummaryItem {
                                        client_id: c.client.id().to_owned(),
                                        installed: c.installed,
                                        managed: c.configured,
                                        status: Some(c.configuration_state.to_owned()),
                                        version: c.version,
                                    }
                                })
                                .collect();
                            service.state_store().build_diagnostic_report_preview(
                                &consent_mode,
                                &locale,
                                client_summary,
                            )
                        });
                    Self::emit(&tx, &ctx, AppEvent::DiagnosticReportPreviewReady(result));
                });
            }

            WorkerCommand::UploadDiagnosticReport { payload_json } => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let is_sandbox = desktop.lock().is_ok_and(|d| d.is_sandbox());
                    let result = if is_sandbox {
                        Ok(DiagnosticReportUploadResult {
                            report_id: "DR-SANDBOX-0001".into(),
                            expires_at: None,
                        })
                    } else {
                        #[cfg(all(
                            feature = "live",
                            any(windows, target_os = "macos"),
                            not(debug_assertions)
                        ))]
                        {
                            let bearer = crate::desktop::read_account_session()
                                .ok()
                                .flatten()
                                .map(|s| s.access_token)
                                .or_else(|| {
                                    desktop.lock().ok().and_then(|d| d.any_saved_api_key())
                                });
                            match bearer {
                                Some(token) => {
                                    crate::account::live::upload_diagnostic_report(
                                        &token,
                                        &payload_json,
                                    )
                                }
                                None => Err(
                                    "请先登录 Korvexor 账号或配置有效凭据后再上传诊断报告"
                                        .into(),
                                ),
                            }
                        }
                        #[cfg(not(all(
                            feature = "live",
                            any(windows, target_os = "macos"),
                            not(debug_assertions)
                        )))]
                        {
                            let _ = &payload_json;
                            Ok(DiagnosticReportUploadResult {
                                report_id: "DR-DEV-0001".into(),
                                expires_at: None,
                            })
                        }
                    };
                    Self::emit(&tx, &ctx, AppEvent::DiagnosticReportUploaded(result));
                });
            }

            WorkerCommand::ClearDiagnosticEvents => {
                let desktop = Arc::clone(&self.desktop);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = desktop
                        .lock()
                        .map_err(|_| "桌面服务不可用".to_string())
                        .and_then(|service| service.state_store().clear_diagnostic_events());
                    Self::emit(&tx, &ctx, AppEvent::DiagnosticEventsCleared(result));
                });
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.token_refresh_stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
        }
        cvar.notify_all();
        if let Some(handle) = self.token_refresh_handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_activity_rejects_concurrent_operations_and_releases_on_drop() {
        let activity = AppActivity::new();
        assert!(!activity.in_progress());

        let guard = activity.begin().expect("first begin should succeed");
        assert!(activity.in_progress());

        let err = activity
            .begin()
            .err()
            .expect("second concurrent begin must fail");
        assert_eq!(err, "请等待当前操作完成");

        drop(guard);
        assert!(!activity.in_progress());

        let second = activity.begin().expect("begin after drop should succeed");
        assert!(activity.in_progress());
        drop(second);
        assert!(!activity.in_progress());
    }

    #[test]
    fn auto_refresh_emits_event_without_holding_activity_and_skips_when_busy() {
        let desktop = Arc::new(Mutex::new(Desktop::sandbox().expect("sandbox desktop")));
        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(desktop, None, tx, egui::Context::default());

        // When AppActivity is held, AutoRefresh must silently skip.
        let guard = worker.activity.begin().expect("acquire activity");
        worker.dispatch(WorkerCommand::AutoRefresh {
            include_account: false,
            account_epoch: 1,
        });
        assert!(!worker.is_auto_refreshing());
        assert!(rx.try_recv().is_err());
        drop(guard);

        // When idle, AutoRefresh emits AutoRefreshCompleted with timestamp and does not lock AppActivity.
        worker.dispatch(WorkerCommand::AutoRefresh {
            include_account: true,
            account_epoch: 7,
        });
        let event = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("auto refresh should complete");
        match event {
            AppEvent::AutoRefreshCompleted {
                status,
                account,
                account_epoch,
                completed_at_unix,
            } => {
                assert!(status.sandbox);
                assert!(account.is_some());
                assert_eq!(account_epoch, 7);
                assert!(completed_at_unix > 0);
            }
            _ => panic!("expected AutoRefreshCompleted event"),
        }
        assert!(!worker.in_progress());
    }

    #[test]
    fn worker_command_debug_redacts_secrets_and_open_verified_dir_rejects_files() {
        let login = WorkerCommand::Login {
            email: "alice@example.com".into(),
            password: "SuperSecretPassword!".into(),
        };
        let login_dbg = format!("{login:?}");
        assert!(login_dbg.contains("alice@example.com"));
        assert!(!login_dbg.contains("SuperSecretPassword!"));
        assert!(login_dbg.contains("[REDACTED]"));

        let redeem = WorkerCommand::RedeemCdk {
            code: "KXV-SECRET-CODE-9999".into(),
        };
        let redeem_dbg = format!("{redeem:?}");
        assert!(!redeem_dbg.contains("KXV-SECRET-CODE-9999"));
        assert!(redeem_dbg.contains("[REDACTED]"));

        let operate = WorkerCommand::OperateClient {
            client: Client::Codex,
            operation: ClientOperation::Apply,
            key: Some("kvx_secret_key_12345".into()),
        };
        let op_dbg = format!("{operate:?}");
        assert!(!op_dbg.contains("kvx_secret_key_12345"));
        assert!(op_dbg.contains("[REDACTED]"));

        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("evil.exe");
        std::fs::write(&file_path, b"not-a-dir").unwrap();
        assert!(!is_plain_real_dir(&file_path));
        assert!(open_verified_directory(&file_path, "denied").is_err());
        assert!(is_plain_real_dir(dir.path()));
    }

    #[test]
    fn diagnostic_report_preview_upload_clear_and_nonblocking_installer_download() {
        let desktop = Arc::new(Mutex::new(Desktop::sandbox().expect("sandbox desktop")));
        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(desktop, None, tx, egui::Context::default());

        // PrepareInstaller must NOT be blocked when global AppActivity is held!
        let guard = worker.activity.begin().expect("acquire activity");
        worker.dispatch(WorkerCommand::PrepareInstaller {
            client: Client::Codex,
            key: None,
        });
        let event = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("PrepareInstaller should complete without waiting for AppActivity");
        match event {
            AppEvent::InstallerPrepared { client, result, .. } => {
                assert_eq!(client, Client::Codex);
                assert!(result.is_err()); // sandbox rejects actual download
            }
            _ => panic!("expected InstallerPrepared event"),
        }
        drop(guard);

        // Preview -> Upload -> Clear diagnostic events roundtrip in sandbox.
        worker.dispatch(WorkerCommand::PreviewDiagnosticReport {
            consent_mode: "manual".into(),
            locale: "zh-CN".into(),
        });
        let preview = match rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("preview event")
        {
            AppEvent::DiagnosticReportPreviewReady(Ok(p)) => p,
            _ => panic!("expected DiagnosticReportPreviewReady(Ok)"),
        };
        assert_eq!(preview.consent_mode, "manual");
        assert!(preview.payload_bytes > 0);

        worker.dispatch(WorkerCommand::UploadDiagnosticReport {
            payload_json: preview.payload_json,
        });
        match rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("upload event")
        {
            AppEvent::DiagnosticReportUploaded(Ok(res)) => {
                assert_eq!(res.report_id, "DR-SANDBOX-0001");
            }
            _ => panic!("expected DiagnosticReportUploaded(Ok)"),
        }

        worker.dispatch(WorkerCommand::ClearDiagnosticEvents);
        match rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("clear event")
        {
            AppEvent::DiagnosticEventsCleared(Ok(_)) => {}
            _ => panic!("expected DiagnosticEventsCleared(Ok)"),
        }
    }
}
