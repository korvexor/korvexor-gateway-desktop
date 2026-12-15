use crate::account::{
    AccountSummary, AutoApplyOutcome, LoginResponse, RegisterResponse, ResendResponse,
};
use crate::desktop::account_service::AccountRuntime;
use crate::desktop::installer_jobs::{InstallProgress, InstallerJobs};
use crate::desktop::paths;
use crate::desktop::updater::{InstallOutcome, UpdateCancel, UpdateProgress, UpdateRuntime, UpdateStatus};
use crate::desktop::{Action, Client, Desktop, Status};
use crate::ui::model::{ClientOperation, WEBSITE_URL};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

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

#[derive(Debug)]
pub enum WorkerCommand {
    RefreshStatus,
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
    Logout,
    AutoApply {
        client: Option<Client>,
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
    CheckUpdate {
        manual: bool,
    },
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
}

pub enum AppEvent {
    StatusLoaded(Result<Status, String>),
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
    LoggedOut(Result<Box<AccountSummary>, String>),
    AutoApplied {
        client: Option<Client>,
        result: Result<Box<AutoApplyOutcome>, String>,
        status: Option<Status>,
        summary: Option<Box<AccountSummary>>,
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
    UpdateChecked {
        manual: bool,
        result: Result<UpdateStatus, String>,
    },
    UpdateProgress(UpdateProgress),
    UpdateInstalled(InstallOutcome),
    UpdateInstallFailed(String),
    ExternalLinkOpened {
        client: Option<Client>,
        result: Result<(), String>,
    },
}

pub struct Worker {
    desktop: Arc<Mutex<Desktop>>,
    account: AccountRuntime,
    installers: InstallerJobs,
    updater: UpdateRuntime,
    update_cancel: UpdateCancel,
    activity: AppActivity,
    installed_executable: Option<PathBuf>,
    tx: mpsc::Sender<AppEvent>,
    ctx: egui::Context,
}

impl Worker {
    pub fn new(
        desktop: Arc<Mutex<Desktop>>,
        installed_executable: Option<PathBuf>,
        tx: mpsc::Sender<AppEvent>,
        ctx: egui::Context,
    ) -> Self {
        Self {
            desktop,
            account: AccountRuntime::new(),
            installers: InstallerJobs::new(),
            updater: UpdateRuntime::new(),
            update_cancel: UpdateCancel::new(),
            activity: AppActivity::new(),
            installed_executable,
            tx,
            ctx,
        }
    }

    pub fn in_progress(&self) -> bool {
        self.activity.in_progress()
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
                                    Err(error) => (Err(error), Some(status)),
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
                    let result = account.summary(&desktop).map(Box::new);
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

            WorkerCommand::Logout => {
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = account.logout(&desktop).map(Box::new);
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
                    for client in [Client::Codex, Client::Claude] {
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
                let guard = match self.activity.begin() {
                    Ok(guard) => guard,
                    Err(error) => {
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
                                result: Err(error),
                                fallback_progress,
                                status: None,
                            },
                        );
                        return;
                    }
                };
                let desktop = Arc::clone(&self.desktop);
                let account = self.account.clone();
                let installers = self.installers.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let downloads_dir = match paths::download_dir() {
                        Ok(dir) => dir,
                        Err(error) => {
                            let fallback_progress =
                                installers.progress(None, client).ok().flatten();
                            drop(guard);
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
                    drop(guard);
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

            WorkerCommand::CheckUpdate { manual } => {
                let updater = self.updater.clone();
                let installed_executable = self.installed_executable.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = updater.check_update(
                        installed_executable.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                    );
                    Self::emit(&tx, &ctx, AppEvent::UpdateChecked { manual, result });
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

            WorkerCommand::CancelUpdate => {
                self.update_cancel.cancel();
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
}
