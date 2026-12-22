use crate::desktop::installer_jobs::InstallProgress;
use crate::desktop::updater::InstallOutcome;
use crate::desktop::worker::{AppEvent, Worker, WorkerCommand};
use crate::desktop::{Client, Desktop};
use crate::ui::model::{
    ACCOUNTS_URL, AccountPanel, ActiveDialog, AppModel, BadgeTone, ClientNote, ClientOperation,
    ConfirmKind, KeyEditorMode, OnboardingIntent, OnboardingTone, client_index, installer_note,
    validate_login_inputs, validate_register_inputs, validate_verify_code,
};
use crate::ui::theme::{self, Palette};
use egui::{
    Align, Button, CentralPanel, Color32, CornerRadius, FontId, Frame, Id, Image, Key, Label,
    Layout, Margin, Modal, Order, PointerButton, Rect, RichText, ScrollArea, Sense, Stroke,
    TextEdit, TextureHandle, TopBottomPanel, Vec2, ViewportCommand, vec2,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

enum DialogAction {
    Close,
    SubmitKey {
        client: Client,
        mode: KeyEditorMode,
        key: Option<String>,
    },
    OpenOfficialDownload(Client),
    OpenAccountRegister,
    AutoApplyClient(Client),
    SwitchAccountPanel(AccountPanel),
    SwitchRegisterToLogin,
    BackToRegister,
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
    OpenExternal(String),
    RefreshAccount(bool),
    Logout,
    ConfirmImport(Client),
    ConfirmRestore(Client),
    ExecuteConfirm(ConfirmKind),
}

pub struct GatewayApp {
    model: AppModel,
    worker: Worker,
    rx: mpsc::Receiver<AppEvent>,
    logo: Option<TextureHandle>,
    last_countdown_tick: Option<Instant>,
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
            last_countdown_tick: None,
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
                        self.model.apply_status(status);
                        self.model.apply_client_action(client, operation, action);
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
                    Ok(summary) => self.model.apply_account_summary(*summary),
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
                    Ok(response) => self.model.apply_register_response(email, *response),
                    Err(error) => self.model.apply_account_error(error),
                }
            }

            AppEvent::EmailVerified { result, status } => {
                self.model.account_loading = false;
                if let Some(status) = status {
                    self.model.apply_status(status);
                }
                match result {
                    Ok(summary) => self.model.apply_verify_success(*summary),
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
                    Ok(response) => self.model.apply_login_response(*response),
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
                        self.model.apply_auto_apply_outcome(*outcome);
                        if let Some(summary) = summary {
                            self.model.apply_account_summary(*summary);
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

            AppEvent::UpdateChecked { manual, result } => match result {
                Ok(status) => self.model.apply_update_status(status, manual),
                Err(error) => self.model.apply_update_check_error(error, manual),
            },

            AppEvent::UpdateProgress(progress) => {
                self.model.apply_update_progress(progress);
            }

            AppEvent::UpdateInstalled(outcome) => {
                let _ = self.model.finish_update_install(Ok(()));
                // Keep UI locked while the window shuts down to hand off to the installer/relaunch.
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
                    self.worker.dispatch(WorkerCommand::CheckUpdate { manual: false });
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

    fn tick_resend_cooldown(&mut self, ctx: &egui::Context) {
        if self.model.resend_seconds == 0 {
            self.last_countdown_tick = None;
            return;
        }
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

    fn render_top_bar(&mut self, ctx: &egui::Context) {
        let header = self.model.header_view();
        let mut control_rects: Vec<Rect> = Vec::with_capacity(8);
        let mut header_rect = Rect::NOTHING;
        let mut drag_started = false;

        TopBottomPanel::top("top_bar")
            .exact_height(56.0)
            .frame(
                Frame::new()
                    .fill(Palette::CARD)
                    .inner_margin(Margin {
                        left: 20,
                        right: 12,
                        top: 0,
                        bottom: 0,
                    })
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                header_rect = ui.max_rect();
                let drag_resp = ui.interact(header_rect, Id::new("titlebar_drag"), Sense::drag());
                drag_started = drag_resp.drag_started_by(PointerButton::Primary);

                ui.painter().line_segment(
                    [header_rect.left_bottom(), header_rect.right_bottom()],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );

                ui.horizontal_centered(|ui| {
                    // Left: Logo + Title
                    if let Some(tex) = &self.logo {
                        ui.add(Image::new((tex.id(), vec2(28.0, 28.0))));
                    }
                    ui.label(
                        RichText::new("Korvexor Gateway")
                            .size(16.5)
                            .strong()
                            .color(Palette::INK),
                    );

                    // Right: Controls (right-to-left order)
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        // Close button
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
                                        vec2(30.0, 28.0),
                                        Button::new(RichText::new("×").size(16.0))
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

                        // Minimize button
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
                                    vec2(30.0, 28.0),
                                    Button::new(RichText::new("—").size(13.0))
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
                        let (div_rect, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
                        ui.painter().line_segment(
                            [div_rect.center_top(), div_rect.center_bottom()],
                            Stroke::new(1.0_f32, Palette::BORDER),
                        );

                        // Conditional Cancel Update button
                        if header.show_cancel_update {
                            let resp = ui
                                .add_enabled_ui(header.can_cancel_update, |ui| {
                                    quiet_button(ui, "取消更新", 12.5)
                                })
                                .inner;
                            control_rects.push(resp.rect);
                            if resp.clicked() {
                                self.model.update_status = "正在取消更新…".into();
                                self.model.update_status_error = false;
                                self.worker.dispatch(WorkerCommand::CancelUpdate);
                            }
                        }

                        // Conditional Install Update primary button
                        if header.show_install_update {
                            let mut resp = ui
                                .add_enabled_ui(header.can_install_update, |ui| {
                                    primary_button(ui, "更新", Some(vec2(0.0, 28.0)), 12.5)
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

                        // Version button
                        if !header.version_label.is_empty() {
                            let resp = ui
                                .add_enabled_ui(header.can_check_update, |ui| {
                                    quiet_button_colored(
                                        ui,
                                        &header.version_label,
                                        12.5,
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

                        // Website button
                        let web_resp = quiet_button(ui, "官网 ↗", 12.5);
                        control_rects.push(web_resp.rect);
                        if web_resp.clicked() {
                            self.worker.dispatch(WorkerCommand::OpenWebsite);
                        }

                        // Console button
                        let console_resp = quiet_button(ui, "控制台 ↗", 12.5);
                        control_rects.push(console_resp.rect);
                        if console_resp.clicked() {
                            let url = self.model.console_url();
                            self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
                        }

                        // Account pill with pixel-bounded truncation so wide CJK text never collides
                        let display_label = ellipsize_to_width(
                            ui,
                            &header.account_label,
                            FontId::proportional(12.5),
                            116.0,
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
                                                Color32::from_rgb(0x67, 0xe8, 0xf9),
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
                                            RichText::new(display_label).size(12.5).color(fg),
                                        )
                                        .corner_radius(CornerRadius::same(14))
                                        .min_size(vec2(0.0, 28.0)),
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
                                AccountPanel::Register
                            };
                            self.model.open_account_dialog(panel);
                        }
                    });
                });
            });

        // Start frameless window drag only on an actual primary drag outside all header controls
        if self.model.active_dialog.is_none() && drag_started {
            let pointer_pos = ctx.input(|i| {
                i.pointer
                    .press_origin()
                    .or_else(|| i.pointer.interact_pos())
            });
            let on_control = pointer_pos
                .is_some_and(|pos| control_rects.iter().any(|rect| rect.contains(pos)));
            if pointer_pos.is_some_and(|pos| header_rect.contains(pos)) && !on_control {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
    }

    fn render_status_bar(&self, ctx: &egui::Context) {
        TopBottomPanel::bottom("status_bar")
            .exact_height(30.0)
            .frame(
                Frame::new()
                    .fill(Palette::SURFACE)
                    .inner_margin(Margin::symmetric(20, 4)),
            )
            .show(ctx, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.model.update_status.is_empty() {
                        let color = if self.model.update_status_error {
                            Palette::ERR_INK
                        } else {
                            Palette::MUTED
                        };
                        ui.allocate_ui_with_layout(
                            vec2(260.0_f32.min(ui.available_width() * 0.45), 22.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&self.model.update_status)
                                            .size(12.0)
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
                        vec2(left_w, 22.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            if self.model.sandbox {
                                Frame::new()
                                    .fill(Palette::WARN_BG)
                                    .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("隔离开发模式")
                                                .size(11.5)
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
                                            .size(12.0)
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

    fn render_onboarding_bar(&mut self, ui: &mut egui::Ui) {
        let view = self.model.resolve_onboarding();
        let (bg, border, title_color, sub_color) = match view.tone {
            OnboardingTone::Promo => (
                Palette::ACCENT_SOFT,
                Palette::ACCENT_BORDER,
                Palette::ACCENT_INK,
                Palette::ACCENT,
            ),
            OnboardingTone::Active => (Palette::CARD, Palette::BORDER, Palette::INK, Palette::MUTED),
            OnboardingTone::Warn => (
                Palette::WARN_BG,
                Palette::WARN_BORDER,
                Palette::WARN_INK,
                Palette::WARN_SUB,
            ),
            OnboardingTone::Muted => (
                Palette::SURFACE_2,
                Palette::BORDER,
                Palette::SLATE_600,
                Palette::SLATE_600,
            ),
        };

        let mut triggered_intent: Option<OnboardingIntent> = None;

        Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Lay out right-aligned action buttons first so long titles/subs never clip them
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(btn) = &view.tertiary
                        && ui
                            .add_enabled_ui(btn.enabled, |ui| quiet_button(ui, &btn.label, 12.5))
                            .inner
                            .clicked()
                    {
                        triggered_intent = Some(btn.intent.clone());
                    }
                    if let Some(btn) = &view.secondary
                        && ui
                            .add_enabled_ui(btn.enabled, |ui| {
                                secondary_button(ui, &btn.label, Some(vec2(0.0, 30.0)), 12.5)
                            })
                            .inner
                            .clicked()
                    {
                        triggered_intent = Some(btn.intent.clone());
                    }
                    if let Some(btn) = &view.primary
                        && ui
                            .add_enabled_ui(btn.enabled, |ui| {
                                primary_button(ui, &btn.label, Some(vec2(0.0, 30.0)), 12.5)
                            })
                            .inner
                            .clicked()
                    {
                        triggered_intent = Some(btn.intent.clone());
                    }

                    ui.add_space(6.0);
                    let copy_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(copy_w, 36.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_max_width(copy_w);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(
                                Label::new(
                                    RichText::new(&view.title)
                                        .size(13.0)
                                        .strong()
                                        .color(title_color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&view.title);
                            if !view.sub.is_empty() {
                                ui.add(
                                    Label::new(
                                        RichText::new(&view.sub).size(12.0).color(sub_color),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&view.sub);
                            }
                        },
                    );
                });
            });

        if let Some(intent) = triggered_intent {
            match intent {
                OnboardingIntent::OpenAccountRegister => {
                    self.model.open_account_dialog(AccountPanel::Register);
                }
                OnboardingIntent::OpenAccountLogin => {
                    self.model.open_account_dialog(AccountPanel::Login);
                }
                OnboardingIntent::StartOidcLogin => {
                    self.model.begin_oidc_login();
                    self.worker.dispatch(WorkerCommand::StartOidcLogin);
                }
                OnboardingIntent::OpenPlanCdk => {
                    self.model.active_tab = crate::ui::model::WorkspaceTab::PlanCdk;
                }
                OnboardingIntent::AutoApplyAll => self.start_auto_apply(None),
                OnboardingIntent::OpenExternal(url) => {
                    self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
                }
                OnboardingIntent::OpenPurchase(url) => {
                    self.worker
                        .dispatch(WorkerCommand::OpenPurchaseLink { url });
                }
                OnboardingIntent::RefreshAccount => self.start_account_refresh(false),
            }
        }
    }

    fn render_client_card(&mut self, ui: &mut egui::Ui, client: Client) {
        let card = self.model.client_card_view(client);
        let automatic = self.model.client_state(client).automatic;

        Frame::new()
            .fill(Palette::CARD)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Row 1: Heading + Version + Model badge + Key mask + Status badge
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(card.display_name)
                            .size(16.0)
                            .strong()
                            .color(Palette::INK),
                    );
                    if let Some(ver) = &card.version {
                        ui.label(RichText::new(ver).size(12.0).color(Palette::MUTED));
                    }
                    if let Some(model_badge) = card.model_badge {
                        Frame::new()
                            .fill(Palette::ACCENT_SOFT)
                            .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(7, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(model_badge)
                                        .size(11.0)
                                        .strong()
                                        .color(Palette::ACCENT_INK),
                                )
                                .on_hover_text("Korvexor 自动路由");
                            });
                    }
                    if let Some(mask) = &card.key_mask {
                        ui.label(
                            RichText::new(mask)
                                .monospace()
                                .size(12.0)
                                .color(Palette::MUTED),
                        )
                        .on_hover_text("已保存的 Key");
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (bg, border, fg) = match card.badge_tone {
                            BadgeTone::Connected => {
                                (Palette::OK_BG, Palette::OK_BORDER, Palette::OK_INK)
                            }
                            BadgeTone::Attention => {
                                (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
                            }
                            BadgeTone::Neutral => {
                                (Palette::SURFACE_2, Palette::BORDER, Palette::SLATE_600)
                            }
                        };
                        Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(card.badge_text).size(12.0).strong().color(fg),
                                );
                            });
                    });
                });

                ui.add_space(10.0);

                // Row 2: 4 equal-width Action buttons
                let gap = 8.0;
                let btn_width = ((ui.available_width() - gap * 3.0) / 4.0).max(80.0);
                let btn_size = vec2(btn_width, 34.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;

                    if ui
                        .add_enabled_ui(card.can_apply, |ui| {
                            primary_button(ui, card.apply_label, Some(btn_size), 13.0)
                        })
                        .inner
                        .clicked()
                    {
                        self.model.open_key_editor(client, KeyEditorMode::Apply);
                    }

                    if ui
                        .add_enabled_ui(card.can_test_inference, |ui| {
                            secondary_button(ui, "连接测试", Some(btn_size), 13.0)
                                .on_hover_text("发送一条测试消息，可能产生少量用量")
                        })
                        .inner
                        .clicked()
                    {
                        self.start_client_operation(client, ClientOperation::TestInference, None);
                    }

                    if ui
                        .add_enabled_ui(card.can_restart, |ui| {
                            secondary_button(ui, "重启应用", Some(btn_size), 13.0)
                        })
                        .inner
                        .clicked()
                    {
                        if !self.model.sandbox {
                            self.model.open_confirm_dialog(
                                "重启应用",
                                format!("请先保存 {} 中的工作。", card.short_name),
                                ConfirmKind::Restart(client),
                            );
                        } else {
                            self.start_client_operation(client, ClientOperation::Restart, None);
                        }
                    }

                    if ui
                        .add_enabled_ui(card.can_restore, |ui| {
                            secondary_button(ui, "恢复配置", Some(btn_size), 13.0)
                        })
                        .inner
                        .clicked()
                    {
                        if !self.model.sandbox && automatic {
                            self.model.open_confirm_dialog(
                                "恢复并重启",
                                format!("请先保存 {} 中的工作。", card.short_name),
                                ConfirmKind::Restore(client),
                            );
                        } else {
                            self.start_client_operation(client, ClientOperation::Restore, None);
                        }
                    }
                });

                ui.add_space(10.0);
                let sep_rect = ui.available_rect_before_wrap();
                ui.painter().line_segment(
                    [
                        egui::pos2(sep_rect.left(), sep_rect.top()),
                        egui::pos2(sep_rect.right(), sep_rect.top()),
                    ],
                    Stroke::new(1.0_f32, Palette::BORDER),
                );
                ui.add_space(10.0);

                // Row 3: Footer actions + clickable note
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if ui
                        .add_enabled_ui(card.can_prepare_installer, |ui| {
                            secondary_button(ui, &card.download_label, Some(vec2(124.0, 30.0)), 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        if self.model.should_prompt_key_for_installer(client) {
                            self.model
                                .open_key_editor(client, KeyEditorMode::PrepareInstaller);
                        } else {
                            self.start_prepare_installer(client, None);
                        }
                    }

                    if card.show_cancel_installer
                        && ui
                            .add_enabled_ui(card.can_cancel_installer, |ui| {
                                quiet_button(ui, "取消下载", 12.5)
                            })
                            .inner
                            .clicked()
                    {
                        self.worker
                            .dispatch(WorkerCommand::CancelInstaller { client });
                    }

                    if ui
                        .add_enabled_ui(card.can_official_download, |ui| {
                            quiet_button(ui, "官方下载", 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        self.worker
                            .dispatch(WorkerCommand::OpenDownload { client });
                    }

                    if card.show_open_installer
                        && ui
                            .add_enabled_ui(card.can_open_installer, |ui| {
                                quiet_button(ui, "打开文件夹", 12.5)
                            })
                            .inner
                            .clicked()
                    {
                        self.model.busy = true;
                        self.worker
                            .dispatch(WorkerCommand::OpenInstaller { client });
                    }

                    if let Some(note) = &card.note {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let color = if note.error {
                                Palette::ERR_INK
                            } else {
                                Palette::ACCENT_INK
                            };
                            let resp = ui
                                .add_enabled_ui(card.can_show_status, |ui| {
                                    quiet_button_colored(ui, &note.label, 12.5, color)
                                })
                                .inner;
                            if resp.clicked() {
                                self.model.open_client_status(client);
                            }
                        });
                    }
                });
            });
    }

    fn render_modal_dialog(&mut self, ctx: &egui::Context) {
        if self.model.active_dialog.is_none() {
            return;
        }

        let busy = self.model.busy;
        let account_loading = self.model.account_loading;
        let locked = busy || account_loading;
        let editor_prompt = self.model.editor_account_prompt();
        let profile_view = self.model.account_profile_view();
        let resend_label = self.model.resend_button_label();
        let can_resend = self.model.can_resend_code();
        let console_url = self.model.console_url();
        let upgrade_url = self.model.profile_upgrade_url();
        let pending_web_login_url = self.model.pending_web_login_url.clone();

        let dialog_width = match &self.model.active_dialog {
            Some(ActiveDialog::Account(_)) => 440.0,
            _ => 420.0,
        };
        let content_width = dialog_width - 40.0;

        let mut action: Option<DialogAction> = None;

        Modal::new(Id::new("modal_dialog"))
            .backdrop_color(Palette::SCRIM)
            .frame(
                Frame::new()
                    .fill(Palette::CARD)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(content_width);
                ui.set_max_width(content_width);

                match &mut self.model.active_dialog {
                    Some(ActiveDialog::KeyEditor(editor)) => {
                        ui.label(
                            RichText::new(&editor.title)
                                .size(16.0)
                                .strong()
                                .color(Palette::INK),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Gateway API Key")
                                .size(13.0)
                                .strong()
                                .color(Palette::INK),
                        );
                        ui.add_space(4.0);

                        let input_resp = ui
                            .add_enabled_ui(!busy, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut editor.key_input)
                                        .password(true)
                                        .hint_text(&editor.placeholder)
                                        .desired_width(f32::INFINITY)
                                        .margin(Margin::symmetric(10, 8)),
                                )
                            })
                            .inner;
                        let submitted_via_enter = input_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                            && editor.can_submit(busy);

                        if !editor.hint.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(&editor.hint).size(12.5).color(Palette::MUTED));
                        }
                        if !editor.error.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&editor.error)
                                    .size(12.5)
                                    .color(Palette::ERR_INK),
                            );
                        }

                        ui.add_space(14.0);
                        let can_submit = editor.can_submit(busy);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add_enabled_ui(can_submit, |ui| {
                                    primary_button(
                                        ui,
                                        &editor.submit_label,
                                        Some(vec2(0.0, 32.0)),
                                        13.0,
                                    )
                                })
                                .inner
                                .clicked()
                                || submitted_via_enter
                            {
                                action = Some(DialogAction::SubmitKey {
                                    client: editor.client,
                                    mode: editor.mode,
                                    key: editor.submitted_key(),
                                });
                            }

                            if ui
                                .add_enabled_ui(!busy, |ui| quiet_button(ui, "取消", 13.0))
                                .inner
                                .clicked()
                            {
                                action = Some(DialogAction::Close);
                            }

                            if editor.show_official_download
                                && ui
                                    .add_enabled_ui(!busy, |ui| quiet_button(ui, "官方下载", 13.0))
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::OpenOfficialDownload(editor.client));
                            }
                        });

                        ui.add_space(12.0);
                        let sep = ui.available_rect_before_wrap();
                        ui.painter().line_segment(
                            [
                                egui::pos2(sep.left(), sep.top()),
                                egui::pos2(sep.right(), sep.top()),
                            ],
                            Stroke::new(1.0_f32, Palette::BORDER),
                        );
                        ui.add_space(10.0);

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if editor_prompt.show_quick_register
                                && ui
                                    .add_enabled_ui(editor_prompt.enabled, |ui| {
                                        link_button(ui, "邮箱快速注册并自动获取", 12.5)
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::OpenAccountRegister);
                            }
                            if editor_prompt.show_auto_apply
                                && ui
                                    .add_enabled_ui(editor_prompt.enabled, |ui| {
                                        link_button(ui, "用当前账号自动生成 Key", 12.5)
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::AutoApplyClient(editor.client));
                            }
                            let left_w = ui.available_width().max(40.0);
                            ui.allocate_ui_with_layout(
                                vec2(left_w, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(editor_prompt.text)
                                                .size(12.5)
                                                .color(Palette::MUTED),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    }

                    Some(ActiveDialog::Account(dialog)) => {
                        // Header
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Korvexor 账号")
                                    .size(16.0)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "关闭", 12.5))
                                    .inner
                                    .clicked()
                                {
                                    action = Some(DialogAction::Close);
                                }
                            });
                        });

                        // Tabs (Register / Login)
                        if dialog.show_tabs() {
                            ui.add_space(10.0);
                            Frame::new()
                                .fill(Palette::SURFACE_2)
                                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(3))
                                .show(ui, |ui| {
                                    let tab_w = (ui.available_width() - 4.0) / 2.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if ui
                                            .add_enabled_ui(!locked, |ui| {
                                                tab_button(
                                                    ui,
                                                    "邮箱快速注册",
                                                    dialog.panel == AccountPanel::Register,
                                                    tab_w,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                        {
                                            action = Some(DialogAction::SwitchAccountPanel(
                                                AccountPanel::Register,
                                            ));
                                        }
                                        if ui
                                            .add_enabled_ui(!locked, |ui| {
                                                tab_button(
                                                    ui,
                                                    "邮箱登录",
                                                    dialog.panel == AccountPanel::Login,
                                                    tab_w,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                        {
                                            action = Some(DialogAction::SwitchAccountPanel(
                                                AccountPanel::Login,
                                            ));
                                        }
                                    });
                                });
                        }

                        // Error banner
                        if !dialog.error.is_empty() {
                            ui.add_space(10.0);
                            Frame::new()
                                .fill(Palette::ERR_BG)
                                .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(&dialog.error)
                                            .size(12.5)
                                            .color(Palette::ERR_INK),
                                    );
                                });
                        }

                        ui.add_space(12.0);

                        match dialog.panel {
                            AccountPanel::Register => {
                                ui.label(
                                    RichText::new("邮箱地址")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                ui.add_space(4.0);
                                ui.add_enabled_ui(!locked, |ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut dialog.register_email)
                                            .hint_text("you@example.com")
                                            .desired_width(f32::INFINITY)
                                            .margin(Margin::symmetric(10, 7)),
                                    )
                                });
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("设置密码")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                ui.add_space(4.0);
                                let pw_resp = ui
                                    .add_enabled_ui(!locked, |ui| {
                                        ui.add(
                                            TextEdit::singleline(&mut dialog.register_password)
                                                .password(true)
                                                .hint_text("至少 8 位密码")
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 7)),
                                        )
                                    })
                                    .inner;
                                let enter = pw_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                    && !locked;
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("至少 8 位密码，注册即领 10 万免费体验 Token")
                                        .size(12.0)
                                        .color(Palette::MUTED),
                                );

                                if dialog.email_exists {
                                    ui.add_space(8.0);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add_enabled_ui(!locked, |ui| {
                                                link_button(ui, "直接去登录", 12.5)
                                            })
                                            .inner
                                            .clicked()
                                        {
                                            action = Some(DialogAction::SwitchRegisterToLogin);
                                        }
                                        let left_w = ui.available_width().max(40.0);
                                        ui.allocate_ui_with_layout(
                                            vec2(left_w, 22.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.add(
                                                    Label::new(
                                                        RichText::new("该邮箱已注册")
                                                            .size(12.5)
                                                            .color(Palette::MUTED),
                                                    )
                                                    .truncate(),
                                                );
                                            },
                                        );
                                    });
                                }

                                ui.add_space(14.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(
                                                ui,
                                                "发送验证码并注册",
                                                Some(vec2(0.0, 32.0)),
                                                13.0,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                        || enter
                                    {
                                        action = Some(DialogAction::SubmitRegister {
                                            email: dialog.register_email.clone(),
                                            password: dialog.register_password.clone(),
                                        });
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| quiet_button(ui, "取消", 13.0))
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::Close);
                                    }
                                });
                            }

                            AccountPanel::Verify => {
                                // Right-aligned button first so long email never clips "修改邮箱"
                                let sent_text = format!("验证码已发送至 {}", dialog.verify_email);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            link_button(ui, "修改邮箱", 12.5)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::BackToRegister);
                                    }
                                    let left_w = ui.available_width().max(60.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(left_w, 22.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(&sent_text)
                                                        .size(12.5)
                                                        .color(Palette::MUTED),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&sent_text);
                                        },
                                    );
                                });

                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("6 位邮箱验证码")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                ui.add_space(4.0);
                                let code_resp = ui
                                    .add_enabled_ui(!locked, |ui| {
                                        ui.add(
                                            TextEdit::singleline(&mut dialog.verify_code)
                                                .font(FontId::monospace(18.0))
                                                .hint_text("000000")
                                                .char_limit(6)
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 8)),
                                        )
                                    })
                                    .inner;
                                let enter = code_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                    && !locked;

                                ui.add_space(8.0);
                                // Right-aligned resend button first so long server message never clips it
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled_ui(can_resend, |ui| {
                                            link_button(ui, &resend_label, 12.5)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::ResendCode);
                                    }
                                    let left_w = ui.available_width().max(60.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(left_w, 22.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(&dialog.verify_hint)
                                                        .size(12.5)
                                                        .color(Palette::MUTED),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&dialog.verify_hint);
                                        },
                                    );
                                });

                                ui.add_space(14.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(
                                                ui,
                                                "验证并登录",
                                                Some(vec2(0.0, 32.0)),
                                                13.0,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                        || enter
                                    {
                                        action = Some(DialogAction::SubmitVerify {
                                            code: dialog.verify_code.clone(),
                                        });
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| quiet_button(ui, "返回", 13.0))
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::BackToRegister);
                                    }
                                });
                            }

                            AccountPanel::Login => {
                                ui.label(
                                    RichText::new("邮箱地址")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                ui.add_space(4.0);
                                ui.add_enabled_ui(!locked, |ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut dialog.login_email)
                                            .hint_text("you@example.com")
                                            .desired_width(f32::INFINITY)
                                            .margin(Margin::symmetric(10, 7)),
                                    )
                                });
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("密码")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                ui.add_space(4.0);
                                let pw_resp = ui
                                    .add_enabled_ui(!locked, |ui| {
                                        ui.add(
                                            TextEdit::singleline(&mut dialog.login_password)
                                                .password(true)
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 7)),
                                        )
                                    })
                                    .inner;
                                let enter = pw_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                    && !locked;

                                if let Some(msg) = &dialog.turnstile_message {
                                    let url = dialog
                                        .turnstile_url
                                        .clone()
                                        .filter(|u| !u.trim().is_empty())
                                        .unwrap_or_else(|| {
                                            if pending_web_login_url.trim().is_empty() {
                                                ACCOUNTS_URL.to_owned()
                                            } else {
                                                pending_web_login_url.clone()
                                            }
                                        });
                                    ui.add_space(10.0);
                                    Frame::new()
                                        .fill(Palette::WARN_BG)
                                        .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(12, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(msg)
                                                    .size(12.5)
                                                    .color(Palette::WARN_INK),
                                            );
                                            ui.add_space(8.0);
                                            if ui
                                                .add_enabled_ui(!locked, |ui| {
                                                    primary_button(
                                                        ui,
                                                        "去网页登录 ↗",
                                                        Some(vec2(0.0, 30.0)),
                                                        12.5,
                                                    )
                                                })
                                                .inner
                                                .clicked()
                                            {
                                                action = Some(DialogAction::OpenExternal(url));
                                            }
                                        });
                                }

                                ui.add_space(14.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(ui, "登录", Some(vec2(0.0, 32.0)), 13.0)
                                        })
                                        .inner
                                        .clicked()
                                        || enter
                                    {
                                        action = Some(DialogAction::SubmitLogin {
                                            email: dialog.login_email.clone(),
                                            password: dialog.login_password.clone(),
                                        });
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| quiet_button(ui, "取消", 13.0))
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::Close);
                                    }
                                });
                            }

                            AccountPanel::Profile => {
                                let col_w = (content_width - 8.0) / 2.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    profile_stat_card(ui, "账号邮箱", &profile_view.email, col_w);
                                    profile_stat_card(ui, "工作区", &profile_view.workspace, col_w);
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    profile_stat_card(ui, "套餐方案", &profile_view.tier, col_w);
                                    profile_stat_card(
                                        ui,
                                        "近 30 天用量 / AST 省钱",
                                        &profile_view.usage_30d,
                                        col_w,
                                    );
                                });

                                if let Some(meter) = &profile_view.trial_meter {
                                    ui.add_space(10.0);
                                    Frame::new()
                                        .fill(Palette::SURFACE)
                                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(12, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("体验包余量")
                                                        .size(12.5)
                                                        .color(Palette::MUTED),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&meter.text)
                                                                .size(12.5)
                                                                .strong()
                                                                .color(Palette::INK),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(6.0);
                                            let (bar_rect, _) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 7.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                bar_rect,
                                                CornerRadius::same(4),
                                                Palette::BORDER,
                                            );
                                            let fill_w = bar_rect.width()
                                                * (f32::from(meter.percent) / 100.0);
                                            if fill_w > 0.0 {
                                                let fill_rect = Rect::from_min_size(
                                                    bar_rect.min,
                                                    vec2(fill_w, bar_rect.height()),
                                                );
                                                let fill_color = if meter.warn {
                                                    Palette::WARN_INK
                                                } else {
                                                    Palette::ACCENT
                                                };
                                                ui.painter().rect_filled(
                                                    fill_rect,
                                                    CornerRadius::same(4),
                                                    fill_color,
                                                );
                                            }
                                        });
                                }

                                ui.add_space(14.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(
                                                ui,
                                                "打开控制台 ↗",
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action =
                                            Some(DialogAction::OpenExternal(console_url.clone()));
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            secondary_button(
                                                ui,
                                                "升级 / 绑自有 Key ↗",
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action =
                                            Some(DialogAction::OpenExternal(upgrade_url.clone()));
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            quiet_button(ui, "刷新状态", 12.5)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::RefreshAccount(true));
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            quiet_button(ui, "退出登录", 12.5)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action = Some(DialogAction::Logout);
                                    }
                                });
                            }
                        }
                    }

                    Some(ActiveDialog::ClientStatus(dialog)) => {
                        ui.label(
                            RichText::new(&dialog.title)
                                .size(16.0)
                                .strong()
                                .color(Palette::INK),
                        );
                        ui.add_space(8.0);
                        ScrollArea::vertical()
                            .max_height(220.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&dialog.detail)
                                            .size(13.0)
                                            .color(Palette::INK_SUB),
                                    )
                                    .wrap(),
                                );
                            });

                        if let Some(path) = &dialog.profile_path {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("配置文件")
                                    .size(13.0)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.add_space(4.0);
                            let mut readonly = path.as_str();
                            Frame::new()
                                .fill(Palette::SURFACE_2)
                                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut readonly)
                                            .frame(false)
                                            .desired_width(f32::INFINITY)
                                            .text_color(Palette::INK_SUB),
                                    );
                                });
                        }

                        ui.add_space(16.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    quiet_button(ui, &dialog.close_label, 13.0)
                                })
                                .inner
                                .clicked()
                            {
                                action = Some(DialogAction::Close);
                            }

                            if dialog.show_official_download
                                && let Some(client) = dialog.client
                                && ui
                                    .add_enabled_ui(!busy, |ui| {
                                        primary_button(
                                            ui,
                                            "官方下载",
                                            Some(vec2(0.0, 32.0)),
                                            13.0,
                                        )
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::OpenOfficialDownload(client));
                            }

                            if let Some(confirm) = &dialog.confirm_action
                                && ui
                                    .add_enabled_ui(!busy, |ui| {
                                        primary_button(
                                            ui,
                                            &confirm.label,
                                            Some(vec2(0.0, 32.0)),
                                            13.0,
                                        )
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::ExecuteConfirm(confirm.kind.clone()));
                            }

                            if dialog.show_confirm_restore
                                && let Some(client) = dialog.client
                                && ui
                                    .add_enabled_ui(!busy, |ui| {
                                        primary_button(
                                            ui,
                                            "确认恢复",
                                            Some(vec2(0.0, 32.0)),
                                            13.0,
                                        )
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::ConfirmRestore(client));
                            }

                            if dialog.show_confirm_import
                                && let Some(client) = dialog.client
                                && ui
                                    .add_enabled_ui(!busy, |ui| {
                                        primary_button(
                                            ui,
                                            "确认导入",
                                            Some(vec2(0.0, 32.0)),
                                            13.0,
                                        )
                                    })
                                    .inner
                                    .clicked()
                            {
                                action = Some(DialogAction::ConfirmImport(client));
                            }

                            if let Some(path) = &dialog.profile_path {
                                let label = if dialog.copied {
                                    "已复制"
                                } else {
                                    "复制路径"
                                };
                                if ui
                                    .add_enabled_ui(!busy, |ui| quiet_button(ui, label, 13.0))
                                    .inner
                                    .clicked()
                                {
                                    ctx.copy_text(path.clone());
                                    dialog.copied = true;
                                }
                            }
                        });
                    }

                    Some(ActiveDialog::CursorSetup(dialog)) => {
                        ui.label(
                            RichText::new("Cursor 配置引导")
                                .size(16.0)
                                .strong()
                                .color(Palette::INK),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("Base URL: {}", dialog.guide.base_url))
                                .monospace()
                                .size(12.5)
                                .color(Palette::INK_SUB),
                        );
                        for step in &dialog.guide.checklist {
                            ui.label(RichText::new(*step).size(12.0).color(Palette::MUTED));
                        }
                        if !dialog.error.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&dialog.error)
                                    .size(12.5)
                                    .color(Palette::ERR_INK),
                            );
                        }
                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    primary_button(ui, "我已完成配置", Some(vec2(0.0, 32.0)), 13.0)
                                })
                                .inner
                                .clicked()
                            {
                                action = Some(DialogAction::ConfirmImport(Client::Cursor));
                            }
                            if ui
                                .add_enabled_ui(!busy, |ui| quiet_button(ui, "关闭", 13.0))
                                .inner
                                .clicked()
                            {
                                action = Some(DialogAction::Close);
                            }
                        });
                    }

                    None => {}
                }
            });

        if let Some(dialog_action) = action {
            self.execute_dialog_action(dialog_action);
        }
    }

    fn execute_dialog_action(&mut self, action: DialogAction) {
        match action {
            DialogAction::Close => self.model.close_dialog(),
            DialogAction::SubmitKey { client, mode, key } => match mode {
                KeyEditorMode::Apply => {
                    self.start_client_operation(client, ClientOperation::Apply, key);
                }
                KeyEditorMode::PrepareInstaller => {
                    self.start_prepare_installer(client, key);
                }
            },
            DialogAction::OpenOfficialDownload(client) => {
                self.worker
                    .dispatch(WorkerCommand::OpenDownload { client });
            }
            DialogAction::OpenAccountRegister => {
                self.model.open_account_dialog(AccountPanel::Register);
            }
            DialogAction::AutoApplyClient(client) => {
                self.start_auto_apply(Some(client));
            }
            DialogAction::SwitchAccountPanel(panel) => {
                if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                    dialog.switch_panel(panel);
                }
            }
            DialogAction::SwitchRegisterToLogin => {
                if let Some(ActiveDialog::Account(dialog)) = &mut self.model.active_dialog {
                    dialog.switch_register_to_login();
                }
            }
            DialogAction::BackToRegister => self.model.account_back_to_register(),
            DialogAction::SubmitRegister { email, password } => {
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
            DialogAction::SubmitVerify { code } => {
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
            DialogAction::ResendCode => {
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
            DialogAction::SubmitLogin { email, password } => {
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
            DialogAction::OpenExternal(url) => {
                self.worker.dispatch(WorkerCommand::OpenAccountLink { url });
            }
            DialogAction::RefreshAccount(report_errors) => {
                self.start_account_refresh(report_errors);
            }
            DialogAction::Logout => self.start_logout(),
            DialogAction::ConfirmImport(client) => {
                self.start_client_operation(client, ClientOperation::ConfirmImport, None);
            }
            DialogAction::ConfirmRestore(client) => {
                self.start_client_operation(client, ClientOperation::ConfirmRestore, None);
            }
            DialogAction::ExecuteConfirm(kind) => {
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
        }
    }
}

impl eframe::App for GatewayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.closing_for_update
            && (self.worker.in_progress() || self.model.busy)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.model.global_status = "请等待当前操作完成".into();
            self.model.global_status_error = true;
        }

        self.tick_resend_cooldown(ctx);

        if self.model.active_dialog.is_some()
            && !self.model.busy
            && !self.model.account_loading
            && ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.model.close_dialog();
        }

        self.render_top_bar(ctx);
        self.render_status_bar(ctx);

        CentralPanel::default()
            .frame(Frame::new().fill(Palette::SURFACE).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 14,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                self.render_onboarding_bar(ui);
                ui.add_space(12.0);
                self.render_client_card(ui, Client::Codex);
                ui.add_space(12.0);
                self.render_client_card(ui, Client::Claude);
            });

        self.render_modal_dialog(ctx);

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

