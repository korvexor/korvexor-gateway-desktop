use crate::desktop::Client;
use crate::ui::components::{
    accent_soft_button, copyable_value_box, horizontal_divider, link_button, pill_chip,
    primary_button, profile_stat_card, progress_bar, quiet_button, quiet_button_colored,
    secondary_button, tab_button,
};
use crate::ui::model::{
    ACCOUNTS_URL, AccountPanel, ActiveDialog, AppModel, ClientOperation, KeyEditorMode,
    WorkspaceTab,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Id, Key, Label, Layout, Margin, Modal, RichText,
    ScrollArea, Stroke, TextEdit, Ui, vec2,
};

pub(super) fn render_modal_dialog(
    ctx: &egui::Context,
    model: &mut AppModel,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    if model.active_dialog.is_none() {
        return;
    }

    let busy = model.busy;
    let account_loading = model.account_loading;
    let oidc_pending = model.oidc_pending;
    let locked = busy || account_loading;
    let editor_prompt = model.editor_account_prompt();
    let profile_view = model.account_profile_view();
    let resend_label = model.resend_button_label();
    let can_resend = model.can_resend_code();
    let console_url = model.console_url();
    let upgrade_url = model.profile_upgrade_url();
    let pending_web_login_url = model.pending_web_login_url.clone();
    let cursor_installed = model.client_state(Client::Cursor).installed;
    let cursor_has_key = model.client_state(Client::Cursor).key_mask.is_some();

    let dialog_width = match &model.active_dialog {
        Some(ActiveDialog::CursorSetup(_)) => 540.0,
        Some(ActiveDialog::Account(_)) => 450.0,
        _ => 430.0,
    };
    let content_width = dialog_width - 40.0;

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

            match &mut model.active_dialog {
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
                        ui.label(RichText::new(&editor.hint).size(12.0).color(Palette::MUTED));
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
                            actions.push(UiAction::SubmitKey {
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
                            actions.push(UiAction::CloseDialog);
                        }

                        if editor.show_official_download
                            && ui
                                .add_enabled_ui(!busy, |ui| quiet_button(ui, "官方下载", 13.0))
                                .inner
                                .clicked()
                        {
                            actions.push(UiAction::OpenOfficialDownload(editor.client));
                        }
                    });

                    ui.add_space(12.0);
                    horizontal_divider(ui);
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
                            actions.push(UiAction::OpenAccountDialog {
                                panel: AccountPanel::Register,
                                post_login_tab: None,
                            });
                        }
                        if editor_prompt.show_auto_apply
                            && ui
                                .add_enabled_ui(editor_prompt.enabled, |ui| {
                                    link_button(ui, "用当前账号自动生成 Key", 12.5)
                                })
                                .inner
                                .clicked()
                        {
                            actions.push(UiAction::AutoApply(Some(editor.client)));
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
                    render_account_dialog_body(
                        ui,
                        dialog,
                        content_width,
                        locked,
                        oidc_pending,
                        &profile_view,
                        &resend_label,
                        can_resend,
                        &console_url,
                        &upgrade_url,
                        &pending_web_login_url,
                        actions,
                    );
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
                        if copyable_value_box(ui, path, "复制路径", dialog.copied, !busy) {
                            ctx.copy_text(path.clone());
                            dialog.copied = true;
                        }
                    }

                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        if ui
                            .add_enabled_ui(!busy, |ui| quiet_button(ui, &dialog.close_label, 13.0))
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::CloseDialog);
                        }

                        if dialog.show_official_download
                            && let Some(client) = dialog.client
                            && ui
                                .add_enabled_ui(!busy, |ui| {
                                    primary_button(ui, "官方下载", Some(vec2(0.0, 32.0)), 13.0)
                                })
                                .inner
                                .clicked()
                        {
                            actions.push(UiAction::OpenOfficialDownload(client));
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
                            actions.push(UiAction::ExecuteConfirm(confirm.kind.clone()));
                        }

                        if dialog.show_confirm_restore
                            && let Some(client) = dialog.client
                            && ui
                                .add_enabled_ui(!busy, |ui| {
                                    primary_button(ui, "确认恢复", Some(vec2(0.0, 32.0)), 13.0)
                                })
                                .inner
                                .clicked()
                        {
                            actions.push(UiAction::OperateClient {
                                client,
                                operation: ClientOperation::ConfirmRestore,
                                confirm: false,
                            });
                        }

                        if dialog.show_confirm_import
                            && let Some(client) = dialog.client
                            && ui
                                .add_enabled_ui(!busy, |ui| {
                                    primary_button(ui, "确认导入", Some(vec2(0.0, 32.0)), 13.0)
                                })
                                .inner
                                .clicked()
                        {
                            actions.push(UiAction::OperateClient {
                                client,
                                operation: ClientOperation::ConfirmImport,
                                confirm: false,
                            });
                        }
                    });
                }

                Some(ActiveDialog::CursorSetup(dialog)) => {
                    render_cursor_setup_dialog_body(
                        ctx,
                        ui,
                        dialog,
                        busy,
                        cursor_installed,
                        cursor_has_key,
                        clipboard_clear_secs_left,
                        actions,
                    );
                }

                None => {}
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_cursor_setup_dialog_body(
    ctx: &egui::Context,
    ui: &mut Ui,
    dialog: &mut crate::ui::model::CursorSetupDialog,
    busy: bool,
    cursor_installed: bool,
    cursor_has_key: bool,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    // Header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Cursor 配置引导")
                .size(16.5)
                .strong()
                .color(Palette::INK),
        );
        pill_chip(
            ui,
            "安全只读 · 不改写 SQLite",
            Palette::OK_BG,
            Palette::OK_BORDER,
            Palette::OK_INK,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled_ui(!busy, |ui| quiet_button(ui, "关闭", 12.5))
                .inner
                .clicked()
            {
                actions.push(UiAction::CloseDialog);
            }
        });
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new("按以下 4 步完成 Cursor 接入，关闭弹窗后内存中明文 Key 将自动清零。")
            .size(12.0)
            .color(Palette::MUTED),
    );

    ui.add_space(12.0);

    ScrollArea::vertical()
        .max_height(380.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            // Step 1: Copy Base URL
            step_header(ui, "1", "复制 Base URL", Some("必须以 /v1 结尾"));
            ui.add_space(5.0);
            let base_url = dialog.guide.base_url.clone();
            if copyable_value_box(
                ui,
                &base_url,
                "复制地址",
                dialog.copied_field == Some("base_url"),
                !busy,
            ) {
                ctx.copy_text(base_url);
                dialog.copied_field = Some("base_url");
            }

            ui.add_space(11.0);

            // Step 2: Copy API Key with 60s auto-clear reminder
            step_header(
                ui,
                "2",
                "复制 Gateway API Key",
                Some("复制后 60 秒自动清空剪贴板"),
            );
            ui.add_space(5.0);
            let display_key = dialog
                .key_mask
                .as_deref()
                .map(|m| format!("kvx_{m}"))
                .unwrap_or_else(|| {
                    if dialog.raw_key.is_some() {
                        "kvx_••••••••••••".to_owned()
                    } else {
                        "正在从安全凭据库读取…".to_owned()
                    }
                });
            let can_copy_key = !busy && dialog.raw_key.is_some();
            let key_copied = dialog.copied_field == Some("api_key");
            if copyable_value_box(ui, &display_key, "复制 Key", key_copied, can_copy_key)
                && let Some(secret) = dialog.raw_key.clone()
            {
                dialog.copied_field = Some("api_key");
                actions.push(UiAction::CopySecretWithAutoClear { text: secret });
            }
            if let Some(secs) = clipboard_clear_secs_left {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!("API Key 已复制，{secs} 秒后自动清空剪贴板"))
                        .size(11.5)
                        .color(Palette::ACCENT_INK),
                );
            } else if dialog.raw_key.is_none() && !cursor_has_key {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("尚未为 Cursor 保存 API Key。")
                            .size(11.5)
                            .color(Palette::WARN_INK),
                    );
                    if link_button(ui, "立即配置 Key →", 11.5).clicked() {
                        actions.push(UiAction::OpenKeyEditor {
                            client: Client::Cursor,
                            mode: KeyEditorMode::Apply,
                        });
                    }
                });
            }

            ui.add_space(11.0);

            // Step 3: + Add Model -> korvexor/auto
            step_header(
                ui,
                "3",
                "在 Cursor 中添加模型（+ Add Model → korvexor/auto）",
                None,
            );
            ui.add_space(5.0);
            let rec_model = dialog.guide.recommended_model.clone();
            if copyable_value_box(
                ui,
                &rec_model,
                "复制模型",
                dialog.copied_field == Some("model"),
                !busy,
            ) {
                ctx.copy_text(rec_model);
                dialog.copied_field = Some("model");
            }
            if !dialog.guide.virtual_models.is_empty() {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new("兼容虚拟槽位（点按复制）：")
                            .size(11.5)
                            .color(Palette::MUTED),
                    );
                    for vm in dialog.guide.virtual_models.clone() {
                        if quiet_button_colored(ui, &vm, 11.5, Palette::ACCENT_INK).clicked() {
                            ctx.copy_text(vm.clone());
                            dialog.copied_field = Some("virtual_model");
                            actions.push(UiAction::CopyText {
                                text: vm.clone(),
                                toast: Some(format!("已复制模型名：{vm}")),
                            });
                        }
                    }
                });
            }

            ui.add_space(11.0);

            // Step 4: Checklist in Cursor Settings -> Models
            step_header(ui, "4", "在 Cursor Settings → Models 开启并验证", None);
            ui.add_space(5.0);
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for step in &dialog.guide.checklist {
                        ui.add(
                            Label::new(RichText::new(*step).size(12.0).color(Palette::INK_SUB))
                                .wrap(),
                        );
                    }
                });
        });

    if !dialog.error.is_empty() {
        ui.add_space(8.0);
        Frame::new()
            .fill(Palette::ERR_BG)
            .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    Label::new(
                        RichText::new(&dialog.error)
                            .size(12.0)
                            .color(Palette::ERR_INK),
                    )
                    .wrap(),
                );
            });
    }

    ui.add_space(14.0);
    horizontal_divider(ui);
    ui.add_space(10.0);

    // Footer Actions
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .add_enabled_ui(!busy && cursor_installed, |ui| {
                secondary_button(ui, "启动 Cursor", Some(vec2(0.0, 32.0)), 12.5)
            })
            .inner
            .clicked()
        {
            actions.push(UiAction::LaunchClient(Client::Cursor));
        }
        if ui
            .add_enabled_ui(!busy && cursor_has_key, |ui| {
                accent_soft_button(ui, "立即测试连接", Some(vec2(0.0, 32.0)), 12.5)
            })
            .inner
            .clicked()
        {
            actions.push(UiAction::OperateClient {
                client: Client::Cursor,
                operation: ClientOperation::TestInference,
                confirm: false,
            });
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui
                .add_enabled_ui(!busy, |ui| {
                    primary_button(ui, "我已完成配置", Some(vec2(0.0, 32.0)), 13.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OperateClient {
                    client: Client::Cursor,
                    operation: ClientOperation::ConfirmImport,
                    confirm: false,
                });
            }
        });
    });
}

