use crate::desktop::autostart::AutostartStatus;
use crate::desktop::installer_jobs::InstallProgress;
use crate::desktop::settings::{AUTO_CHECK_INTERVAL_SECS, AppSettings};
use crate::desktop::tray::{self, SystemTray, TrayAction};
use crate::desktop::updater::{InstallOutcome, PendingUpdate, UpdateUiState};
use crate::desktop::worker::{
    AUTO_REFRESH_ACTIVE_INTERVAL_SECS, AUTO_REFRESH_HIDDEN_INTERVAL_SECS, AppEvent,
    FOCUS_REFRESH_DEBOUNCE_SECS, SupportDir, Worker, WorkerCommand,
};
use crate::desktop::{Client, Desktop};
use crate::ui::components::{
    ellipsize_to_width, horizontal_divider, quiet_button, quiet_button_colored, sidebar_nav_item,
};
use crate::ui::i18n::Locale;
use crate::ui::model::{
    AccountPanel, AppModel, ClientNote, ClientOperation, InlineConfirm, WorkspaceRoute,
    client_index, format_number, format_tier_localized, installer_note,
    validate_login_inputs_localized, validate_register_inputs_localized, validate_verify_code,
};
use crate::ui::theme::{self, Metrics, Palette};
use crate::ui::{
    account_view, clients_view, diagnostics_view, installers_view, plan_view, settings_view,
};
use egui::{
    Align, Button, CentralPanel, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Image,
    Label, Layout, Margin, Order, PointerButton, Rect, ResizeDirection, RichText, Sense, SidePanel,
    Stroke, TextureHandle, TopBottomPanel, ViewportCommand, vec2,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIPBOARD_SECRET_TTL_SECS: u64 = 60;
const RESIZE_BORDER_THICKNESS: f32 = 6.0;
const AUTO_CHECK_POLL_SECS: u64 = 60;

pub(super) enum UiAction {
    Navigate(WorkspaceRoute),
    SetLocale(Locale),
    SelectClient(Client),
    ToggleShowClaudeDesktop(bool),
    RefreshStatus,
    RefreshAccount(bool),
    TriggerAutoRefresh,

    StartOidcLogin {
        post_login_route: Option<WorkspaceRoute>,
    },
    CancelOidcLogin,
    OpenAccountView {
        panel: AccountPanel,
        from_welcome: bool,
        post_login_route: Option<WorkspaceRoute>,
    },
    SubmitRegister {
        email: String,
        password: String,
        terms_accepted: bool,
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

    RedeemCdk,
    OpenExternal(String),

    AutoApply(Option<Client>),
    ApplyClientKey {
        client: Client,
        key: Option<String>,
    },
    OperateClient {
        client: Client,
        operation: ClientOperation,
        confirm: bool,
    },
    LaunchClient(Client),
    OpenConfigDir(Client),
    PrepareInstaller {
        client: Client,
        key: Option<String>,
    },
    CancelInstaller(Client),
    OpenInstaller(Client),
    OpenOfficialDownload(Client),

    RunAllDiagnostics,
    OpenDiagnosticUploadModal,
    ConfirmDiagnosticReportUpload(String),
    CloseDiagnosticUploadModal,
    ClearDiagnosticEvents,

    SaveSettings(AppSettings),
    SetLaunchOnStartup(bool),
    OpenSupportDir(SupportDir),
    QuitApp,

    CheckUpdateManual,
    DownloadUpdate(PendingUpdate),
    CancelUpdateDownload,
    SkipUpdateVersion(String),

    RequestConfirm(InlineConfirm),
    CancelConfirm,
    ExecuteConfirm(InlineConfirm),

    CopyText {
        text: String,
        toast: Option<String>,
    },
    CopySecretWithAutoClear {
        text: String,
    },
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct StartupHydration {
    pub sandbox: bool,
    pub settings: AppSettings,
    pub autostart: AutostartStatus,
    pub cached_email: Option<String>,
    pub data_dir_display: String,
    pub start_minimized: bool,
}

pub struct GatewayApp {
    model: AppModel,
    worker: Worker,
    rx: mpsc::Receiver<AppEvent>,
    tray: Option<SystemTray>,
    logo: Option<TextureHandle>,
    last_countdown_tick: Option<Instant>,
    last_auto_check_poll: Instant,
    last_auto_refresh_instant: Instant,
    was_focused: bool,
    hidden_in_tray: bool,
    pending_start_hidden_frames: u8,
    allow_exit: bool,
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
        hydration: StartupHydration,
    ) -> Self {
        theme::configure_fonts(&cc.egui_ctx);
        theme::configure_visuals(&cc.egui_ctx);
        let logo = theme::load_logo_texture(&cc.egui_ctx);

        let initial_locale = hydration.settings.effective_locale();
        let win32_hwnd = tray::extract_win32_hwnd(cc);
        let tray = SystemTray::new(cc.egui_ctx.clone(), win32_hwnd, initial_locale).ok();

        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(desktop, installed_executable, tx, cc.egui_ctx.clone());
        let mut model = AppModel::new();
        let start_minimized = hydration.start_minimized;
        let has_cached_email = hydration
            .cached_email
            .as_deref()
            .map(str::trim)
            .is_some_and(|e| !e.is_empty());
        model.apply_startup_hydration(
            hydration.sandbox,
            hydration.settings,
            hydration.autostart,
            hydration.cached_email,
            hydration.data_dir_display,
        );
        model.account_loading = has_cached_email;
        let initial_account_epoch = 1;

        let pending_start_hidden_frames = if start_minimized {
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::Minimized(true));
            if tray.is_some() {
                // Hide cleanly into system tray right after eframe's first-frame reveal.
                2
            } else {
                0
            }
        } else {
            0
        };

        worker.dispatch(WorkerCommand::LoadSettings);
        worker.dispatch(WorkerCommand::HydrateStagedUpdate);
        worker.dispatch(WorkerCommand::RefreshStatus);
        worker.dispatch(WorkerCommand::RefreshAccount {
            epoch: initial_account_epoch,
        });
        worker.dispatch(WorkerCommand::HydrateInstallers);

        let now = Instant::now();
        Self {
            model,
            worker,
            rx,
            tray,
            logo,
            last_countdown_tick: None,
            last_auto_check_poll: now,
            last_auto_refresh_instant: now,
            was_focused: !start_minimized,
            hidden_in_tray: false,
            pending_start_hidden_frames,
            allow_exit: false,
            clipboard_clear_deadline: None,
            closing_for_update: false,
            install_outcome,
            account_epoch: initial_account_epoch,
            report_account_errors: false,
            pending_auto_apply_clients: Vec::new(),
        }
    }

    fn show_window_from_tray(&mut self, ctx: &egui::Context) {
        let was_hidden = self.hidden_in_tray;
        self.hidden_in_tray = false;
        self.pending_start_hidden_frames = 0;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        if was_hidden
            || self.last_auto_refresh_instant.elapsed()
                >= Duration::from_secs(FOCUS_REFRESH_DEBOUNCE_SECS)
        {
            self.trigger_auto_refresh_with_account(true);
        }
    }

    fn hide_window_to_tray(&mut self, ctx: &egui::Context) {
        self.hidden_in_tray = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn request_app_exit(&mut self, ctx: &egui::Context) {
        if self.worker.in_progress() || self.model.busy {
            self.show_window_from_tray(ctx);
            self.model.global_status = self
                .model
                .locale
                .t("请等待当前操作完成", "Please wait for the current operation to finish")
                .into();
            self.model.global_status_error = true;
            return;
        }
        if self.worker.is_update_downloading() {
            self.worker.cancel_background_update_download();
        }
        self.allow_exit = true;
        self.tray = None;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn trigger_auto_refresh(&mut self) {
        self.trigger_auto_refresh_with_account(self.model.account.signed_in);
    }

    fn trigger_auto_refresh_with_account(&mut self, include_account: bool) {
        if self.model.busy || self.worker.in_progress() || self.worker.is_auto_refreshing() {
            return;
        }
        self.last_auto_refresh_instant = Instant::now();
        self.worker.dispatch(WorkerCommand::AutoRefresh {
            include_account,
            account_epoch: self.account_epoch,
        });
    }

    fn handle_tray_actions(&mut self, ctx: &egui::Context) {
        let actions = match &self.tray {
            Some(tray) => tray.poll_actions(),
            None => return,
        };
        for action in actions {
            match action {
                TrayAction::ShowWindow => self.show_window_from_tray(ctx),
                TrayAction::RefreshNow => self.trigger_auto_refresh_with_account(true),
                TrayAction::CheckUpdate => {
                    self.show_window_from_tray(ctx);
                    self.model.guest_welcome_dismissed = true;
                    self.model.navigate_to(WorkspaceRoute::Settings);
                    self.start_update_check(true);
                }
                TrayAction::Quit => self.request_app_exit(ctx),
            }
        }
    }

    fn next_account_epoch(&mut self) -> u64 {
        self.account_epoch = self.account_epoch.wrapping_add(1);
        self.account_epoch
    }

    fn apply_post_login_navigation(&mut self) {
        if self.model.account.signed_in
            && let Some(target_route) = self.model.post_login_route.take()
        {
            self.model.navigate_to(target_route);
        }
    }

    fn maybe_load_cursor_key(&mut self) {
        if self.model.active_route == WorkspaceRoute::Clients
            && self.model.selected_client == Client::Cursor
            && self.model.client_state(Client::Cursor).key_mask.is_some()
            && self.model.cursor_setup.raw_key.is_none()
        {
            self.worker.dispatch(WorkerCommand::LoadCursorSetupKey);
        }
    }

    fn handle_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::StatusLoaded(result) => match result {
                Ok(status) => {
                    self.model.apply_status(status);
                    self.model.last_auto_refresh_unix = current_unix_secs();
                    self.last_auto_refresh_instant = Instant::now();
                    self.maybe_load_cursor_key();
                }
                Err(error) => self.model.apply_status_error(error),
            },

            AppEvent::AutoRefreshCompleted {
                status,
                account,
                account_epoch,
                completed_at_unix,
            } => {
                let fresh_account = if account_epoch == self.account_epoch {
                    account.map(|b| *b)
                } else {
                    None
                };
                self.model
                    .apply_auto_refresh(status, fresh_account, completed_at_unix);
                self.maybe_load_cursor_key();
            }

            AppEvent::ClientOperated {
                client,
                operation,
                result,
                fallback_status,
            } => {
                self.model.busy = false;
                match result {
                    Ok((action, status)) => {
                        let reload_cursor = action.state == "cursor_setup"
                            || (client == Client::Cursor
                                && matches!(operation, ClientOperation::Apply));
                        self.model.apply_status(status);
                        self.model.apply_client_action(client, operation, action);
                        if reload_cursor {
                            self.model.cursor_setup.clear_secret();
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

            AppEvent::CdkRedeemed {
                result,
                session_expired,
            } => match result {
                Ok(outcome) => self.model.apply_cdk_redeem_success(*outcome),
                Err(error) => self
                    .model
                    .apply_cdk_redeem_error_with_session(error, session_expired),
            },

            AppEvent::DiagnosticClientFinished { client, result } => {
                self.model.record_diagnostic_result(client, result);
            }

            AppEvent::DiagnosticsAllFinished { status } => {
                self.model.finish_all_diagnostics(status);
            }

            AppEvent::CursorSetupKeyLoaded { result } => match result {
                Ok(key) => {
                    self.model.cursor_setup.raw_key = key;
                    self.model.cursor_setup.error.clear();
                }
                Err(error) => {
                    self.model.cursor_setup.error = error;
                }
            },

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
                        .is_some_and(|n| matches!(n.label.as_str(), "正在处理" | "Working"))
                    {
                        self.model.notes[idx] = None;
                    }
                }
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(outcome) => {
                        let reload_cursor = client == Some(Client::Cursor)
                            || outcome
                                .applied
                                .iter()
                                .any(|item| item.state == "cursor_setup");
                        self.model.apply_auto_apply_outcome(*outcome);
                        if let Some(summary) = summary {
                            self.model.apply_account_summary(*summary);
                        }
                        if reload_cursor {
                            self.model.cursor_setup.clear_secret();
                            self.worker.dispatch(WorkerCommand::LoadCursorSetupKey);
                        }
                    }
                    Err(error) => {
                        if let Some(summary) = summary {
                            self.model.apply_account_summary(*summary);
                        }
                        if let Some(target) = client {
                            let idx = client_index(target);
                            let err_label = self.model.locale.t("操作未完成", "Action Failed");
                            self.model.client_key_forms[idx].error = error.clone();
                            self.model.notes[idx] = Some(ClientNote::error(err_label, error));
                        } else {
                            self.model.global_status = error;
                            self.model.global_status_error = true;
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
                let idx = client_index(client);
                let loc = self.model.locale;
                match result {
                    Ok(progress) => {
                        let failed = progress.phase == "failed";
                        self.model
                            .apply_installer_progress(client, Some(progress.clone()));
                        if failed {
                            self.model.global_status = installer_note(&progress, loc).detail;
                            self.model.global_status_error = true;
                        }
                    }
                    Err(error) => {
                        self.model
                            .apply_installer_progress(client, fallback_progress);
                        let note = ClientNote {
                            label: loc.t("下载未完成", "Download Failed").into(),
                            detail: error.clone(),
                            error: true,
                            success: false,
                            official_download: true,
                        };
                        self.model.notes[idx] = Some(note);
                        self.model.global_status = error;
                        self.model.global_status_error = true;
                    }
                }
            }

            AppEvent::InstallerCancelled { client, result } => match result {
                Ok(true) => {
                    let msg = self
                        .model
                        .locale
                        .t("正在取消下载", "Cancelling download")
                        .to_owned();
                    if let Some(progress) = &mut self.model.installs[client_index(client)] {
                        progress.message = msg;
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
                    Err(error) => {
                        self.model.global_status = error;
                        self.model.global_status_error = true;
                    }
                }
            }

            AppEvent::SettingsLoaded {
                settings,
                autostart,
            } => {
                self.model.apply_settings_loaded(settings, autostart);
                if let Some(tray) = &mut self.tray {
                    tray.set_locale(self.model.locale);
                }
                let now = current_unix_secs();
                if self
                    .model
                    .settings
                    .should_auto_check(now, AUTO_CHECK_INTERVAL_SECS)
                    && !matches!(
                        self.model.update_state,
                        UpdateUiState::ReadyToInstall { .. } | UpdateUiState::Downloading { .. }
                    )
                {
                    self.start_update_check(false);
                }
            }

            AppEvent::SettingsSaved(result) => {
                self.model.apply_settings_saved(result);
            }

            AppEvent::AutostartUpdated { result, settings } => {
                self.model.apply_autostart_updated(result, settings);
            }

            AppEvent::StagedUpdateHydrated(staged) => {
                self.model.apply_staged_update_hydrated(staged);
            }

            AppEvent::UpdateChecked { manual, result } => {
                let prev_check_unix = self.model.settings.last_update_check_unix;
                let prev_skipped = self.model.settings.skipped_version.clone();
                let auto_download = self.model.apply_update_checked(manual, result);
                if self.model.settings.last_update_check_unix != prev_check_unix
                    || self.model.settings.skipped_version != prev_skipped
                {
                    self.worker
                        .dispatch(WorkerCommand::SaveSettings(self.model.settings.clone()));
                }
                if let Some(update) = auto_download {
                    self.start_update_download(update);
                }
            }

            AppEvent::UpdateDownloadProgress {
                version,
                downloaded,
                total,
            } => {
                self.model
                    .apply_update_download_progress(version, downloaded, total);
            }

            AppEvent::UpdateDownloadFinished { version, result } => {
                self.model.apply_update_download_finished(version, result);
            }

            AppEvent::UpdateProgress(_) => {}

            AppEvent::UpdateInstalled(outcome) => {
                self.model.busy = true;
                if let Ok(mut slot) = self.install_outcome.lock() {
                    *slot = Some(outcome);
                }
                self.closing_for_update = true;
                self.allow_exit = true;
                self.tray = None;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }

            AppEvent::UpdateInstallFailed(error) => {
                let recheck = self.model.apply_update_install_failed(error);
                if recheck {
                    self.start_update_check(false);
                }
            }

            AppEvent::ExternalLinkOpened { client: _, result } => match result {
                Ok(()) => {}
                Err(error) => {
                    if self.model.active_route == WorkspaceRoute::Account {
                        self.model.account_form.error = error;
                    } else {
                        self.model.global_status = error;
                        self.model.global_status_error = true;
                    }
                }
            },

            AppEvent::DiagnosticReportPreviewReady(result) => {
                self.model.apply_diagnostic_report_preview(result);
            }

            AppEvent::DiagnosticReportUploaded(result) => {
                self.model.apply_diagnostic_report_uploaded(result);
            }

            AppEvent::DiagnosticEventsCleared(result) => {
                self.model.apply_diagnostic_events_cleared(result);
            }
        }
    }

    fn execute_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            self.execute_action(ctx, action);
        }
    }

    fn execute_action(&mut self, ctx: &egui::Context, action: UiAction) {
        match action {
            UiAction::Navigate(route) => {
                self.model.navigate_to(route);
                if route == WorkspaceRoute::Account && self.model.account.signed_in {
                    self.model.account_form.panel = AccountPanel::Profile;
                }
                self.maybe_load_cursor_key();
            }
            UiAction::SetLocale(locale) => {
                if self.model.locale != locale || self.model.settings.locale != Some(locale) {
                    self.model.locale = locale;
                    self.model.settings.locale = Some(locale);
                    if let Some(tray) = &mut self.tray {
                        tray.set_locale(locale);
                    }
                    self.worker
                        .dispatch(WorkerCommand::SaveSettings(self.model.settings.clone()));
                }
            }
            UiAction::SelectClient(client) => {
                self.model.select_client(client);
                self.maybe_load_cursor_key();
            }
            UiAction::ToggleShowClaudeDesktop(show) => {
                let mut next = self.model.settings.clone();
                next.show_claude_desktop = show;
                self.model.settings = next.clone();
                self.worker.dispatch(WorkerCommand::SaveSettings(next));
            }
            UiAction::RefreshStatus => {
                self.worker.dispatch(WorkerCommand::RefreshStatus);
            }
            UiAction::RefreshAccount(report_errors) => {
                self.start_account_refresh(report_errors);
            }
            UiAction::TriggerAutoRefresh => {
                self.trigger_auto_refresh_with_account(true);
            }

            UiAction::StartOidcLogin { post_login_route } => {
                if self.model.oidc_pending || self.model.busy || self.model.account_loading {
                    return;
                }
                if post_login_route.is_some() {
                    self.model.post_login_route = post_login_route;
                }
                let _ = self.next_account_epoch();
                self.model.begin_oidc_login();
                self.worker.dispatch(WorkerCommand::StartOidcLogin);
            }
            UiAction::CancelOidcLogin => {
                self.model.cancel_oidc_login();
                self.worker.dispatch(WorkerCommand::CancelOidcLogin);
            }
            UiAction::OpenAccountView {
                panel,
                from_welcome,
                post_login_route,
            } => {
                self.model
                    .open_account_view(panel, from_welcome, post_login_route);
            }
            UiAction::SwitchAccountPanel(panel) => {
                self.model.account_form.switch_panel(panel);
            }
            UiAction::SwitchRegisterToLogin => {
                self.model.account_form.switch_register_to_login();
            }
            UiAction::BackToRegister => {
                self.model.account_back_to_register();
            }
            UiAction::SubmitRegister {
                email,
                password,
                terms_accepted,
            } => {
                if self.model.busy || self.model.account_loading {
                    return;
                }
                match validate_register_inputs_localized(
                    &email,
                    &password,
                    terms_accepted,
                    self.model.locale,
                ) {
                    Ok((email, password)) => {
                        let _ = self.next_account_epoch();
                        self.model.account_form.clear_notices();
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::Register { email, password });
                    }
                    Err(error) => {
                        self.model.account_form.clear_notices();
                        self.model.account_form.error = error;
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
                            self.model.account_form.error = self
                                .model
                                .locale
                                .t(
                                    "缺少待验证邮箱，请返回重试",
                                    "Missing verification email. Please go back and try again.",
                                )
                                .into();
                            return;
                        }
                        let _ = self.next_account_epoch();
                        self.model.account_form.clear_notices();
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::VerifyEmail { email, code });
                    }
                    Err(error) => {
                        self.model.account_form.clear_notices();
                        self.model.account_form.error = error;
                    }
                }
            }
            UiAction::ResendCode => {
                if !self.model.can_resend_code() {
                    return;
                }
                let _ = self.next_account_epoch();
                let email = self.model.pending_verify_email.trim().to_owned();
                self.model.account_form.error.clear();
                self.model.account_loading = true;
                self.worker.dispatch(WorkerCommand::ResendCode { email });
            }
            UiAction::SubmitLogin { email, password } => {
                if self.model.busy || self.model.account_loading {
                    return;
                }
                match validate_login_inputs_localized(&email, &password, self.model.locale) {
                    Ok((email, password)) => {
                        let _ = self.next_account_epoch();
                        self.model.account_form.clear_notices();
                        self.model.account_loading = true;
                        self.worker
                            .dispatch(WorkerCommand::Login { email, password });
                    }
                    Err(error) => {
                        self.model.account_form.clear_notices();
                        self.model.account_form.error = error;
                    }
                }
            }

            UiAction::RedeemCdk => {
                if self.model.busy || self.model.account_loading || self.model.cdk_redeem.busy {
                    return;
                }
                match self.model.validate_cdk_input() {
                    Ok(code) => {
                        let _ = self.next_account_epoch();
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

            UiAction::AutoApply(client) => {
                self.start_auto_apply(client);
            }
            UiAction::ApplyClientKey { client, key } => {
                self.start_client_operation(client, ClientOperation::Apply, key);
            }
            UiAction::OperateClient {
                client,
                operation,
                confirm,
            } => {
                if confirm {
                    match operation {
                        ClientOperation::Restart => {
                            self.model.pending_confirm = Some(InlineConfirm::Restart(client));
                        }
                        ClientOperation::Restore => {
                            self.model.pending_confirm = Some(InlineConfirm::Restore(client));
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
            UiAction::PrepareInstaller { client, key } => {
                self.start_prepare_installer(client, key);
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

            UiAction::SaveSettings(next) => {
                self.model.settings = next.normalized();
                self.worker
                    .dispatch(WorkerCommand::SaveSettings(self.model.settings.clone()));
            }
            UiAction::OpenDiagnosticUploadModal => {
                let consent_mode = if self.model.settings.diagnostics_auto_upload {
                    "auto_opt_in"
                } else {
                    "manual"
                };
                let locale = self.model.locale.code().to_owned();
                self.model.begin_diagnostic_report_preview();
                self.worker.dispatch(WorkerCommand::PreviewDiagnosticReport {
                    consent_mode: consent_mode.to_owned(),
                    locale,
                });
            }
            UiAction::ConfirmDiagnosticReportUpload(payload_json) => {
                if self.model.diagnostic_upload.uploading {
                    return;
                }
                self.model.begin_diagnostic_report_upload();
                self.worker
                    .dispatch(WorkerCommand::UploadDiagnosticReport { payload_json });
            }
            UiAction::CloseDiagnosticUploadModal => {
                self.model.close_diagnostic_upload_modal();
            }
            UiAction::ClearDiagnosticEvents => {
                self.worker.dispatch(WorkerCommand::ClearDiagnosticEvents);
            }
            UiAction::SetLaunchOnStartup(enabled) => {
                self.worker
                    .dispatch(WorkerCommand::SetLaunchOnStartup(enabled));
            }
            UiAction::OpenSupportDir(dir) => {
                self.worker.dispatch(WorkerCommand::OpenSupportDir(dir));
            }
            UiAction::QuitApp => {
                self.request_app_exit(ctx);
            }

            UiAction::CheckUpdateManual => {
                self.start_update_check(true);
            }
            UiAction::DownloadUpdate(update) => {
                self.start_update_download(update);
            }
            UiAction::CancelUpdateDownload => {
                self.model.update_status = self
                    .model
                    .locale
                    .t("正在取消下载…", "Cancelling download…")
                    .into();
                self.model.update_status_error = false;
                self.worker.dispatch(WorkerCommand::CancelUpdateDownload);
            }
            UiAction::SkipUpdateVersion(version) => {
                self.model.skip_update_version(version.clone());
                self.worker
                    .dispatch(WorkerCommand::SkipUpdateVersion(version));
            }

            UiAction::RequestConfirm(kind) => {
                self.model.pending_confirm = Some(kind);
            }
            UiAction::CancelConfirm => {
                self.model.pending_confirm = None;
            }
            UiAction::ExecuteConfirm(kind) => {
                self.model.pending_confirm = None;
                match kind {
                    InlineConfirm::Restart(client) => {
                        self.start_client_operation(client, ClientOperation::Restart, None);
                    }
                    InlineConfirm::Restore(client) => {
                        self.start_client_operation(client, ClientOperation::Restore, None);
                    }
                    InlineConfirm::Logout => self.start_logout(),
                    InlineConfirm::InstallUpdate(version) => self.start_apply_staged_update(version),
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
                self.model.global_status = if self.model.locale.is_en() {
                    format!(
                        "API key copied; clipboard will clear in {CLIPBOARD_SECRET_TTL_SECS}s"
                    )
                } else {
                    format!(
                        "已复制 API Key，{CLIPBOARD_SECRET_TTL_SECS} 秒后将自动清空剪贴板"
                    )
                };
                self.model.global_status_error = false;
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    fn tick_timers(&mut self, ctx: &egui::Context) {
        // 1. Verification code resend countdown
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

        // 2. Clipboard 60s secret auto-clear
        if let Some(deadline) = self.clipboard_clear_deadline {
            let now = Instant::now();
            if now >= deadline {
                ctx.copy_text(String::new());
                self.clipboard_clear_deadline = None;
                self.model.global_status = self
                    .model
                    .locale
                    .t(
                        "剪贴板中的 API Key 已自动清空",
                        "API key cleared from clipboard",
                    )
                    .into();
                self.model.global_status_error = false;
            } else {
                let left = deadline.saturating_duration_since(now);
                ctx.request_repaint_after(left.min(Duration::from_secs(1)));
            }
        }

        // 3. Periodic 4-hour background update check
        if self.model.settings_loaded
            && self.model.settings.auto_check_updates
            && self.last_auto_check_poll.elapsed() >= Duration::from_secs(AUTO_CHECK_POLL_SECS)
        {
            self.last_auto_check_poll = Instant::now();
            let now_unix = current_unix_secs();
            let eligible_state = matches!(
                self.model.update_state,
                UpdateUiState::Idle { .. } | UpdateUiState::UpToDate { .. }
            );
            if eligible_state
                && self
                    .model
                    .settings
                    .should_auto_check(now_unix, AUTO_CHECK_INTERVAL_SECS)
            {
                self.start_update_check(false);
            }
        }

        // 4. Periodic non-intrusive status & config auto-refresh
        let refresh_interval = Duration::from_secs(if self.hidden_in_tray {
            AUTO_REFRESH_HIDDEN_INTERVAL_SECS
        } else {
            AUTO_REFRESH_ACTIVE_INTERVAL_SECS
        });
        let elapsed = self.last_auto_refresh_instant.elapsed();
        if elapsed >= refresh_interval {
            self.trigger_auto_refresh();
            ctx.request_repaint_after(refresh_interval);
        } else if !self.hidden_in_tray {
            let remaining = refresh_interval.saturating_sub(elapsed);
            ctx.request_repaint_after(remaining.max(Duration::from_secs(1)));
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
        let msg = self
            .model
            .locale
            .t("正在申请下载授权", "Requesting download authorization")
            .to_owned();
        self.model.apply_installer_progress(
            client,
            Some(InstallProgress {
                phase: "authorizing".into(),
                message: msg,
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
        let working_label = self.model.locale.t("正在处理", "Working");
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
            let idx = client_index(target);
            self.model.client_key_forms[idx].error.clear();
            self.model.notes[idx] = Some(ClientNote::info(working_label, ""));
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
        self.model.account_form.error.clear();
        self.worker.dispatch(WorkerCommand::RefreshAccount { epoch });
        self.worker.dispatch(WorkerCommand::RefreshStatus);
    }

    fn start_logout(&mut self) {
        if self.model.busy || self.model.account_loading {
            return;
        }
        let _ = self.next_account_epoch();
        self.model.account_loading = true;
        self.model.account_form.error.clear();
        self.worker.dispatch(WorkerCommand::Logout);
    }

    fn start_update_check(&mut self, manual: bool) {
        if matches!(
            self.model.update_state,
            UpdateUiState::Checking { .. } | UpdateUiState::Installing { .. }
        ) || self.worker.is_update_downloading()
        {
            return;
        }
        self.model.begin_update_check(manual);
        self.worker.dispatch(WorkerCommand::CheckUpdate { manual });
    }

    fn start_update_download(&mut self, update: PendingUpdate) {
        if self.worker.is_update_downloading() {
            return;
        }
        self.model.begin_update_download(&update);
        self.worker
            .dispatch(WorkerCommand::DownloadUpdate { update });
    }

    fn start_apply_staged_update(&mut self, version: String) {
        if self.model.busy {
            return;
        }
        self.model.begin_apply_staged_update(version.clone());
        self.worker
            .dispatch(WorkerCommand::ApplyStagedUpdate { version });
    }

    fn quota_badge_text(&self) -> Option<(String, bool)> {
        let s = &self.model.account;
        let loc = self.model.locale;
        if !s.signed_in {
            return None;
        }
        if !s.degraded && s.workspace_mode == "trial" {
            if s.trial_exhausted || s.trial_remaining_tokens == 0 {
                return Some((loc.t("额度已用完", "Quota Exhausted").into(), true));
            }
            let text = if loc.is_en() {
                format!("{} left", format_number(s.trial_remaining_tokens))
            } else {
                format!("余 {} Token", format_number(s.trial_remaining_tokens))
            };
            return Some((text, false));
        }
        if !s.degraded && s.workspace_mode == "setup_required" {
            return Some((loc.t("待激活", "Inactive").into(), true));
        }
        let label = s
            .subscription_plan_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format_tier_localized(s.tier.as_deref(), loc));
        Some((label, false))
    }

    fn render_top_bar(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let loc = self.model.locale;
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let ready_version = self.model.ready_update_version().map(str::to_owned);
        let is_installing_update =
            matches!(self.model.update_state, UpdateUiState::Installing { .. });
        let can_close = !self.model.busy;
        let close_tip = if self.model.settings.close_to_tray && self.tray.is_some() {
            loc.t("最小化到托盘", "Minimize to tray")
        } else {
            loc.t("关闭", "Close")
        };
        let mut control_rects: Vec<Rect> = Vec::with_capacity(14);

        let top_panel_resp = TopBottomPanel::top("top_bar")
            .exact_height(Metrics::HEADER_HEIGHT)
            .frame(
                Frame::new()
                    .fill(Palette::CARD)
                    .inner_margin(Margin {
                        left: 16,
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
                    // Left: Brand Logo + Unified Name ("Korvexor Gateway")
                    if let Some(tex) = &self.logo {
                        ui.add(Image::new((tex.id(), vec2(24.0, 24.0))));
                    }
                    ui.label(
                        RichText::new("Korvexor Gateway")
                            .size(14.5)
                            .strong()
                            .color(Palette::INK),
                    );

                    // Right Controls (right-to-left)
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // Close
                        let close_resp = ui
                            .add_enabled_ui(can_close, |ui| {
                                ui.scope(|ui| {
                                    let w = &mut ui.visuals_mut().widgets;
                                    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    w.inactive.bg_fill = Color32::TRANSPARENT;
                                    w.inactive.bg_stroke = Stroke::NONE;
                                    w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::SLATE_600);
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
                            .on_hover_text(close_tip);
                        control_rects.push(close_resp.rect);
                        if close_resp.clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        // Maximize / Restore
                        let max_tip = if is_maximized {
                            loc.t("还原", "Restore")
                        } else {
                            loc.t("最大化", "Maximize")
                        };
                        let max_resp = ui
                            .scope(|ui| {
                                let w = &mut ui.visuals_mut().widgets;
                                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_fill = Color32::TRANSPARENT;
                                w.inactive.bg_stroke = Stroke::NONE;
                                w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::SLATE_600);
                                w.hovered.weak_bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_fill = Palette::SURFACE_2;
                                w.hovered.bg_stroke = Stroke::NONE;
                                w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
                                ui.add_sized(
                                    vec2(28.0, 26.0),
                                    Button::new(RichText::new("□").size(12.5))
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
                                w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::SLATE_600);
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
                            .on_hover_text(loc.t("最小化", "Minimize"));
                        control_rects.push(min_resp.rect);
                        if min_resp.clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }

                        // Vertical divider
                        let (div_rect, _) = ui.allocate_exact_size(vec2(7.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [div_rect.center_top(), div_rect.center_bottom()],
                            Stroke::new(1.0_f32, Palette::DIVIDER),
                        );

                        // Quick-Update Action Button
                        if is_installing_update {
                            let pill_resp = ui
                                .add_enabled_ui(false, |ui| {
                                    ui.scope(|ui| {
                                        let w = &mut ui.visuals_mut().widgets;
                                        w.noninteractive.weak_bg_fill = Palette::OK_SOLID;
                                        w.noninteractive.bg_fill = Palette::OK_SOLID;
                                        w.noninteractive.bg_stroke =
                                            Stroke::new(1.0_f32, Palette::OK_SOLID_HOVER);
                                        w.noninteractive.fg_stroke =
                                            Stroke::new(1.0_f32, Color32::WHITE);
                                        ui.add(
                                            Button::new(
                                                RichText::new(loc.t("正在安装…", "Installing…"))
                                                    .size(11.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(vec2(0.0, 25.0)),
                                        )
                                    })
                                    .inner
                                })
                                .inner;
                            control_rects.push(pill_resp.rect);
                        } else if let Some(ver) = &ready_version {
                            let update_btn_text = if loc.is_en() {
                                format!("↑ Update v{ver}")
                            } else {
                                format!("↑ 更新 v{ver}")
                            };
                            let update_tip = if loc.is_en() {
                                format!("v{ver} downloaded and verified. Click to install & restart.")
                            } else {
                                format!("v{ver} 已下载并校验完成，点击立即安装并重启")
                            };
                            let btn_resp = ui
                                .add_enabled_ui(!self.model.busy, |ui| {
                                    ui.scope(|ui| {
                                        let w = &mut ui.visuals_mut().widgets;
                                        w.inactive.weak_bg_fill = Palette::OK_SOLID;
                                        w.inactive.bg_fill = Palette::OK_SOLID;
                                        w.inactive.bg_stroke =
                                            Stroke::new(1.0_f32, Palette::OK_SOLID_HOVER);
                                        w.inactive.fg_stroke =
                                            Stroke::new(1.0_f32, Color32::WHITE);
                                        w.hovered.weak_bg_fill = Palette::OK_SOLID_HOVER;
                                        w.hovered.bg_fill = Palette::OK_SOLID_HOVER;
                                        w.hovered.bg_stroke =
                                            Stroke::new(1.0_f32, Palette::OK_SOLID_ACTIVE);
                                        w.hovered.fg_stroke =
                                            Stroke::new(1.0_f32, Color32::WHITE);
                                        w.active.weak_bg_fill = Palette::OK_SOLID_ACTIVE;
                                        w.active.bg_fill = Palette::OK_SOLID_ACTIVE;
                                        w.active.bg_stroke =
                                            Stroke::new(1.0_f32, Palette::OK_SOLID_ACTIVE);
                                        w.active.fg_stroke =
                                            Stroke::new(1.0_f32, Color32::WHITE);
                                        ui.add(
                                            Button::new(
                                                RichText::new(update_btn_text)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(vec2(0.0, 25.0)),
                                        )
                                    })
                                    .inner
                                })
                                .inner
                                .on_hover_text(update_tip);
                            control_rects.push(btn_resp.rect);
                            if btn_resp.clicked() {
                                self.start_apply_staged_update(ver.clone());
                            }
                        }

                        // Compact EN / 中 Language Toggle Button (registered in control_rects!)
                        let lang_resp = ui
                            .scope(|ui| {
                                let w = &mut ui.visuals_mut().widgets;
                                w.inactive.weak_bg_fill = Palette::SURFACE_2;
                                w.inactive.bg_fill = Palette::SURFACE_2;
                                w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
                                w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::INK_SUB);
                                w.hovered.weak_bg_fill = Palette::ACCENT_SOFT;
                                w.hovered.bg_fill = Palette::ACCENT_SOFT;
                                w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_BORDER);
                                w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_INK);
                                ui.add(
                                    Button::new(
                                        RichText::new(loc.short_toggle_label())
                                            .size(11.5)
                                            .strong()
                                            .color(Palette::INK_SUB),
                                    )
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(vec2(30.0, 24.0)),
                                )
                            })
                            .inner
                            .on_hover_text(loc.t("Switch to English", "切换为简体中文"));
                        control_rects.push(lang_resp.rect);
                        if lang_resp.clicked() {
                            actions.push(UiAction::SetLocale(loc.toggle()));
                        }

                        let console_resp = quiet_button(ui, loc.t("控制台 ↗", "Console ↗"), 12.0);
                        control_rects.push(console_resp.rect);
                        if console_resp.clicked() {
                            let url = self.model.console_url();
                            self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
                        }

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
                                .on_hover_text(loc.t(
                                    "查看套餐额度或兑换 CDK",
                                    "View plan quota or redeem a CDK",
                                ));
                            control_rects.push(resp.rect);
                            if resp.clicked() {
                                self.model.navigate_to(WorkspaceRoute::PlanCdk);
                            }
                        }
                    });
                });
            });

        let header_rect = top_panel_resp.response.rect;
        let (double_clicked_bar, start_drag, pointer_pos) = ctx.input(|i| {
            let double_clicked = i.pointer.button_double_clicked(PointerButton::Primary);
            let dragging = i.pointer.primary_down() && i.pointer.is_decidedly_dragging();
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

    fn render_sidebar(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let loc = self.model.locale;
        let configured_cnt = self.model.configured_primary_count();
        let clients_badge = format!("{configured_cnt}/4");
        let active_dl = self.model.active_installer_download_count();
        let quota_warn = self.model.quota_needs_attention();
        let update_notice = self.model.has_unskipped_update_notice();
        let active_route = self.model.active_route;

        SidePanel::left("sidebar")
            .exact_width(Metrics::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(Palette::SIDEBAR)
                    .inner_margin(Margin {
                        left: 10,
                        right: 10,
                        top: 12,
                        bottom: 12,
                    })
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                let right_x = ui.max_rect().right() + 10.0;
                ui.painter().line_segment(
                    [
                        egui::pos2(right_x, ui.min_rect().top() - 12.0),
                        egui::pos2(right_x, ui.max_rect().bottom() + 12.0),
                    ],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );

                // Top Navigation Items (Productized Concise Labels)
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;

                    if sidebar_nav_item(
                        ui,
                        loc.t("客户端", "Clients"),
                        active_route == WorkspaceRoute::Clients,
                        Some((&clients_badge, false)),
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
                    }

                    let dl_badge = if active_dl > 0 {
                        Some((loc.t("下载中", "Active"), false))
                    } else {
                        None
                    };
                    if sidebar_nav_item(
                        ui,
                        loc.t("下载", "Downloads"),
                        active_route == WorkspaceRoute::Installers,
                        dl_badge,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Navigate(WorkspaceRoute::Installers));
                    }

                    let plan_badge = if quota_warn {
                        let s = &self.model.account;
                        let exhausted = s.trial_exhausted
                            || (s.trial_provisioned && s.trial_remaining_tokens == 0);
                        Some((
                            if exhausted {
                                loc.t("需续费", "Renew")
                            } else {
                                loc.t("待激活", "Inactive")
                            },
                            true,
                        ))
                    } else {
                        None
                    };
                    if sidebar_nav_item(
                        ui,
                        loc.t("套餐", "Plan & CDK"),
                        active_route == WorkspaceRoute::PlanCdk,
                        plan_badge,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
                    }

                    if sidebar_nav_item(
                        ui,
                        loc.t("诊断", "Diagnostics"),
                        active_route == WorkspaceRoute::Diagnostics,
                        None,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Navigate(WorkspaceRoute::Diagnostics));
                    }

                    ui.add_space(6.0);
                    horizontal_divider(ui);
                    ui.add_space(6.0);

                    let settings_badge = if self.model.ready_update_version().is_some() {
                        Some((loc.t("新版本", "Ready"), false))
                    } else if update_notice {
                        Some((loc.t("可更新", "Update"), false))
                    } else {
                        None
                    };
                    if sidebar_nav_item(
                        ui,
                        loc.t("设置", "Settings"),
                        active_route == WorkspaceRoute::Settings,
                        settings_badge,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Navigate(WorkspaceRoute::Settings));
                    }
                });

                // Bottom Pinned Account Block
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    let selected = active_route == WorkspaceRoute::Account;
                    let (bg, border) = if selected {
                        (
                            Palette::ACCENT_SOFT,
                            Stroke::new(1.5_f32, Palette::ACCENT_BORDER_STRONG),
                        )
                    } else {
                        (Palette::CARD, Stroke::new(1.0_f32, Palette::CARD_BORDER))
                    };
                    let resp = Frame::new()
                        .fill(bg)
                        .stroke(border)
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(10, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let s = &self.model.account;
                            if s.signed_in {
                                let label = s
                                    .email
                                    .as_deref()
                                    .filter(|v| !v.trim().is_empty())
                                    .or(s.tenant_name.as_deref())
                                    .unwrap_or(loc.t("已登录", "Signed In"));
                                let display = ellipsize_to_width(
                                    ui,
                                    label,
                                    FontId::proportional(12.0),
                                    ui.available_width(),
                                );
                                ui.label(
                                    RichText::new(display)
                                        .size(12.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                let sub = if s.degraded {
                                    loc.t("基础模式", "Basic Mode").to_owned()
                                } else {
                                    format_tier_localized(s.tier.as_deref(), loc)
                                };
                                ui.label(RichText::new(sub).size(11.0).color(Palette::MUTED));
                            } else {
                                ui.label(
                                    RichText::new(loc.t("登录账号", "Sign In"))
                                        .size(12.5)
                                        .strong()
                                        .color(Palette::ACCENT_INK),
                                );
                                ui.label(
                                    RichText::new(loc.t("同步配置与套餐", "Sync plan & keys"))
                                        .size(11.0)
                                        .color(Palette::MUTED),
                                );
                            }
                        });
                    let click = ui.interact(
                        resp.response.rect,
                        ui.id().with("sidebar_account_card"),
                        Sense::click(),
                    );
                    if click.clicked() {
                        let panel = if self.model.account.signed_in {
                            AccountPanel::Profile
                        } else {
                            AccountPanel::Login
                        };
                        actions.push(UiAction::OpenAccountView {
                            panel,
                            from_welcome: false,
                            post_login_route: None,
                        });
                    }
                });
            });
    }

    fn render_status_bar(&self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let loc = self.model.locale;
        let refresh_label = self.model.format_last_refresh_label(current_unix_secs());
        let is_refreshing = self.worker.is_auto_refreshing();

        TopBottomPanel::bottom("status_bar")
            .exact_height(Metrics::STATUS_BAR_HEIGHT)
            .frame(
                Frame::new()
                    .fill(Palette::SIDEBAR)
                    .inner_margin(Margin::symmetric(14, 3)),
            )
            .show(ctx, |ui| {
                ui.painter().line_segment(
                    [ui.max_rect().left_top(), ui.max_rect().right_top()],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !self.model.app_version.is_empty() {
                        let ver_resp = quiet_button_colored(
                            ui,
                            &format!("v{}", self.model.app_version),
                            11.5,
                            Palette::MUTED,
                        )
                        .on_hover_text(loc.t("前往设置查看更新", "Open Settings to check updates"));
                        if ver_resp.clicked() {
                            actions.push(UiAction::Navigate(WorkspaceRoute::Settings));
                        }
                    }

                    // Subtle auto-refresh indicator + lightweight refresh button
                    let refresh_btn = ui
                        .add_enabled_ui(!self.model.busy && !is_refreshing, |ui| {
                            quiet_button_colored(
                                ui,
                                if is_refreshing {
                                    loc.t("检测中…", "Checking…")
                                } else {
                                    loc.t("刷新", "Refresh")
                                },
                                11.5,
                                Palette::ACCENT_INK,
                            )
                        })
                        .inner
                        .on_hover_text(loc.t(
                            "立即检测本机客户端与账号状态",
                            "Refresh local clients and account status",
                        ));
                    if refresh_btn.clicked() {
                        actions.push(UiAction::TriggerAutoRefresh);
                    }
                    if let Some(label) = &refresh_label {
                        ui.label(RichText::new(label).size(11.5).color(Palette::MUTED));
                    }

                    if !self.model.update_status.is_empty() {
                        let color = if self.model.update_status_error {
                            Palette::ERR_INK
                        } else if self.model.ready_update_version().is_some() {
                            Palette::OK_INK
                        } else {
                            Palette::MUTED
                        };
                        ui.allocate_ui_with_layout(
                            vec2(220.0_f32.min(ui.available_width() * 0.4), 20.0),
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
                                            RichText::new(loc.t("沙盒模式", "Sandbox"))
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
                                    Palette::INK_SUB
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
                            }
                        },
                    );
                });
            });
    }

    fn handle_frameless_resize(&self, ctx: &egui::Context) {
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
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(Palette::CANVAS).to_array()
    }

    fn on_exit(&mut self) {
        self.tray = None;
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray_actions(ctx);

        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }

        if self.pending_start_hidden_frames > 0 {
            self.pending_start_hidden_frames -= 1;
            if self.pending_start_hidden_frames == 0 {
                self.hide_window_to_tray(ctx);
            } else {
                ctx.request_repaint();
            }
        }

        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        if focused && !self.was_focused {
            let was_hidden = self.hidden_in_tray;
            self.hidden_in_tray = false;
            if was_hidden
                || self.last_auto_refresh_instant.elapsed()
                    >= Duration::from_secs(FOCUS_REFRESH_DEBOUNCE_SECS)
            {
                self.trigger_auto_refresh_with_account(true);
            }
        }
        self.was_focused = focused;

        if ctx.input(|i| i.viewport().close_requested())
            && !self.closing_for_update
            && !self.allow_exit
        {
            if matches!(self.model.update_state, UpdateUiState::Installing { .. }) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.model.global_status = self
                    .model
                    .locale
                    .t(
                        "正在启动更新安装程序，请稍候",
                        "Starting update installer, please wait…",
                    )
                    .into();
                self.model.global_status_error = false;
            } else if self.model.settings.close_to_tray && self.tray.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hide_window_to_tray(ctx);
            } else if self.worker.in_progress() || self.model.busy {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.model.global_status = self
                    .model
                    .locale
                    .t(
                        "请等待当前操作完成",
                        "Please wait for the current operation to finish",
                    )
                    .into();
                self.model.global_status_error = true;
            } else {
                if self.worker.is_update_downloading() {
                    self.worker.cancel_background_update_download();
                }
                self.tray = None;
            }
        }

        self.tick_timers(ctx);

        let mut actions: Vec<UiAction> = Vec::new();
        self.render_top_bar(ctx, &mut actions);
        self.render_status_bar(ctx, &mut actions);
        self.render_sidebar(ctx, &mut actions);

        let clipboard_secs = self.clipboard_clear_secs_left();
        let logo = self.logo.clone();

        CentralPanel::default()
            .frame(Frame::new().fill(Palette::CANVAS).inner_margin(Margin {
                left: 16,
                right: 16,
                top: 14,
                bottom: 10,
            }))
            .show(ctx, |ui| match self.model.active_route {
                WorkspaceRoute::Clients => {
                    clients_view::render_clients_view(
                        ctx,
                        ui,
                        &mut self.model,
                        clipboard_secs,
                        &mut actions,
                    );
                }
                WorkspaceRoute::Installers => {
                    installers_view::render_installers_view(ui, &mut self.model, &mut actions);
                }
                WorkspaceRoute::PlanCdk => {
                    plan_view::render_plan_tab(ui, &mut self.model, &mut actions);
                }
                WorkspaceRoute::Diagnostics => {
                    diagnostics_view::render_diagnostics_tab(ui, &self.model, &mut actions);
                }
                WorkspaceRoute::Settings => {
                    settings_view::render_settings_view(ui, &self.model, &mut actions);
                }
                WorkspaceRoute::Account => {
                    account_view::render_account_view(
                        ui,
                        &mut self.model,
                        logo.as_ref(),
                        &mut actions,
                    );
                }
            });

        if self.model.diagnostic_upload.open {
            diagnostics_view::render_diagnostic_upload_modal(ctx, &mut self.model, &mut actions);
        }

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