fn primary_button(
    ui: &mut egui::Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Palette::ACCENT;
        w.inactive.bg_fill = Palette::ACCENT;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        w.hovered.weak_bg_fill = Palette::ACCENT_HOVER;
        w.hovered.bg_fill = Palette::ACCENT_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        w.active.weak_bg_fill = Palette::ACCENT_HOVER;
        w.active.bg_fill = Palette::ACCENT_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        w.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        let mut btn = Button::new(
            RichText::new(text)
                .size(font_size)
                .strong()
                .color(Color32::WHITE),
        )
        .corner_radius(CornerRadius::same(7));
        if let Some(size) = min_size {
            btn = btn.min_size(size);
        }
        ui.add(btn)
    })
    .inner
}

fn secondary_button(
    ui: &mut egui::Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> egui::Response {
    let mut btn = Button::new(RichText::new(text).size(font_size).color(Palette::INK))
        .corner_radius(CornerRadius::same(7));
    if let Some(size) = min_size {
        btn = btn.min_size(size);
    }
    ui.add(btn)
}

fn quiet_button(ui: &mut egui::Ui, text: &str, font_size: f32) -> egui::Response {
    quiet_button_colored(ui, text, font_size, Palette::INK_SUB)
}

fn quiet_button_colored(
    ui: &mut egui::Ui,
    text: &str,
    font_size: f32,
    color: Color32,
) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0_f32, color);
        w.hovered.weak_bg_fill = Palette::SURFACE_2;
        w.hovered.bg_fill = Palette::SURFACE_2;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0_f32, color);
        w.active.weak_bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0_f32, color);
        ui.add(
            Button::new(RichText::new(text).size(font_size).color(color))
                .corner_radius(CornerRadius::same(6))
                .min_size(vec2(0.0, 28.0)),
        )
    })
    .inner
}