fn step_header(ui: &mut Ui, num: &str, title: &str, badge: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        pill_chip(ui, num, Palette::ACCENT, Palette::ACCENT, Color32::WHITE);
        ui.label(RichText::new(title).size(13.0).strong().color(Palette::INK));
        if let Some(b) = badge {
            pill_chip(
                ui,
                b,
                Palette::WARN_BG,
                Palette::WARN_BORDER,
                Palette::WARN_INK,
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_account_dialog_body(
    ui: &mut Ui,
    dialog: &mut crate::ui::model::AccountDialog,
    content_width: f32,
    locked: bool,
    oidc_pending: bool,
    profile_view: &crate::ui::model::AccountProfileView,
    resend_label: &str,
    can_resend: bool,
    console_url: &str,
    upgrade_url: &str,
    pending_web_login_url: &str,
    actions: &mut Vec<UiAction>,
) {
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
                actions.push(UiAction::CloseDialog);
            }
        });
    });

    // Browser SSO shortcut when on Register / Login panels
    if dialog.show_tabs() {
        ui.add_space(10.0);
        if oidc_pending {
            Frame::new()
                .fill(Palette::ACCENT_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("正在等待浏览器登录授权…")
                                .size(12.5)
                                .color(Palette::ACCENT_INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if quiet_button(ui, "取消", 12.0).clicked() {
                                actions.push(UiAction::CancelOidcLogin);
                            }
                        });
                    });
                });
        } else {
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked, |ui| {
                    accent_soft_button(
                        ui,
                        "浏览器一键登录 / 注册 ↗",
                        Some(vec2(full_w, 34.0)),
                        12.5,
                    )
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::StartOidcLogin {
                    post_login_tab: None,
                });
            }
        }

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
                                "邮箱验证码注册",
                                dialog.panel == AccountPanel::Register,
                                tab_w,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Register));
                    }
                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            tab_button(ui, "邮箱密码登录", dialog.panel == AccountPanel::Login, tab_w)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Login));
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
                ui.add(
                    Label::new(
                        RichText::new(&dialog.error)
                            .size(12.5)
                            .color(Palette::ERR_INK),
                    )
                    .wrap(),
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
            let enter =
                pw_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;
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
                        .add_enabled_ui(!locked, |ui| link_button(ui, "直接去登录", 12.5))
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchRegisterToLogin);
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
                        primary_button(ui, "发送验证码并注册", Some(vec2(0.0, 32.0)), 13.0)
                    })
                    .inner
                    .clicked()
                    || enter
                {
                    actions.push(UiAction::SubmitRegister {
                        email: dialog.register_email.clone(),
                        password: dialog.register_password.clone(),
                    });
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "取消", 13.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::CloseDialog);
                }
            });
        }

        AccountPanel::Verify => {
            let sent_text = format!("验证码已发送至 {}", dialog.verify_email);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(!locked, |ui| link_button(ui, "修改邮箱", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
                }
                let left_w = ui.available_width().max(60.0);
                ui.allocate_ui_with_layout(
                    vec2(left_w, 22.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(
                            Label::new(RichText::new(&sent_text).size(12.5).color(Palette::MUTED))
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
            let enter =
                code_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;

            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(can_resend, |ui| link_button(ui, resend_label, 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::ResendCode);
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
                        primary_button(ui, "验证并登录", Some(vec2(0.0, 32.0)), 13.0)
                    })
                    .inner
                    .clicked()
                    || enter
                {
                    actions.push(UiAction::SubmitVerify {
                        code: dialog.verify_code.clone(),
                    });
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "返回", 13.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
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
            let enter =
                pw_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;

            if let Some(msg) = &dialog.turnstile_message {
                let url = dialog
                    .turnstile_url
                    .clone()
                    .filter(|u| !u.trim().is_empty())
                    .unwrap_or_else(|| {
                        if pending_web_login_url.trim().is_empty() {
                            ACCOUNTS_URL.to_owned()
                        } else {
                            pending_web_login_url.to_owned()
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
                        ui.label(RichText::new(msg).size(12.5).color(Palette::WARN_INK));
                        ui.add_space(8.0);
                        if ui
                            .add_enabled_ui(!locked, |ui| {
                                primary_button(ui, "去网页登录 ↗", Some(vec2(0.0, 30.0)), 12.5)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenExternal(url));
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
                    actions.push(UiAction::SubmitLogin {
                        email: dialog.login_email.clone(),
                        password: dialog.login_password.clone(),
                    });
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "取消", 13.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::CloseDialog);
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
                profile_stat_card(ui, "近 30 天用量 / AST 省钱", &profile_view.usage_30d, col_w);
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
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(&meter.text)
                                        .size(12.5)
                                        .strong()
                                        .color(Palette::INK),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        progress_bar(ui, meter.percent, meter.warn);
                    });
            }

            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "套餐与 CDK", Some(vec2(0.0, 30.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::CloseDialog);
                    actions.push(UiAction::SwitchTab(WorkspaceTab::PlanCdk));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(ui, "打开控制台 ↗", Some(vec2(0.0, 30.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(console_url.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "升级 / 绑 Key ↗", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(upgrade_url.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "刷新状态", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::RefreshAccount(true));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "退出登录", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::Logout);
                }
            });
        }
    }
}
