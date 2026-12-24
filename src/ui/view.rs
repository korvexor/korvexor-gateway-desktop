use crate::desktop::installer_jobs::InstallProgress;
use crate::desktop::updater::{InstallOutcome, UpdateCheckOutcome, UpdateStatus};
use crate::desktop::worker::{AppEvent, Worker, WorkerCommand};
use crate::desktop::{Client, Desktop};
use crate::gateway::GATEWAY_ROOT;
use crate::ui::components::{
    accent_soft_button, ellipsize_to_width, nav_tab_button, primary_button, quiet_button,
    quiet_button_colored,
};
use crate::ui::model::{
    AccountPanel, ActiveDialog, AppModel, ClientNote, ClientOperation, ConfirmKind, KeyEditorMode,
    WorkspaceTab, client_index, client_short_name, format_number, format_tier, installer_note,
    validate_login_inputs, validate_register_inputs, validate_verify_code,
};
use crate::ui::theme::{self, Metrics, Palette};
use crate::ui::{clients_view, diagnostics_view, dialogs, plan_view, welcome};
use egui::{
    Align, Button, CentralPanel, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Image, Key,
    Label, Layout, Margin, Order, PointerButton, Rect, ResizeDirection, RichText, Sense, Stroke,
    TextureHandle, TopBottomPanel, ViewportCommand, vec2,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const CLIPBOARD_SECRET_TTL_SECS: u64 = 60;
const RESIZE_BORDER_THICKNESS: f32 = 6.0;

pub(super) enum UiAction {
    DismissWelcomeAsGuest,
    SwitchTab(WorkspaceTab),
    ToggleShowClaudeDesktop(bool),
    RefreshStatus,
    RefreshAccount(bool),

    StartOidcLogin {
        post_login_tab: Option<WorkspaceTab>,
    },
    CancelOidcLogin,
    OpenAccountDialog {
        panel: AccountPanel,
        post_login_tab: Option<WorkspaceTab>,
    },
    SubmitRegister {
        email: String,
        password: String,
    },
    SubmitVerify {
        code: String,
    },
    ResendCode,
    SubmitLogin {
        email: String,
        password: String,
    },
    SwitchAccountPanel(AccountPanel),
    SwitchRegisterToLogin,
    BackToRegister,
    Logout,

    RedeemCdk,
    OpenExternal(String),
    OpenPurchase(String),

    AutoApply(Option<Client>),
    OpenKeyEditor {
        client: Client,
        mode: KeyEditorMode,
    },
    SubmitKey {
        client: Client,
        mode: KeyEditorMode,
        key: Option<String>,
    },
    OpenCursorSetup,
    OperateClient {
        client: Client,
        operation: ClientOperation,
        confirm: bool,
    },
    LaunchClient(Client),
    OpenConfigDir(Client),
    OpenClientStatus(Client),
    PrepareInstaller(Client),
    CancelInstaller(Client),
    OpenInstaller(Client),
    OpenOfficialDownload(Client),

    RunAllDiagnostics,

    CloseDialog,
    ExecuteConfirm(ConfirmKind),
    CopyText {
        text: String,
        toast: Option<String>,
    },
    CopySecretWithAutoClear {
        text: String,
    },
}

pub struct GatewayApp {
    model: AppModel,
    worker: Worker,
    rx: mpsc::Receiver<AppEvent>,
    logo: Option<TextureHandle>,
    welcome_email_expanded: bool,
    last_countdown_tick: Option<Instant>,
    clipboard_clear_deadline: Option<Instant>,
    closing_for_update: bool,
    install_outcome: Arc<Mutex<Option<InstallOutcome>>>,
    account_epoch: u64,
    report_account_errors: bool,
    pending_auto_apply_clients: Vec<Client>,
}

impl GatewayApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        desktop: Arc<Mutex<Desktop>>,
        installed_executable: Option<PathBuf>,
        install_outcome: Arc<Mutex<Option<InstallOutcome>>>,
    ) -> Self {
        theme::configure_fonts(&cc.egui_ctx);
        theme::configure_visuals(&cc.egui_ctx);
        let logo = theme::load_logo_texture(&cc.egui_ctx);

        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(desktop, installed_executable, tx, cc.egui_ctx.clone());
        let mut model = AppModel::new();
        let initial_account_epoch = 1;

        worker.dispatch(WorkerCommand::RefreshStatus);
        worker.dispatch(WorkerCommand::RefreshAccount {
            epoch: initial_account_epoch,
        });
        worker.dispatch(WorkerCommand::HydrateInstallers);
        model.begin_update_check(false);
        worker.dispatch(WorkerCommand::CheckUpdate { manual: false });

        Self {
            model,
            worker,
            rx,
            logo,
            welcome_email_expanded: false,
            last_countdown_tick: None,
            clipboard_clear_deadline: None,
            closing_for_update: false,
            install_outcome,
            account_epoch: initial_account_epoch,
            report_account_errors: false,
            pending_auto_apply_clients: Vec::new(),
        }
    }

    fn next_account_epoch(&mut self) -> u64 {
        self.account_epoch = self.account_epoch.wrapping_add(1);
        self.account_epoch
    }

    fn apply_post_login_navigation(&mut self) {
        if self.model.account.signed_in
            && let Some(target_tab) = self.model.post_login_tab.take()
        {
            self.model.active_tab = target_tab;
        }
    }

    fn open_cursor_setup(&mut self) {
        self.model.open_cursor_setup_dialog(None);
        self.worker.dispatch(WorkerCommand::LoadCursorSetupKey);
    }

    fn handle_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::StatusLoaded(result) => match result {
                Ok(status) => self.model.apply_status(status),
                Err(error) => self.model.apply_status_error(error),
            },

            AppEvent::ClientOperated {
                client,
                operation,
                result,
                fallback_status,
            } => {
                self.model.busy = false;
                match result {
                    Ok((action, status)) => {
                        let opened_cursor_setup = action.state == "cursor_setup";
                        self.model.apply_status(status);
                        self.model.apply_client_action(client, operation, action);
                        if opened_cursor_setup {
                            self.worker.dispatch(WorkerCommand::LoadCursorSetupKey);
                        }
                    }
                    Err(error) => {
                        if let Some(status) = fallback_status {
                            self.model.apply_status(status);
                        }
                        self.model.apply_client_error(client, operation, error);
                    }
                }
            }

            AppEvent::AccountLoaded { epoch, result } => {
                if epoch != self.account_epoch {
                    return;
                }
                let report = self.report_account_errors;
                self.report_account_errors = false;
                self.model.account_loading = false;
                match result {
                    Ok(summary) => {
                        self.model.apply_account_summary(*summary);
                        self.apply_post_login_navigation();
                    }
                    Err(error) => {
                        if report {
                            self.model.apply_account_error(error);
                        }
                    }
                }
            }

            AppEvent::Registered {
                email,
                result,
                status,
            } => {
                self.model.account_loading = false;
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(response) => {
                        self.model.apply_register_response(email, *response);
                        self.apply_post_login_navigation();
                    }
                    Err(error) => self.model.apply_account_error(error),
                }
            }

            AppEvent::EmailVerified { result, status } => {
                self.model.account_loading = false;
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(summary) => {
                        self.model.apply_verify_success(*summary);
                        self.apply_post_login_navigation();
                    }
                    Err(error) => self.model.apply_account_error(error),
                }
            }

            AppEvent::CodeResent(result) => {
                self.model.account_loading = false;
                match result {
                    Ok(response) => self.model.apply_resend_response(response),
                    Err(error) => self.model.apply_account_error(error),
                }
            }

            AppEvent::LoggedIn { result, status } => {
                self.model.account_loading = false;
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(response) => {
                        self.model.apply_login_response(*response);
                        self.apply_post_login_navigation();
                    }
                    Err(error) => self.model.apply_account_error(error),
                }
            }

            AppEvent::OidcLoggedIn { result, status } => {
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(summary) => self.model.apply_oidc_login_success(*summary),
                    Err(error) => self.model.apply_oidc_login_error(error),
                }
            }

            AppEvent::CdkRedeemed { result } => match result {
                Ok(outcome) => self.model.apply_cdk_redeem_success(*outcome),
                Err(error) => self.model.apply_cdk_redeem_error(error),
            },

            AppEvent::DiagnosticClientFinished { client, result } => {
                self.model.record_diagnostic_result(client, result);
            }

            AppEvent::DiagnosticsAllFinished { status } => {
                self.model.finish_all_diagnostics(status);
            }

            AppEvent::CursorSetupKeyLoaded { result } => {
                if let Some(ActiveDialog::CursorSetup(dialog)) = &mut self.model.active_dialog {
                    match result {
                        Ok(key) => dialog.raw_key = key,
                        Err(error) => dialog.error = error,
                    }
                }
            }

            AppEvent::LoggedOut(result) => match result {
                Ok(summary) => self.model.apply_logout_success(*summary),
                Err(error) => self.model.apply_account_error(error),
            },

            AppEvent::AutoApplied {
                client,
                result,
                status,
                summary,
            } => {
                self.model.busy = false;
                let pending = std::mem::take(&mut self.pending_auto_apply_clients);
                for target in pending {
                    let idx = client_index(target);
                    if self.model.notes[idx]
                        .as_ref()
                        .is_some_and(|n| n.label == "正在处理")
                    {
                        self.model.notes[idx] = None;
                    }
                }
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(outcome) => {
                        let should_open_cursor_guide = client == Some(Client::Cursor)
                            && outcome
                                .applied
                                .iter()
                                .any(|item| item.state == "cursor_setup");
                        self.model.apply_auto_apply_outcome(*outcome);
                        if let Some(summary) = summary {
                            self.model.apply_account_summary(*summary);
                        }
                        if should_open_cursor_guide {
                            self.open_cursor_setup();
                        }
                    }
                    Err(error) => {
                        if let Some(summary) = summary {
                            self.model.apply_account_summary(*summary);
                        }
                        if let Some(ActiveDialog::KeyEditor(editor)) = &mut self.model.active_dialog
                        {
                            editor.error = error;
                        } else if let Some(target) = client {
                            self.model.notes[client_index(target)] =
                                Some(ClientNote::error("操作未完成", error));
                        } else {
                            self.model.open_notice_dialog(
                                None,
                                ClientNote::error("自动配置未完成", error),
                            );
                        }
                    }
                }
            }

            AppEvent::InstallerHydrated { client, progress } => {
                self.model.hydrate_saved_installer(client, progress);
            }

            AppEvent::InstallerProgress { client, progress } => {
                self.model.apply_installer_progress(client, Some(progress));
            }

            AppEvent::InstallerPrepared {
                client,
                result,
                fallback_progress,
                status,
            } => {
                self.model.busy = false;
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                let editor_for_client = matches!(
                    &self.model.active_dialog,
                    Some(ActiveDialog::KeyEditor(editor)) if editor.client == client
                );
                match result {
                    Ok(progress) => {
                        let failed = progress.phase == "failed";
                        self.model
                            .apply_installer_progress(client, Some(progress.clone()));
                        if editor_for_client {
                            if failed {
                                if let Some(ActiveDialog::KeyEditor(editor)) =
                                    &mut self.model.active_dialog
                                {
                                    editor.error = progress.message;
                                }
                            } else {
                                self.model.close_dialog();
                            }
                        } else if failed {
                            self.model
                                .open_notice_dialog(Some(client), installer_note(&progress));
                        }
                    }
                    Err(error) => {
                        self.model
                            .apply_installer_progress(client, fallback_progress);
                        if editor_for_client {
                            if let Some(ActiveDialog::KeyEditor(editor)) =
                                &mut self.model.active_dialog
                            {
                                editor.error = error;
                            }
                        } else {
                            let note = ClientNote {
                                label: "下载未完成".into(),
                                detail: error,
                                error: true,
                                official_download: true,
                            };
                            self.model.notes[client_index(client)] = Some(note.clone());
                            self.model.open_notice_dialog(Some(client), note);
                        }
                    }
                }
            }

            AppEvent::InstallerCancelled { client, result } => match result {
                Ok(true) => {
                    if let Some(progress) = &mut self.model.installs[client_index(client)] {
                        progress.message = "正在取消下载".into();
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    self.model.global_status = error;
                    self.model.global_status_error = true;
                }
            },

            AppEvent::InstallerOpened { client, result } => {
                self.model.busy = false;
                match result {
                    Ok(progress) => self.model.apply_installer_progress(client, Some(progress)),
                    Err(error) => self.model.open_notice_dialog(
                        Some(client),
                        ClientNote::error("无法打开文件夹", error),
                    ),
                }
            }

            AppEvent::SettingsLoaded { .. }
            | AppEvent::SettingsSaved(_)
            | AppEvent::AutostartUpdated { .. }
            | AppEvent::StagedUpdateHydrated(_)
            | AppEvent::UpdateDownloadProgress { .. }
            | AppEvent::UpdateDownloadFinished { .. } => {}

            AppEvent::UpdateChecked { manual, result } => match result {
                Ok(outcome) => {
                    let status = match outcome {
                        UpdateCheckOutcome::Unavailable(reason) => UpdateStatus {
                            state: "unavailable",
                            version: self.model.app_version.clone(),
                            message: reason,
                        },
                        UpdateCheckOutcome::UpToDate { .. } => UpdateStatus {
                            state: "current",
                            version: self.model.app_version.clone(),
                            message: "当前暂无可用更新".into(),
                        },
                        UpdateCheckOutcome::Available { update, .. } => UpdateStatus {
                            state: "available",
                            message: format!("可更新到 {}", update.version),
                            version: update.version,
                        },
                        UpdateCheckOutcome::AlreadyReady { staged, .. } => UpdateStatus {
                            state: "available",
                            message: format!("v{} 已下载就绪", staged.version),
                            version: staged.version,
                        },
                    };
                    self.model.apply_update_status(status, manual);
                }
                Err(error) => self.model.apply_update_check_error(error, manual),
            },

            AppEvent::UpdateProgress(progress) => {
                self.model.apply_update_progress(progress);
            }

            AppEvent::UpdateInstalled(outcome) => {
                let _ = self.model.finish_update_install(Ok(()));
                self.model.busy = true;
                self.model.updating = true;
                if let Ok(mut slot) = self.install_outcome.lock() {
                    *slot = Some(outcome);
                }
                self.closing_for_update = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }

            AppEvent::UpdateInstallFailed(error) => {
                let recheck = self.model.finish_update_install(Err(error));
                if recheck {
                    self.model.begin_update_check(false);
                    self.worker
                        .dispatch(WorkerCommand::CheckUpdate { manual: false });
                }
            }

            AppEvent::ExternalLinkOpened { client, result } => match result {
                Ok(()) => {
                    if client.is_some() {
                        let close_dialog = match &self.model.active_dialog {
                            Some(ActiveDialog::KeyEditor(editor)) => {
                                editor.mode == KeyEditorMode::PrepareInstaller
                            }
                            Some(ActiveDialog::ClientStatus(dialog)) => {
                                dialog.show_official_download
                            }
                            _ => false,
                        };
                        if close_dialog {
                            self.model.close_dialog();
                        }
                    }
                }
                Err(error) => match &mut self.model.active_dialog {
                    Some(ActiveDialog::Account(dialog)) => dialog.error = error,
                    Some(ActiveDialog::KeyEditor(editor)) => editor.error = error,
                    Some(ActiveDialog::ClientStatus(dialog)) => dialog.detail = error,
                    Some(ActiveDialog::CursorSetup(dialog)) => dialog.error = error,
                    None => {
                        self.model.global_status = error;
                        self.model.global_status_error = true;
                    }
                },
            },
        }
    }

    fn execute_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            self.execute_action(ctx, action);
        }
    }

    fn execute_action(&mut self, ctx: &egui::Context, action: UiAction) {
        match action {
            UiAction::DismissWelcomeAsGuest => {
                self.model.dismiss_welcome_as_guest();
            }
            UiAction::SwitchTab(tab) => {
                self.model.active_tab = tab;
            }
            UiAction::ToggleShowClaudeDesktop(show) => {
                self.model.show_claude_desktop = show;
            }
            UiAction::RefreshStatus => {
                self.worker.dispatch(WorkerCommand::RefreshStatus);
            }
            UiAction::RefreshAccount(report_errors) => {
                self.start_account_refresh(report_errors);
            }

            UiAction::StartOidcLogin { post_login_tab } => {
                if self.model.oidc_pending || self.model.busy || self.model.account_loading {
                    return;
                }
                if post_login_tab.is_some() {
                    self.model.post_login_tab = post_login_tab;
                }
                self.model.begin_oidc_login();
                self.worker.dispatch(WorkerCommand::StartOidcLogin);
            }
            UiAction::CancelOidcLogin => {
                self.model.cancel_oidc_login();
                self.worker.dispatch(WorkerCommand::CancelOidcLogin);
            }
            UiAction::OpenAccountDialog {
                panel,
                post_login_tab,
            } => {
                if post_login_tab.is_some() {
                    self.model.post_login_tab = post_login_tab;
                }
                self.model.open_account_dialog(panel);
            }
            UiAction::SwitchAccountPanel(panel) => {
                if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                    dialog.switch_panel(panel);
                }
            }
            UiAction::SwitchRegisterToLogin => {
                if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                    dialog.switch_register_to_login();
                }
            }
            UiAction::BackToRegister => {
                self.model.account_back_to_register();
            }
            UiAction::SubmitRegister { email, password } => {
                if self.model.busy || self.model.account_loading {
                    return;
                }
                match validate_register_inputs(&email, &password) {
                    Ok((email, password)) => {
                        let _ = self.next_account_epoch();
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                        }
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::Register { email, password });
                    }
                    Err(error) => {
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                            dialog.error = error;
                        }
                    }
                }
            }
            UiAction::SubmitVerify { code } => {
                if self.model.busy || self.model.account_loading {
                    return;
                }
                match validate_verify_code(&code) {
                    Ok(code) => {
                        let email = self.model.pending_verify_email.trim().to_owned();
                        if email.is_empty() {
                            if let Some(ActiveDialog::Account(dialog)) =
                                &mut self.model.active_dialog
                            {
                                dialog.error = "缺少待验证邮箱，请返回重试".into();
                            }
                            return;
                        }
                        let _ = self.next_account_epoch();
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                        }
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::VerifyEmail { email, code });
                    }
                    Err(error) => {
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                            dialog.error = error;
                        }
                    }
                }
            }
            UiAction::ResendCode => {
                if !self.model.can_resend_code() {
                    return;
                }
                let _ = self.next_account_epoch();
                let email = self.model.pending_verify_email.trim().to_owned();
                if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                    dialog.error.clear();
                }
                self.model.account_loading = true;
                self.worker.dispatch(WorkerCommand::ResendCode { email });
            }
            UiAction::SubmitLogin { email, password } => {
                if self.model.busy || self.model.account_loading {
                    return;
                }
                match validate_login_inputs(&email, &password) {
                    Ok((email, password)) => {
                        let _ = self.next_account_epoch();
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                        }
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::Login { email, password });
                    }
                    Err(error) => {
                        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                            dialog.clear_notices();
                            dialog.error = error;
                        }
                    }
                }
            }
            UiAction::Logout => {
                self.start_logout();
            }

            UiAction::RedeemCdk => {
                if self.model.busy || self.model.account_loading || self.model.cdk_redeem.busy {
                    return;
                }
                match self.model.validate_cdk_input() {
                    Ok(code) => {
                        self.model.begin_cdk_redeem();
                        self.worker.dispatch(WorkerCommand::RedeemCdk { code });
                    }
                    Err(error) => {
                        self.model.apply_cdk_redeem_error(error);
                    }
                }
            }
            UiAction::OpenExternal(url) => {
                self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
            }
            UiAction::OpenPurchase(url) => {
                self.worker
                    .dispatch(WorkerCommand::OpenPurchaseLink { url });
            }

            UiAction::AutoApply(client) => {
                self.start_auto_apply(client);
            }
            UiAction::OpenKeyEditor { client, mode } => {
                self.model.open_key_editor(client, mode);
            }
            UiAction::SubmitKey { client, mode, key } => match mode {
                KeyEditorMode::Apply => {
                    self.start_client_operation(client, ClientOperation::Apply, key);
                }
                KeyEditorMode::PrepareInstaller => {
                    self.start_prepare_installer(client, key);
                }
            },
            UiAction::OpenCursorSetup => {
                self.open_cursor_setup();
            }
            UiAction::OperateClient {
                client,
                operation,
                confirm,
            } => {
                if confirm {
                    match operation {
                        ClientOperation::Restart => {
                            self.model.open_confirm_dialog(
                                "重启应用",
                                format!("请先保存 {} 中的工作。", client_short_name(client)),
                                ConfirmKind::Restart(client),
                            );
                        }
                        ClientOperation::Restore => {
                            self.model.open_confirm_dialog(
                                "恢复并重启",
                                format!("请先保存 {} 中的工作。", client_short_name(client)),
                                ConfirmKind::Restore(client),
                            );
                        }
                        _ => self.start_client_operation(client, operation, None),
                    }
                } else {
                    self.start_client_operation(client, operation, None);
                }
            }
            UiAction::LaunchClient(client) => {
                self.worker.dispatch(WorkerCommand::LaunchClient { client });
            }
            UiAction::OpenConfigDir(client) => {
                self.worker
                    .dispatch(WorkerCommand::OpenConfigDir { client });
            }
            UiAction::OpenClientStatus(client) => {
                self.model.open_client_status(client);
            }
            UiAction::PrepareInstaller(client) => {
                if self.model.should_prompt_key_for_installer(client) {
                    self.model
                        .open_key_editor(client, KeyEditorMode::PrepareInstaller);
                } else {
                    self.start_prepare_installer(client, None);
                }
            }
            UiAction::CancelInstaller(client) => {
                self.worker
                    .dispatch(WorkerCommand::CancelInstaller { client });
            }
            UiAction::OpenInstaller(client) => {
                self.model.busy = true;
                self.worker
                    .dispatch(WorkerCommand::OpenInstaller { client });
            }
            UiAction::OpenOfficialDownload(client) => {
                self.worker.dispatch(WorkerCommand::OpenDownload { client });
            }

            UiAction::RunAllDiagnostics => {
                if self.model.busy || self.model.diagnostics_running {
                    return;
                }
                self.model.begin_all_diagnostics();
                self.worker.dispatch(WorkerCommand::RunAllDiagnostics);
            }

            UiAction::CloseDialog => {
                self.model.close_dialog();
            }
            UiAction::ExecuteConfirm(kind) => {
                self.model.close_dialog();
                match kind {
                    ConfirmKind::Restore(client) => {
                        self.start_client_operation(client, ClientOperation::Restore, None);
                    }
                    ConfirmKind::Restart(client) => {
                        self.start_client_operation(client, ClientOperation::Restart, None);
                    }
                    ConfirmKind::Logout => self.start_logout(),
                    ConfirmKind::InstallUpdate(version) => self.start_install_update(version),
                }
            }
            UiAction::CopyText { text, toast } => {
                ctx.copy_text(text);
                if let Some(msg) = toast {
                    self.model.global_status = msg;
                    self.model.global_status_error = false;
                }
            }
            UiAction::CopySecretWithAutoClear { text } => {
                ctx.copy_text(text);
                self.clipboard_clear_deadline =
                    Some(Instant::now() + Duration::from_secs(CLIPBOARD_SECRET_TTL_SECS));
                self.model.global_status = format!(
                    "已复制 API Key，{CLIPBOARD_SECRET_TTL_SECS} 秒后将自动清空剪贴板"
                );
                self.model.global_status_error = false;
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    fn tick_timers(&mut self, ctx: &egui::Context) {
        // Resend verification code countdown
        if self.model.resend_seconds > 0 {
            let now = Instant::now();
            match self.last_countdown_tick {
                Some(last) => {
                    let elapsed = now.saturating_duration_since(last).as_secs();
                    if elapsed > 0 {
                        for _ in 0..elapsed.min(u64::from(self.model.resend_seconds)) {
                            self.model.tick_resend_countdown();
                        }
                        if self.model.resend_seconds > 0 {
                            self.last_countdown_tick = Some(last + Duration::from_secs(elapsed));
                            ctx.request_repaint_after(Duration::from_secs(1));
                        } else {
                            self.last_countdown_tick = None;
                        }
                    } else {
                        let remaining = Duration::from_secs(1)
                            .saturating_sub(now.saturating_duration_since(last));
                        ctx.request_repaint_after(remaining.max(Duration::from_millis(50)));
                    }
                }
                None => {
                    self.last_countdown_tick = Some(now);
                    ctx.request_repaint_after(Duration::from_secs(1));
                }
            }
        } else {
            self.last_countdown_tick = None;
        }

        // Clipboard 60s secret auto-clear
        if let Some(deadline) = self.clipboard_clear_deadline {
            let now = Instant::now();
            if now >= deadline {
                ctx.copy_text(String::new());
                self.clipboard_clear_deadline = None;
                self.model.global_status = "剪贴板中的 API Key 已自动清空".into();
                self.model.global_status_error = false;
            } else {
                let left = deadline.saturating_duration_since(now);
                ctx.request_repaint_after(left.min(Duration::from_secs(1)));
            }
        }
    }

    fn clipboard_clear_secs_left(&self) -> Option<u64> {
        let deadline = self.clipboard_clear_deadline?;
        let now = Instant::now();
        if now >= deadline {
            None
        } else {
            Some(deadline.saturating_duration_since(now).as_secs().max(1))
        }
    }

    fn start_client_operation(
        &mut self,
        client: Client,
        operation: ClientOperation,
        key: Option<String>,
    ) {
        if self.model.busy {
            return;
        }
        self.model.begin_client_operation(client, operation);
        self.worker.dispatch(WorkerCommand::OperateClient {
            client,
            operation,
            key,
        });
    }

    fn start_prepare_installer(&mut self, client: Client, key: Option<String>) {
        if self.model.busy {
            return;
        }
        self.model.busy = true;
        if let Some(ActiveDialog::KeyEditor(editor)) = &mut self.model.active_dialog
            && editor.client == client
        {
            editor.error.clear();
        }
        self.model.apply_installer_progress(
            client,
            Some(InstallProgress {
                phase: "authorizing".into(),
                message: "正在申请下载授权".into(),
                received: 0,
                total: None,
            }),
        );
        self.worker
            .dispatch(WorkerCommand::PrepareInstaller { client, key });
    }

    fn start_auto_apply(&mut self, client: Option<Client>) {
        if self.model.busy || self.model.account_loading {
            return;
        }
        let _ = self.next_account_epoch();
        self.model.busy = true;
        if let Some(ActiveDialog::KeyEditor(editor)) = &mut self.model.active_dialog {
            editor.error.clear();
        }
        let targets: Vec<Client> = match client {
            Some(target) => vec![target],
            None => self
                .model
                .clients
                .iter()
                .filter(|c| c.installed && !c.configured)
                .map(|c| c.client)
                .collect(),
        };
        for &target in &targets {
            self.model.notes[client_index(target)] = Some(ClientNote::info("正在处理", ""));
        }
        self.pending_auto_apply_clients = targets;
        self.worker.dispatch(WorkerCommand::AutoApply { client });
    }

    fn start_account_refresh(&mut self, report_errors: bool) {
        if self.model.busy || self.model.account_loading {
            return;
        }
        let epoch = self.next_account_epoch();
        self.model.account_loading = true;
        self.report_account_errors = report_errors;
        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
            dialog.error.clear();
        }
        self.worker.dispatch(WorkerCommand::RefreshAccount { epoch });
        self.worker.dispatch(WorkerCommand::RefreshStatus);
    }

    fn start_logout(&mut self) {
        if self.model.busy || self.model.account_loading {
            return;
        }
        let _ = self.next_account_epoch();
        self.model.account_loading = true;
        if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
            dialog.error.clear();
        }
        self.worker.dispatch(WorkerCommand::Logout);
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.model.busy || self.model.checking_update {
            return;
        }
        self.model.begin_update_check(manual);
        self.worker.dispatch(WorkerCommand::CheckUpdate { manual });
    }

    fn start_install_update(&mut self, version: String) {
        if self.model.busy || self.model.checking_update {
            return;
        }
        self.model.begin_update_install();
        self.worker.dispatch(WorkerCommand::InstallUpdate { version });
    }

    fn quota_badge_text(&self) -> Option<(String, bool)> {
        let s = &self.model.account;
        if !s.signed_in {
            return None;
        }
        if !s.degraded && s.workspace_mode == "trial" {
            if s.trial_exhausted || s.trial_remaining_tokens == 0 {
                return Some(("额度已用完".into(), true));
            }
            return Some((
                format!("余 {} Token", format_number(s.trial_remaining_tokens)),
                false,
            ));
        }
        if !s.degraded && s.workspace_mode == "setup_required" {
            return Some(("待激活".into(), true));
        }
        let label = s
            .subscription_plan_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format_tier(s.tier.as_deref()));
        Some((label, false))
    }

    fn render_top_bar(&mut self, ctx: &egui::Context) {
        let header = self.model.header_view();
        let in_welcome = self.model.show_welcome_stage();
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut control_rects: Vec<Rect> = Vec::with_capacity(14);

        let top_panel_resp = TopBottomPanel::top("top_bar")
            .exact_height(Metrics::HEADER_HEIGHT)
            .frame(
                Frame::new()
                    .fill(Palette::CARD)
                    .inner_margin(Margin {
                        left: 18,
                        right: 10,
                        top: 0,
                        bottom: 0,
                    })
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                let bar_y = ui.min_rect().top() + Metrics::HEADER_HEIGHT;
                ui.painter().line_segment(
                    [
                        egui::pos2(0.0, bar_y),
                        egui::pos2(ctx.screen_rect().right(), bar_y),
                    ],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );

                ui.horizontal_centered(|ui| {
                    // Left: Brand Logo + Title
                    if let Some(tex) = &self.logo {
                        ui.add(Image::new((tex.id(), vec2(26.0, 26.0))));
                    }
                    ui.label(
                        RichText::new("Korvexor Gateway")
                            .size(15.5)
                            .strong()
                            .color(Palette::INK),
                    );

                    // Segmented Navigation Tabs (Mode B only)
                    if !in_welcome {
                        ui.add_space(12.0);
                        let nav_frame = Frame::new()
                            .fill(Palette::SURFACE_2)
                            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for (tab, label) in [
                                        (WorkspaceTab::Clients, "客户端"),
                                        (WorkspaceTab::PlanCdk, "套餐与 CDK"),
                                        (WorkspaceTab::Diagnostics, "诊断"),
                                    ] {
                                        let resp = nav_tab_button(
                                            ui,
                                            label,
                                            self.model.active_tab == tab,
                                        );
                                        control_rects.push(resp.rect);
                                        if resp.clicked() {
                                            self.model.active_tab = tab;
                                        }
                                    }
                                });
                            });
                        control_rects.push(nav_frame.response.rect);
                    }

                    // Right Controls (right-to-left)
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        // Close
                        let close_resp = ui
                            .add_enabled_ui(header.can_close, |ui| {
                                ui.scope(|ui| {
                                    let w = &mut ui.visuals_mut().widgets;
                                    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    w.inactive.bg_fill = Color32::TRANSPARENT;
                                    w.inactive.bg_stroke = Stroke::NONE;
                                    w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::MUTED);
                                    w.hovered.weak_bg_fill = Palette::CLOSE_HOVER;
                                    w.hovered.bg_fill = Palette::CLOSE_HOVER;
                                    w.hovered.bg_stroke =
                                        Stroke::new(1.0_f32, Palette::CLOSE_HOVER);
                                    w.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
                                    w.active.weak_bg_fill = Palette::CLOSE_HOVER;
                                    w.active.bg_fill = Palette::CLOSE_HOVER;
                                    w.active.bg_stroke =
                                        Stroke::new(1.0_f32, Palette::CLOSE_HOVER);
                                    w.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
                                    ui.add_sized(
                                        vec2(28.0, 26.0),
                                        Button::new(RichText::new("×").size(15.5))
                                            .corner_radius(CornerRadius::same(6)),
                                    )
                                })
                                .inner
                            })
                            .inner
                            .on_hover_text("关闭");
                        control_rects.push(close_resp.rect);
                        if close_resp.clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        // Maximize / Restore
                        let max_icon = "□";
                        let max_tip = if is_maximized { "还原" } else { "最大化" };
                        let max_resp = ui
                            .scope(|ui| {
                                let w = &mut ui.visuals_mut().widgets;
                                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_stroke = Stroke::NONE;
                                w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::MUTED);
                                w.hovered.weak_bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_stroke = Stroke::NONE;
                                w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
                                ui.add_sized(
                                    vec2(28.0, 26.0),
                                    Button::new(RichText::new(max_icon).size(12.5))
                                        .corner_radius(CornerRadius::same(6)),
                                )
                            })
                            .inner
                            .on_hover_text(max_tip);
                        control_rects.push(max_resp.rect);
                        if max_resp.clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                        }

                        // Minimize
                        let min_resp = ui
                            .scope(|ui| {
                                let w = &mut ui.visuals_mut().widgets;
                                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_stroke = Stroke::NONE;
                                w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::MUTED);
                                w.hovered.weak_bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_stroke = Stroke::NONE;
                                w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
                                ui.add_sized(
                                    vec2(28.0, 26.0),
                                    Button::new(RichText::new("—").size(12.5))
                                        .corner_radius(CornerRadius::same(6)),
                                )
                            })
                            .inner
                            .on_hover_text("最小化");
                        control_rects.push(min_resp.rect);
                        if min_resp.clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }

                        // Vertical divider
                        let (div_rect, _) = ui.allocate_exact_size(vec2(7.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [div_rect.center_top(), div_rect.center_bottom()],
                            Stroke::new(1.0_f32, Palette::BORDER),
                        );

                        // Update controls
                        if header.show_cancel_update {
                            let resp = ui
                                .add_enabled_ui(header.can_cancel_update, |ui| {
                                    quiet_button(ui, "取消更新", 12.0)
                                })
                                .inner;
                            control_rects.push(resp.rect);
                            if resp.clicked() {
                                self.model.update_status = "正在取消更新…".into();
                                self.model.update_status_error = false;
                                self.worker.dispatch(WorkerCommand::CancelUpdate);
                            }
                        }

                        if header.show_install_update {
                            let mut resp = ui
                                .add_enabled_ui(header.can_install_update, |ui| {
                                    primary_button(ui, "更新", Some(vec2(0.0, 26.0)), 12.0)
                                })
                                .inner;
                            if let Some(tip) = &header.install_update_tooltip {
                                resp = resp.on_hover_text(tip);
                            }
                            control_rects.push(resp.rect);
                            if resp.clicked()
                                && let Some(version) = self.model.update_version.clone()
                            {
                                let next_step = if cfg!(windows) {
                                    "工具将退出，安装完成后请从快捷方式重新打开。"
                                } else {
                                    "安装完成后工具会自动重新打开。"
                                };
                                self.model.open_confirm_dialog(
                                    format!("安装 v{version}"),
                                    next_step,
                                    ConfirmKind::InstallUpdate(version),
                                );
                            }
                        }

                        if !header.version_label.is_empty() {
                            let resp = ui
                                .add_enabled_ui(header.can_check_update, |ui| {
                                    quiet_button_colored(
                                        ui,
                                        &header.version_label,
                                        12.0,
                                        Palette::MUTED,
                                    )
                                })
                                .inner
                                .on_hover_text("检查更新");
                            control_rects.push(resp.rect);
                            if resp.clicked() {
                                self.start_update_check(true);
                            }
                        }

                        if in_welcome {
                            // Keep Welcome header distraction-free (no duplicate login button)
                            let web_resp = quiet_button(ui, "官网 ↗", 12.0);
                            control_rects.push(web_resp.rect);
                            if web_resp.clicked() {
                                self.worker.dispatch(WorkerCommand::OpenWebsite);
                            }
                        } else {
                            // Mode B: Console link, Account Pill, Quota Badge, Quick CDK CTA
                            let console_resp = quiet_button(ui, "控制台 ↗", 12.0);
                            control_rects.push(console_resp.rect);
                            if console_resp.clicked() {
                                let url = self.model.console_url();
                                self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
                            }

                            // Account pill (single entry point; never duplicated)
                            let display_label = ellipsize_to_width(
                                ui,
                                &header.account_label,
                                FontId::proportional(12.0),
                                102.0,
                            );
                            let account_resp = ui
                                .add_enabled_ui(header.can_open_account, |ui| {
                                    ui.scope(|ui| {
                                        let (bg, bg_hover, border, border_hover, fg) =
                                            if header.account_signed_in {
                                                (
                                                    Palette::ACCENT_SOFT,
                                                    Palette::ACCENT_SOFT_HOVER,
                                                    Palette::ACCENT_BORDER,
                                                    Palette::ACCENT_BORDER_STRONG,
                                                    Palette::ACCENT_INK,
                                                )
                                            } else {
                                                (
                                                    Palette::SURFACE_2,
                                                    Palette::SURFACE_HOVER,
                                                    Palette::BORDER,
                                                    Palette::BORDER_HOVER,
                                                    Palette::INK,
                                                )
                                            };
                                        let w = &mut ui.visuals_mut().widgets;
                                        w.inactive.weak_bg_fill = bg;
                                        w.inactive.bg_fill = bg;
                                        w.inactive.bg_stroke = Stroke::new(1.0_f32, border);
                                        w.inactive.fg_stroke = Stroke::new(1.0_f32, fg);
                                        w.hovered.weak_bg_fill = bg_hover;
                                        w.hovered.bg_fill = bg_hover;
                                        w.hovered.bg_stroke = Stroke::new(1.0_f32, border_hover);
                                        w.hovered.fg_stroke = Stroke::new(1.0_f32, fg);
                                        w.active.weak_bg_fill = bg_hover;
                                        w.active.bg_fill = bg_hover;
                                        w.active.bg_stroke = Stroke::new(1.0_f32, border_hover);
                                        w.active.fg_stroke = Stroke::new(1.0_f32, fg);
                                        ui.add(
                                            Button::new(
                                                RichText::new(display_label).size(12.0).color(fg),
                                            )
                                            .corner_radius(CornerRadius::same(13))
                                            .min_size(vec2(0.0, 26.0)),
                                        )
                                    })
                                    .inner
                                })
                                .inner
                                .on_hover_text(&header.account_tooltip);
                            control_rects.push(account_resp.rect);
                            if account_resp.clicked() {
                                let panel = if self.model.account.signed_in {
                                    AccountPanel::Profile
                                } else {
                                    AccountPanel::Login
                                };
                                self.model.open_account_dialog(panel);
                            }

                            // Remaining Quota / Tier Badge (clickable -> Plan & CDK)
                            if let Some((quota_text, warn)) = self.quota_badge_text() {
                                let resp = ui
                                    .scope(|ui| {
                                        let (bg, border, fg) = if warn {
                                            (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
                                        } else {
                                            (Palette::OK_BG, Palette::OK_BORDER, Palette::OK_INK)
                                        };
                                        let w = &mut ui.visuals_mut().widgets;
                                        w.inactive.weak_bg_fill = bg;
                                        w.inactive.bg_fill = bg;
                                        w.inactive.bg_stroke = Stroke::new(1.0_f32, border);
                                        w.hovered.weak_bg_fill = bg;
                                        w.hovered.bg_fill = bg;
                                        w.hovered.bg_stroke = Stroke::new(1.0_f32, fg);
                                        ui.add(
                                            Button::new(
                                                RichText::new(quota_text)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(fg),
                                            )
                                            .corner_radius(CornerRadius::same(12))
                                            .min_size(vec2(0.0, 24.0)),
                                        )
                                    })
                                    .inner
                                    .on_hover_text("查看当前套餐、剩余额度或兑换 CDK");
                                control_rects.push(resp.rect);
                                if resp.clicked() {
                                    self.model.active_tab = WorkspaceTab::PlanCdk;
                                }
                            }

                            // Quick CDK CTA when on Clients / Diagnostics tab
                            if self.model.active_tab != WorkspaceTab::PlanCdk {
                                let cdk_resp = accent_soft_button(
                                    ui,
                                    "兑换 CDK",
                                    Some(vec2(0.0, 25.0)),
                                    11.5,
                                )
                                .on_hover_text("使用 CDK 激活码升级或续期套餐");
                                control_rects.push(cdk_resp.rect);
                                if cdk_resp.clicked() {
                                    self.model.active_tab = WorkspaceTab::PlanCdk;
                                }
                            }
                        }
                    });
                });
            });

        let header_rect = top_panel_resp.response.rect;

        // Window drag / double-click maximize only when interacting with empty top-bar area
        if self.model.active_dialog.is_none() {
            let (double_clicked_bar, start_drag, pointer_pos) = ctx.input(|i| {
                let double_clicked = i.pointer.button_double_clicked(PointerButton::Primary);
                let dragging =
                    i.pointer.primary_down() && i.pointer.is_decidedly_dragging();
                let pos = i
                    .pointer
                    .press_origin()
                    .or_else(|| i.pointer.interact_pos());
                (double_clicked, dragging, pos)
            });
            let in_empty_bar = pointer_pos.is_some_and(|pos| {
                header_rect.contains(pos) && !control_rects.iter().any(|rect| rect.contains(pos))
            });
            if in_empty_bar {
                if double_clicked_bar {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                } else if start_drag {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            }
        }
    }

    fn render_status_bar(&self, ctx: &egui::Context) {
        TopBottomPanel::bottom("status_bar")
            .exact_height(Metrics::STATUS_BAR_HEIGHT)
            .frame(
                Frame::new()
                    .fill(Palette::SURFACE)
                    .inner_margin(Margin::symmetric(18, 3)),
            )
            .show(ctx, |ui| {
                ui.painter().line_segment(
                    [ui.max_rect().left_top(), ui.max_rect().right_top()],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.model.update_status.is_empty() {
                        let color = if self.model.update_status_error {
                            Palette::ERR_INK
                        } else {
                            Palette::MUTED
                        };
                        ui.allocate_ui_with_layout(
                            vec2(260.0_f32.min(ui.available_width() * 0.45), 20.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&self.model.update_status)
                                            .size(11.5)
                                            .color(color),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&self.model.update_status);
                            },
                        );
                    }

                    let left_w = ui.available_width().max(40.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 20.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            if self.model.sandbox {
                                Frame::new()
                                    .fill(Palette::WARN_BG)
                                    .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(7, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("隔离开发模式")
                                                .size(11.0)
                                                .strong()
                                                .color(Palette::WARN_INK),
                                        );
                                    });
                            }

                            if !self.model.global_status.is_empty() {
                                let color = if self.model.global_status_error {
                                    Palette::ERR_INK
                                } else {
                                    Palette::MUTED
                                };
                                ui.add(
                                    Label::new(
                                        RichText::new(&self.model.global_status)
                                            .size(11.5)
                                            .color(color),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&self.model.global_status);
                            } else {
                                ui.label(
                                    RichText::new(format!("节点 {GATEWAY_ROOT}"))
                                        .size(11.0)
                                        .color(Palette::MUTED),
                                );
                            }
                        },
                    );
                });
            });
    }

    fn handle_frameless_resize(&self, ctx: &egui::Context) {
        if self.model.active_dialog.is_some() {
            return;
        }
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_maximized {
            return;
        }
        let screen = ctx.screen_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let t = RESIZE_BORDER_THICKNESS;
        let on_left = pos.x <= screen.left() + t;
        let on_right = pos.x >= screen.right() - t;
        let on_top = pos.y <= screen.top() + t;
        let on_bottom = pos.y >= screen.bottom() - t;

        let dir = match (on_left, on_right, on_top, on_bottom) {
            (true, false, true, false) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
            (false, true, true, false) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
            (true, false, false, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
            (false, true, false, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
            (true, false, false, false) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
            (false, true, false, false) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
            (false, false, true, false) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
            (false, false, false, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
            _ => None,
        };

        if let Some((resize_dir, icon)) = dir {
            ctx.set_cursor_icon(icon);
            if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
            }
        }
    }
}

impl eframe::App for GatewayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.closing_for_update && (self.worker.in_progress() || self.model.busy) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.model.global_status = "请等待当前操作完成".into();
                self.model.global_status_error = true;
            } else {
                // Gracefully cancel any non-blocking background update download without blocking close.
                self.worker.cancel_background_update_download();
            }
        }

        self.tick_timers(ctx);

        if self.model.active_dialog.is_some()
            && !self.model.busy
            && !self.model.account_loading
            && ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.model.close_dialog();
        }

        self.render_top_bar(ctx);
        self.render_status_bar(ctx);

        let mut actions: Vec<UiAction> = Vec::new();
        let in_welcome = self.model.show_welcome_stage();

        CentralPanel::default()
            .frame(Frame::new().fill(Palette::SURFACE).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 14,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                if in_welcome {
                    welcome::render_welcome_stage(
                        ui,
                        &self.model,
                        &mut self.welcome_email_expanded,
                        &mut actions,
                    );
                } else {
                    match self.model.active_tab {
                        WorkspaceTab::Clients => {
                            clients_view::render_clients_tab(ui, &self.model, &mut actions);
                        }
                        WorkspaceTab::PlanCdk => {
                            plan_view::render_plan_tab(ui, &mut self.model, &mut actions);
                        }
                        WorkspaceTab::Diagnostics => {
                            diagnostics_view::render_diagnostics_tab(ui, &self.model, &mut actions);
                        }
                    }
                }
            });

        let clipboard_secs = self.clipboard_clear_secs_left();
        dialogs::render_modal_dialog(ctx, &mut self.model, clipboard_secs, &mut actions);

        self.execute_actions(ctx, actions);
        self.handle_frameless_resize(ctx);

        // Crisp 1px outer frame around the frameless window
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            Order::Foreground,
            Id::new("window_border"),
        ))
        .rect_stroke(
            screen.shrink(0.5),
            CornerRadius::ZERO,
            Stroke::new(1.0_f32, Palette::BORDER),
            egui::StrokeKind::Inside,
        );
    }
}