fn link_button(ui: &mut egui::Ui, text: &str, font_size: f32) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
        w.hovered.weak_bg_fill = Palette::ACCENT_SOFT;
        w.hovered.bg_fill = Palette::ACCENT_SOFT;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        w.active.weak_bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        ui.add(
            Button::new(
                RichText::new(text)
                    .size(font_size)
                    .strong()
                    .color(Palette::ACCENT),
            )
            .corner_radius(CornerRadius::same(4)),
        )
    })
    .inner
}

fn tab_button(ui: &mut egui::Ui, text: &str, selected: bool, width: f32) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        let fg = if selected {
            Palette::ACCENT
        } else {
            Palette::SLATE_600
        };
        if selected {
            w.inactive.weak_bg_fill = Palette::CARD;
            w.inactive.bg_fill = Palette::CARD;
            w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
            w.hovered.weak_bg_fill = Palette::CARD;
            w.hovered.bg_fill = Palette::CARD;
            w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
        } else {
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 165);
            w.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 165);
            w.hovered.bg_stroke = Stroke::NONE;
        }
        let mut rich = RichText::new(text).size(13.0).color(fg);
        if selected {
            rich = rich.strong();
        }
        ui.add_sized(
            vec2(width, 30.0),
            Button::new(rich).corner_radius(CornerRadius::same(6)),
        )
    })
    .inner
}

fn profile_stat_card(ui: &mut egui::Ui, label: &str, value: &str, width: f32) {
    let inner_w = (width - 22.0).max(80.0);
    Frame::new()
        .fill(Palette::SURFACE)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(11, 9))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(Label::new(RichText::new(label).size(11.5).color(Palette::MUTED)).truncate());
                ui.add(
                    Label::new(RichText::new(value).size(13.0).strong().color(Palette::INK))
                        .truncate(),
                )
                .on_hover_text(value);
            });
        });
}

fn ellipsize_to_width(ui: &egui::Ui, text: &str, font_id: FontId, max_width: f32) -> String {
    ui.fonts(|fonts| {
        let total = fonts
            .layout_no_wrap(text.to_owned(), font_id.clone(), Palette::INK)
            .size()
            .x;
        if total <= max_width {
            return text.to_owned();
        }
        let ellipsis_w = fonts.glyph_width(&font_id, '…');
        let budget = (max_width - ellipsis_w).max(0.0);
        let mut used = 0.0_f32;
        let mut out = String::new();
        for ch in text.chars() {
            let w = fonts.glyph_width(&font_id, ch);
            if used + w > budget && !out.is_empty() {
                break;
            }
            used += w;
            out.push(ch);
        }
        out.push('…');
        out
    })
}
