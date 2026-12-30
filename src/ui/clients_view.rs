use crate::configuration::cursor::cursor_setup_checklist;
use crate::desktop::Client;
use crate::ui::components::{
    accent_soft_button, card_frame, copyable_value_box, horizontal_divider, inline_confirm_strip,
    link_button, pill_chip, primary_button, quiet_button, quiet_button_colored, secondary_button,
    status_badge, status_dot, step_header,
};
use crate::ui::model::{
    AccountPanel, AppModel, BadgeTone, ClientOperation, InlineConfirm, WorkspaceRoute,
    client_index, format_number, format_percent, resolve_account_plan_label,
};
use crate::ui::theme::{Metrics, Palette};
use crate::ui::view::UiAction;
use egui::{
    Align, CornerRadius, Frame, Key, Label, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, pos2, vec2,
};

pub(super) fn render_clients_view(
    ctx: &egui::Context,
    ui: &mut Ui,
    model: &mut AppModel,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    render_smart_top_banner(ui, model, actions);
    ui.add_space(10.0);

    let visible = model.visible_clients();
    if !visible.contains(&model.selected_client) {
        model.select_client(Client::Codex);
    }

    let total_w = ui.available_width();
    let total_h = ui.available_height().max(260.0);
    let list_w = 232.0_f32.min((total_w * 0.34).max(196.0));
    let gap = 12.0;
    let detail_w = (total_w - list_w - gap).max(340.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left Master Pane: Client List (scrollable at compact 900x640 viewports)
        ui.allocate_ui_with_layout(
            vec2(list_w, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(list_w);
                ui.set_min_height(total_h);
                ScrollArea::vertical()
                    .id_salt("client_list_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_client_master_list(ui, model, &visible, actions);
                    });
            },
        );

        // Right Detail Pane: Scrollable Client Configuration Workspace
        ui.allocate_ui_with_layout(
            vec2(detail_w, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(detail_w);
                ui.set_min_height(total_h);
                ScrollArea::vertical()
                    .id_salt("client_detail_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let client = model.selected_client;
                        render_client_detail_pane(
                            ctx,
                            ui,
                            model,
                            client,
                            clipboard_clear_secs_left,
                            actions,
                        );
                    });
            },
        );
    });
}

fn render_client_master_list(
    ui: &mut Ui,
    model: &AppModel,
    visible: &[Client],
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(loc.t("客户端", "Clients"))
                .size(13.5)
                .strong()
                .color(Palette::INK),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled_ui(!model.busy, |ui| {
                    quiet_button(ui, loc.t("扫描", "Scan"), 11.5)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::RefreshStatus);
            }
        });
    });
    ui.add_space(5.0);

    for &client in visible {
        let card = model.client_card_view(client);
        let selected = model.selected_client == client;
        let (bg, border) = if selected {
            (
                Palette::ACCENT_SOFT,
                Stroke::new(1.5_f32, Palette::ACCENT_BORDER_STRONG),
            )
        } else {
            (Palette::CARD, Stroke::new(1.0_f32, Palette::CARD_BORDER))
        };

        let frame_resp = Frame::new()
            .fill(bg)
            .stroke(border)
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let dot_color = match card.badge_tone {
                        BadgeTone::Connected => Palette::OK_DOT,
                        BadgeTone::Attention => Palette::WARN_DOT,
                        BadgeTone::Neutral => Palette::MUTED,
                    };
                    status_dot(ui, dot_color, 3.5);
                    ui.add(
                        Label::new(
                            RichText::new(card.display_name)
                                .size(13.0)
                                .strong()
                                .color(if selected {
                                    Palette::ACCENT_INK
                                } else {
                                    Palette::INK
                                }),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let badge_color = match card.badge_tone {
                            BadgeTone::Connected => Palette::OK_INK,
                            BadgeTone::Attention => Palette::WARN_INK,
                            BadgeTone::Neutral => Palette::MUTED,
                        };
                        ui.label(
                            RichText::new(card.badge_text)
                                .size(11.0)
                                .color(badge_color),
                        );
                    });
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let ver_label = if let Some(ver) = &card.version {
                        if ver.starts_with('v') {
                            ver.clone()
                        } else {
                            format!("v{ver}")
                        }
                    } else if card.installed {
                        loc.t("已安装", "Installed").to_owned()
                    } else {
                        loc.t("未安装", "Not Installed").to_owned()
                    };
                    ui.label(RichText::new(ver_label).size(11.0).color(Palette::MUTED));
                    ui.label(RichText::new("·").size(11.0).color(Palette::BORDER_HOVER));
                    ui.label(
                        RichText::new(card.config_mode_label)
                            .size(11.0)
                            .color(Palette::MUTED),
                    );
                    if let Some(ms) = card.last_latency_ms {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{ms}ms"))
                                    .size(11.0)
                                    .color(Palette::OK_INK),
                            );
                        });
                    }
                });
            });

        let click_resp = ui.interact(
            frame_resp.response.rect,
            ui.id().with(("client_row", client.id())),
            Sense::click(),
        );
        if click_resp.hovered() && !selected {
            ui.painter().rect_stroke(
                frame_resp.response.rect,
                CornerRadius::same(9),
                Stroke::new(1.0_f32, Palette::BORDER_HOVER),
                egui::StrokeKind::Inside,
            );
        }
        if selected {
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    pos2(r.left() + 2.0, r.top() + 7.0),
                    vec2(3.0, r.height() - 14.0),
                ),
                CornerRadius::same(2),
                Palette::ACCENT,
            );
        }
        if click_resp.clicked() {
            actions.push(UiAction::SelectClient(client));
        }
        ui.add_space(6.0);
    }

    if !model.should_show_claude_desktop_card() {
        ui.add_space(2.0);
        if quiet_button_colored(
            ui,
            loc.t("+ 显示 Claude Desktop", "+ Show Claude Desktop"),
            11.5,
            Palette::MUTED,
        )
        .clicked()
        {
            actions.push(UiAction::ToggleShowClaudeDesktop(true));
        }
    }
}

fn render_client_detail_pane(
    ctx: &egui::Context,
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let is_cursor = matches!(client, Client::Cursor);
    let card = model.client_card_view(client);
    let state_restart_pending = model.client_state(client).restart_state == "pending";
    let state_desktop_app_installed = model.client_state(client).desktop_app_installed;
    let state_automatic = model.client_state(client).automatic;
    let state_supports_restart = model.client_state(client).supports_restart;
    let state_config_state = model.client_state(client).configuration_state;
    let state_profile_path = model.client_state(client).profile_path.clone();
    let has_key_mask = card.key_mask.is_some();

    // 1. Overview & Action Card (tighter padding for Cursor so everything fits without scrollbars)
    let overview_margin = if is_cursor {
        Margin::symmetric(14, 10)
    } else {
        Margin::symmetric(16, 13)
    };
    card_frame().inner_margin(overview_margin).show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Title + Version + Status Badge (+ Metadata Pills on same row for Cursor)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            ui.label(
                RichText::new(card.display_name)
                    .size(if is_cursor { 16.0 } else { 17.0 })
                    .strong()
                    .color(Palette::INK),
            );
            let ver_label = if let Some(ver) = &card.version {
                if ver.starts_with('v') {
                    ver.clone()
                } else {
                    format!("v{ver}")
                }
            } else if card.installed {
                loc.t("已安装", "Installed").to_owned()
            } else {
                loc.t("未检测到安装", "Not Detected").to_owned()
            };
            ui.label(RichText::new(ver_label).size(12.0).color(Palette::MUTED));
            status_badge(ui, card.badge_text, card.badge_tone);

            if is_cursor {
                pill_chip(
                    ui,
                    card.config_mode_label,
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::MUTED,
                );
                if let Some(latency_ms) = card.last_latency_ms {
                    pill_chip(
                        ui,
                        &format!("✓ {latency_ms}ms"),
                        Palette::OK_BG,
                        Palette::OK_BORDER,
                        Palette::OK_INK,
                    );
                }
                if let Some(mask) = &card.key_mask {
                    pill_chip(
                        ui,
                        &format!("Key: {mask}"),
                        Palette::SURFACE,
                        Palette::BORDER,
                        Palette::SLATE_600,
                    );
                }
            }
        });

        if !is_cursor {
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                pill_chip(
                    ui,
                    card.config_mode_label,
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::MUTED,
                );
                if let Some(model_badge) = card.model_badge {
                    pill_chip(
                        ui,
                        model_badge,
                        Palette::ACCENT_SOFT,
                        Palette::ACCENT_BORDER,
                        Palette::ACCENT_INK,
                    )
                    .on_hover_text(loc.t("Korvexor 智能自动路由", "Korvexor smart auto-routing"));
                }
                if let Some(latency_ms) = card.last_latency_ms {
                    pill_chip(
                        ui,
                        &format!("✓ {latency_ms}ms"),
                        Palette::OK_BG,
                        Palette::OK_BORDER,
                        Palette::OK_INK,
                    );
                }
                if let Some(mask) = &card.key_mask {
                    pill_chip(
                        ui,
                        &format!("Key: {mask}"),
                        Palette::SURFACE,
                        Palette::BORDER,
                        Palette::SLATE_600,
                    );
                }
            });
        }

        // Config path or install command strip
        if let Some(path) = &card.config_path {
            ui.add_space(if is_cursor { 6.0 } else { 9.0 });
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 22.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if ui
                                .add_enabled_ui(!model.busy, |ui| {
                                    quiet_button_colored(
                                        ui,
                                        loc.t("打开目录", "Open Folder"),
                                        11.5,
                                        Palette::ACCENT_INK,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenConfigDir(client));
                            }
                            if quiet_button(ui, loc.t("复制", "Copy"), 11.5).clicked() {
                                let toast = if loc.is_en() {
                                    format!("Copied config path: {path}")
                                } else {
                                    format!("已复制配置路径：{path}")
                                };
                                actions.push(UiAction::CopyText {
                                    text: path.clone(),
                                    toast: Some(toast),
                                });
                            }
                            let left_w = ui.available_width().max(60.0);
                            ui.allocate_ui_with_layout(
                                vec2(left_w, 20.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(path)
                                                .monospace()
                                                .size(11.5)
                                                .color(Palette::MUTED),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(path);
                                },
                            );
                        },
                    );
                });
        } else if !card.installed
            && let Some(hint) = card.install_hint
        {
            ui.add_space(if is_cursor { 6.0 } else { 9.0 });
            if copyable_value_box(ui, hint, loc.t("复制", "Copy"), false, true, loc) {
                let toast = if loc.is_en() {
                    format!("Copied install command: {hint}")
                } else {
                    format!("已复制安装命令：{hint}")
                };
                actions.push(UiAction::CopyText {
                    text: hint.to_owned(),
                    toast: Some(toast),
                });
            }
        }

        ui.add_space(if is_cursor { 8.0 } else { 10.0 });
        let btn_h = if is_cursor { 28.0 } else { 31.0 };

        // Wrapped Primary Action Bar
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);

            if card.can_auto_apply {
                let auto_label = if card.configured || has_key_mask {
                    loc.t("重新配置", "Reconfigure")
                } else {
                    loc.t("配置", "Configure")
                };
                if primary_button(ui, auto_label, Some(vec2(0.0, btn_h)), 12.5)
                    .on_hover_text(loc.t(
                        "使用当前登录账号自动签发专属 Key 并完成配置",
                        "Auto-provision a dedicated API key and configure this client",
                    ))
                    .clicked()
                {
                    actions.push(UiAction::AutoApply(Some(client)));
                }
            } else if !card.installed {
                if ui
                    .add_enabled_ui(!model.busy, |ui| {
                        primary_button(
                            ui,
                            loc.t("下载", "Download"),
                            Some(vec2(0.0, btn_h)),
                            12.5,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::Navigate(WorkspaceRoute::Installers));
                }
                if ui
                    .add_enabled_ui(card.can_official_download, |ui| {
                        secondary_button(
                            ui,
                            loc.t("官方下载", "Official"),
                            Some(vec2(0.0, btn_h)),
                            12.5,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenOfficialDownload(client));
                }
            }

            if ui
                .add_enabled_ui(card.can_test_inference, |ui| {
                    secondary_button(
                        ui,
                        loc.t("测试", "Test"),
                        Some(vec2(0.0, btn_h)),
                        12.5,
                    )
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OperateClient {
                    client,
                    operation: ClientOperation::TestInference,
                    confirm: false,
                });
            }

            if state_restart_pending && card.can_restart {
                if accent_soft_button(
                    ui,
                    loc.t("重启", "Restart"),
                    Some(vec2(0.0, btn_h)),
                    12.5,
                )
                .clicked()
                {
                    actions.push(UiAction::OperateClient {
                        client,
                        operation: ClientOperation::Restart,
                        confirm: !model.sandbox,
                    });
                }
            } else if card.installed {
                let tip = if state_desktop_app_installed {
                    if loc.is_en() {
                        format!("Launch {}", card.short_name)
                    } else {
                        format!("启动 {}", card.short_name)
                    }
                } else if loc.is_en() {
                    format!("Open {} terminal or app", card.short_name)
                } else {
                    format!("打开 {} 终端或应用", card.short_name)
                };
                if ui
                    .add_enabled_ui(!model.busy, |ui| {
                        secondary_button(
                            ui,
                            loc.t("启动", "Launch"),
                            Some(vec2(0.0, btn_h)),
                            12.5,
                        )
                        .on_hover_text(tip)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::LaunchClient(client));
                }
            }

            if card.can_restore
                && secondary_button(
                    ui,
                    loc.t("恢复", "Restore"),
                    Some(vec2(0.0, btn_h)),
                    12.5,
                )
                .on_hover_text(loc.t(
                    "还原此客户端的原始配置",
                    "Restore original configuration for this client",
                ))
                .clicked()
            {
                actions.push(UiAction::OperateClient {
                    client,
                    operation: ClientOperation::Restore,
                    confirm: !model.sandbox && state_automatic && state_supports_restart,
                });
            }

            if card.installed
                && card.supports_relay_installer
                && quiet_button_colored(
                    ui,
                    loc.t("安装包 →", "Installers →"),
                    12.0,
                    Palette::ACCENT_INK,
                )
                .clicked()
            {
                actions.push(UiAction::Navigate(WorkspaceRoute::Installers));
            }
        });

        // Inline 2-step confirmation strip for Restart / Restore
        match &model.pending_confirm {
            Some(InlineConfirm::Restart(target)) if *target == client => {
                ui.add_space(8.0);
                let title = if loc.is_en() {
                    format!("Restart {} now?", card.short_name)
                } else {
                    format!("确认重启 {}？", card.short_name)
                };
                let detail = if loc.is_en() {
                    format!("Please save any unsaved work in {} first.", card.short_name)
                } else {
                    format!("请先保存 {} 中尚未提交的工作。", card.short_name)
                };
                let (confirmed, cancelled) = inline_confirm_strip(
                    ui,
                    &title,
                    &detail,
                    loc.t("确认重启", "Restart"),
                    !model.busy,
                    loc,
                );
                if confirmed {
                    actions.push(UiAction::ExecuteConfirm(InlineConfirm::Restart(client)));
                } else if cancelled {
                    actions.push(UiAction::CancelConfirm);
                }
            }
            Some(InlineConfirm::Restore(target)) if *target == client => {
                ui.add_space(8.0);
                let title = if loc.is_en() {
                    format!("Restore original config for {}?", card.short_name)
                } else {
                    format!("确认恢复 {} 的原始配置？", card.short_name)
                };
                let detail = if loc.is_en() {
                    format!(
                        "This restores the backup and restarts {}. Save your work first.",
                        card.short_name
                    )
                } else {
                    format!("恢复后将还原原配置并重启 {}，请先保存当前工作。", card.short_name)
                };
                let (confirmed, cancelled) = inline_confirm_strip(
                    ui,
                    &title,
                    &detail,
                    loc.t("确认恢复", "Restore"),
                    !model.busy,
                    loc,
                );
                if confirmed {
                    actions.push(UiAction::ExecuteConfirm(InlineConfirm::Restore(client)));
                } else if cancelled {
                    actions.push(UiAction::CancelConfirm);
                }
            }
            _ => {}
        }

        // Inline Claude Desktop 3P Import / Restore Guidance Callout
        if matches!(client, Client::Claude) && state_config_state == "import_pending" {
            ui.add_space(10.0);
            Frame::new()
                .fill(Palette::ACCENT_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(loc.t(
                            "待完成：导入 Claude Desktop 配置文件",
                            "Action Needed: Import Claude Desktop Profile",
                        ))
                        .size(13.0)
                        .strong()
                        .color(Palette::ACCENT_INK),
                    );
                    ui.add_space(3.0);
                    ui.add(
                        Label::new(
                            RichText::new(loc.t(
                                "请在 Claude Desktop 的第三方模型设置中导入下方生成的 JSON 文件，然后重启应用并点击确认。",
                                "Import the generated JSON file in Claude Desktop third-party model settings, relaunch the app, then click Done.",
                            ))
                            .size(12.0)
                            .color(Palette::INK_SUB),
                        )
                        .wrap(),
                    );
                    if let Some(path) = &state_profile_path {
                        ui.add_space(5.0);
                        if copyable_value_box(
                            ui,
                            path,
                            loc.t("复制", "Copy"),
                            model.claude_path_copied,
                            !model.busy,
                            loc,
                        ) {
                            ctx.copy_text(path.clone());
                            model.claude_path_copied = true;
                        }
                    }
                    ui.add_space(7.0);
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            primary_button(
                                ui,
                                loc.t("已完成", "Done"),
                                Some(vec2(0.0, 28.0)),
                                12.5,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OperateClient {
                            client: Client::Claude,
                            operation: ClientOperation::ConfirmImport,
                            confirm: false,
                        });
                    }
                });
        } else if state_config_state == "restore_confirmation" {
            ui.add_space(10.0);
            Frame::new()
                .fill(Palette::WARN_BG)
                .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(loc.t(
                            "待确认：切回原始配置",
                            "Confirm: Switch Back to Original Settings",
                        ))
                        .size(13.0)
                        .strong()
                        .color(Palette::WARN_INK),
                    );
                    ui.add_space(3.0);
                    let detail = if matches!(client, Client::Cursor) {
                        loc.t(
                            "请先在 Cursor Settings → Models 关闭 Override OpenAI Base URL，再点击确认以清理本机保存的 Key。",
                            "Disable Override OpenAI Base URL in Cursor Settings → Models, then confirm to clear the saved key.",
                        )
                    } else {
                        loc.t(
                            "请先在 Claude Desktop 切回官方配置并重启应用，再点击确认以完成清理。",
                            "Switch back to official settings in Claude Desktop and relaunch, then confirm to finish.",
                        )
                    };
                    ui.add(
                        Label::new(RichText::new(detail).size(12.0).color(Palette::WARN_SUB))
                            .wrap(),
                    );
                    ui.add_space(7.0);
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            primary_button(
                                ui,
                                loc.t("确认恢复", "Confirm Restore"),
                                Some(vec2(0.0, 28.0)),
                                12.5,
                            )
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
                });
        } else if let Some(note) = &card.note
            && (!note.detail.trim().is_empty() || note.error || note.success)
            && !(is_cursor && !note.error && !note.success)
        {
            ui.add_space(8.0);
            let (bg, border, title_fg) = if note.error {
                (Palette::ERR_BG, Palette::ERR_BORDER, Palette::ERR_INK)
            } else if note.success {
                (Palette::OK_BG, Palette::OK_BORDER, Palette::OK_INK)
            } else {
                (Palette::SURFACE, Palette::BORDER, Palette::ACCENT_INK)
            };
            Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&note.label)
                            .size(12.0)
                            .strong()
                            .color(title_fg),
                    );
                    if !note.detail.trim().is_empty() {
                        ui.add_space(2.0);
                        ui.add(
                            Label::new(
                                RichText::new(&note.detail)
                                    .size(11.5)
                                    .color(Palette::INK_SUB),
                            )
                            .wrap(),
                        );
                    }
                });
        }
    });

    ui.add_space(if is_cursor { 8.0 } else { 10.0 });

    // 2. Client-specific Inline Configuration Panel (zero scrollbars, zero modals)
    if is_cursor {
        render_inline_cursor_guide(ctx, ui, model, clipboard_clear_secs_left, actions);
        ui.add_space(8.0);
        render_compact_cursor_key_strip(ui, model, actions);
    } else {
        render_inline_key_editor_card(ui, model, client, actions);
    }
}

fn render_compact_cursor_key_strip(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let card = model.client_card_view(Client::Cursor);
    let idx = client_index(Client::Cursor);
    let busy = model.busy;
    let signed_in = model.account.signed_in;
    let has_saved_key = card.key_mask.is_some();
    let has_input_or_err =
        !model.client_key_forms[idx].input.is_empty() || !model.client_key_forms[idx].error.is_empty();
    let expanded = !signed_in || model.manual_key_expanded[idx] || has_input_or_err;

    card_frame()
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            if signed_in {
                let arrow = if expanded { "▾" } else { "▸" };
                let toggle_text = if loc.is_en() {
                    format!("{arrow} Advanced: Enter API Key Manually")
                } else {
                    format!("{arrow} 高级：手动填写 API Key")
                };
                ui.horizontal(|ui| {
                    if quiet_button_colored(ui, &toggle_text, 12.0, Palette::SLATE_600).clicked() {
                        model.manual_key_expanded[idx] = !model.manual_key_expanded[idx];
                    }
                    if has_saved_key {
                        pill_chip(
                            ui,
                            loc.t("已保存 Key", "Key Saved"),
                            Palette::OK_BG,
                            Palette::OK_BORDER,
                            Palette::OK_INK,
                        );
                    }
                });
                if !expanded {
                    return;
                }
                ui.add_space(6.0);
            }

            let placeholder = if has_saved_key {
                loc.t(
                    "更换 Cursor API Key（留空沿用已保存 Key）",
                    "Replace Cursor API Key (leave blank to keep saved)",
                )
            } else {
                loc.t(
                    "手动粘贴 Cursor Gateway API Key (kvx_...)",
                    "Paste Cursor Gateway API Key (kvx_...)",
                )
            };

            let form = &mut model.client_key_forms[idx];
            let mut submitted_via_enter = false;
            let can_submit = card.can_apply && form.can_submit(busy, has_saved_key);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !signed_in {
                    ui.label(
                        RichText::new(loc.t("手动 Key", "Manual Key"))
                            .size(12.0)
                            .strong()
                            .color(Palette::INK),
                    );
                }

                let toggle_w = 50.0;
                let save_w = 66.0;
                let input_w = (ui.available_width() - toggle_w - save_w - 14.0).max(140.0);

                let resp = ui
                    .add_enabled_ui(card.can_apply, |ui| {
                        ui.add_sized(
                            vec2(input_w, 28.0),
                            TextEdit::singleline(&mut form.input)
                                .password(!form.reveal)
                                .hint_text(placeholder)
                                .margin(Margin::symmetric(8, 5)),
                        )
                    })
                    .inner;
                if resp.changed() {
                    form.error.clear();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && can_submit {
                    submitted_via_enter = true;
                }

                let eye_label = if form.reveal {
                    loc.t("隐藏", "Hide")
                } else {
                    loc.t("显示", "Show")
                };
                if ui
                    .add_enabled_ui(card.can_apply, |ui| {
                        secondary_button(ui, eye_label, Some(vec2(toggle_w, 28.0)), 11.5)
                    })
                    .inner
                    .clicked()
                {
                    form.reveal = !form.reveal;
                }

                let submitted_key = form.submitted_key();
                if ui
                    .add_enabled_ui(can_submit, |ui| {
                        primary_button(ui, card.submit_label, Some(vec2(save_w, 28.0)), 12.0)
                    })
                    .inner
                    .clicked()
                    || submitted_via_enter
                {
                    actions.push(UiAction::ApplyClientKey {
                        client: Client::Cursor,
                        key: submitted_key,
                    });
                }
            });

            if !model.client_key_forms[idx].error.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&model.client_key_forms[idx].error)
                        .size(11.5)
                        .color(Palette::ERR_INK),
                );
            }
        });
}

fn render_inline_key_editor_card(
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let card = model.client_card_view(client);
    let idx = client_index(client);
    let busy = model.busy;
    let signed_in = model.account.signed_in;
    let account_loading = model.account_loading;
    let sandbox = model.sandbox;
    let has_saved_key = card.key_mask.is_some();
    let info_automatic = model.client_state(client).automatic;
    let info_supports_restart = model.client_state(client).supports_restart;
    let has_input_or_err =
        !model.client_key_forms[idx].input.is_empty() || !model.client_key_forms[idx].error.is_empty();
    let expanded = !signed_in || model.manual_key_expanded[idx] || has_input_or_err;

    card_frame()
        .inner_margin(if signed_in && !expanded {
            Margin::symmetric(14, 10)
        } else {
            Margin::symmetric(16, 14)
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            if signed_in {
                let arrow = if expanded { "▾" } else { "▸" };
                let toggle_text = if loc.is_en() {
                    format!("{arrow} Advanced: Enter API Key Manually")
                } else {
                    format!("{arrow} 高级：手动填写 API Key")
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    if quiet_button_colored(ui, &toggle_text, 12.5, Palette::INK_SUB).clicked() {
                        model.manual_key_expanded[idx] = !model.manual_key_expanded[idx];
                    }
                    if has_saved_key {
                        pill_chip(
                            ui,
                            loc.t("已保存 Key", "Key Saved"),
                            Palette::OK_BG,
                            Palette::OK_BORDER,
                            Palette::OK_INK,
                        );
                    }
                });
                if !expanded {
                    return;
                }
                ui.add_space(6.0);
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(loc.t(
                            "高级：手动填写 API Key",
                            "Advanced: Enter API Key Manually",
                        ))
                        .size(14.5)
                        .strong()
                        .color(Palette::INK),
                    );
                    if has_saved_key {
                        pill_chip(
                            ui,
                            loc.t("已保存 Key", "Key Saved"),
                            Palette::OK_BG,
                            Palette::OK_BORDER,
                            Palette::OK_INK,
                        );
                    }
                });
            }

            ui.add_space(4.0);
            let subtitle = if !card.can_apply {
                if loc.is_en() {
                    format!(
                        "Install {} from Downloads before writing configuration.",
                        card.short_name
                    )
                } else {
                    format!("请先在「下载」安装 {} 后再写入配置。", card.short_name)
                }
            } else if info_automatic && info_supports_restart && !sandbox {
                loc.t(
                    "输入新 Key（或留空沿用已保存 Key），保存后自动写入并重启客户端。",
                    "Enter a new key (or leave blank to reuse saved key) to write config and restart.",
                )
                .to_owned()
            } else {
                loc.t(
                    "输入 Gateway API Key（或留空沿用已保存 Key）并写入本地配置。",
                    "Enter a Gateway API Key (or leave blank to reuse saved key) to write local config.",
                )
                .to_owned()
            };
            ui.add(Label::new(RichText::new(subtitle).size(12.0).color(Palette::INK_SUB)).wrap());

            ui.add_space(9.0);

            let placeholder = if has_saved_key {
                loc.t(
                    "留空使用已保存的 Key，或粘贴新 Key (kvx_...)",
                    "Leave blank to reuse saved key, or paste a new key (kvx_...)",
                )
            } else {
                loc.t(
                    "粘贴 Gateway API Key (例如 kvx_...)",
                    "Paste Gateway API Key (e.g. kvx_...)",
                )
            };

            let form = &mut model.client_key_forms[idx];
            let mut submitted_via_enter = false;
            let toggle_w = 56.0;
            let input_w = (ui.available_width() - toggle_w - 8.0).max(160.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let resp = ui
                    .add_enabled_ui(card.can_apply, |ui| {
                        ui.add_sized(
                            vec2(input_w, 34.0),
                            TextEdit::singleline(&mut form.input)
                                .password(!form.reveal)
                                .hint_text(placeholder)
                                .margin(Margin::symmetric(10, 7)),
                        )
                    })
                    .inner;
                if resp.changed() {
                    form.error.clear();
                }
                if resp.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && card.can_apply
                    && form.can_submit(busy, has_saved_key)
                {
                    submitted_via_enter = true;
                }

                let eye_label = if form.reveal {
                    loc.t("隐藏", "Hide")
                } else {
                    loc.t("显示", "Show")
                };
                if ui
                    .add_enabled_ui(card.can_apply, |ui| {
                        secondary_button(ui, eye_label, Some(vec2(toggle_w, 34.0)), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    form.reveal = !form.reveal;
                }
            });

            if !form.error.is_empty() {
                ui.add_space(7.0);
                Frame::new()
                    .fill(Palette::ERR_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(&form.error).size(12.0).color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                    });
            }

            let can_submit = card.can_apply && form.can_submit(busy, has_saved_key);
            let submitted_key = form.submitted_key();

            ui.add_space(9.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(can_submit, |ui| {
                        primary_button(ui, card.submit_label, Some(vec2(0.0, 31.0)), 12.5)
                    })
                    .inner
                    .clicked()
                    || submitted_via_enter
                {
                    actions.push(UiAction::ApplyClientKey {
                        client,
                        key: submitted_key,
                    });
                }

                if !model.client_key_forms[idx].input.is_empty()
                    && ui
                        .add_enabled_ui(!busy, |ui| {
                            quiet_button(ui, loc.t("清空", "Clear"), 12.0)
                        })
                        .inner
                        .clicked()
                {
                    model.client_key_forms[idx].clear_secret();
                    model.client_key_forms[idx].error.clear();
                }
            });

            ui.add_space(9.0);
            horizontal_divider(ui);
            ui.add_space(7.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                let prompt_enabled = !busy && !account_loading;
                if signed_in {
                    ui.label(
                        RichText::new(loc.t("已登录账号", "Signed in"))
                            .size(12.0)
                            .color(Palette::MUTED),
                    );
                    if ui
                        .add_enabled_ui(prompt_enabled && card.can_auto_apply, |ui| {
                            link_button(
                                ui,
                                loc.t("一键自动配置", "One-Click Auto Setup"),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::AutoApply(Some(client)));
                    }
                } else {
                    ui.label(
                        RichText::new(loc.t("没有 Key？", "No API key?"))
                            .size(12.0)
                            .color(Palette::MUTED),
                    );
                    if ui
                        .add_enabled_ui(prompt_enabled, |ui| {
                            link_button(
                                ui,
                                loc.t("登录账号自动获取 →", "Sign in to provision →"),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenAccountView {
                            panel: AccountPanel::Register,
                            from_welcome: false,
                            post_login_route: Some(WorkspaceRoute::Clients),
                        });
                    }
                }
            });

            let fresh_pc_tip = match client {
                Client::Codex => Some(loc.t(
                    "提示：若 Codex Desktop 提示登录 ChatGPT，可直接使用 Codex CLI，无需 OpenAI 账号。",
                    "Tip: If Codex Desktop prompts ChatGPT sign-in, Codex CLI works directly with no OpenAI account.",
                )),
                Client::Claude => Some(loc.t(
                    "提示：macOS 版 Claude Desktop 需先开启「开发者模式」再导入第三方配置。",
                    "Tip: macOS Claude Desktop requires enabling Developer Mode before importing third-party config.",
                )),
                _ => None,
            };
            if let Some(tip) = fresh_pc_tip {
                ui.add_space(6.0);
                ui.add(
                    Label::new(RichText::new(tip).size(11.0).color(Palette::MUTED)).truncate(),
                )
                .on_hover_text(tip);
            }
        });
}

fn render_inline_cursor_guide(
    ctx: &egui::Context,
    ui: &mut Ui,
    model: &mut AppModel,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let busy = model.busy;
    let cursor_installed = model.client_state(Client::Cursor).installed;
    let cursor_has_key = model.client_state(Client::Cursor).key_mask.is_some();
    let cursor_key_mask = model.client_state(Client::Cursor).key_mask.clone();

    card_frame()
        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(7.0, 3.0);
                ui.label(
                    RichText::new(loc.t("Cursor 4 步配置引导", "Cursor 4-Step Setup Guide"))
                        .size(14.5)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    loc.t("安全不改本地文件", "Safe · Read-Only"),
                    Palette::OK_BG,
                    Palette::OK_BORDER,
                    Palette::OK_INK,
                );
                if let Some(secs) = clipboard_clear_secs_left {
                    let msg = if loc.is_en() {
                        format!("Clipboard clears in {secs}s")
                    } else {
                        format!("{secs}s 后清空剪贴板")
                    };
                    pill_chip(
                        ui,
                        &msg,
                        Palette::ACCENT_SOFT,
                        Palette::ACCENT_BORDER,
                        Palette::ACCENT_INK,
                    );
                }
            });

            ui.add_space(7.0);

            // 2-Column Row: Step 1 (Base URL) | Step 2 (API Key)
            let gap = 10.0;
            let col_w = ((ui.available_width() - gap) / 2.0).floor().max(180.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Col 1: Step 1 Base URL
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(col_w);
                        step_header(
                            ui,
                            "1",
                            loc.t("Base URL", "Base URL"),
                            Some(loc.t("含 /v1", "/v1 required")),
                        );
                        ui.add_space(4.0);
                        let base_url = model.cursor_setup.guide.base_url.clone();
                        if copyable_value_box(
                            ui,
                            &base_url,
                            loc.t("复制", "Copy"),
                            model.cursor_setup.copied_field == Some("base_url"),
                            !busy,
                            loc,
                        ) {
                            ctx.copy_text(base_url);
                            model.cursor_setup.copied_field = Some("base_url");
                        }
                    },
                );

                // Col 2: Step 2 Gateway API Key
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(col_w);
                        step_header(
                            ui,
                            "2",
                            loc.t("Gateway API Key", "Gateway API Key"),
                            Some(loc.t("60s 自动清空", "60s auto-clear")),
                        );
                        ui.add_space(4.0);
                        let display_key = cursor_key_mask
                            .as_deref()
                            .map(|m| format!("kvx_{m}"))
                            .unwrap_or_else(|| {
                                if model.cursor_setup.raw_key.is_some() {
                                    "kvx_••••••••••••".to_owned()
                                } else if cursor_has_key {
                                    loc.t("正在读取凭据…", "Loading key…").to_owned()
                                } else {
                                    loc.t("尚未保存 Key", "No key saved yet").to_owned()
                                }
                            });
                        let can_copy_key = !busy && model.cursor_setup.raw_key.is_some();
                        let key_copied = model.cursor_setup.copied_field == Some("api_key");
                        if copyable_value_box(
                            ui,
                            &display_key,
                            loc.t("复制", "Copy"),
                            key_copied,
                            can_copy_key,
                            loc,
                        ) && let Some(secret) = model.cursor_setup.raw_key.clone()
                        {
                            model.cursor_setup.copied_field = Some("api_key");
                            actions.push(UiAction::CopySecretWithAutoClear { text: secret });
                        }
                    },
                );
            });

            ui.add_space(7.0);

            // Step 3: Recommended Model + Quick Virtual Model Buttons inline
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                step_header(
                    ui,
                    "3",
                    loc.t(
                        "添加模型（+ Add Model → korvexor/auto）",
                        "Add Model (+ Add Model → korvexor/auto)",
                    ),
                    None,
                );
                if !model.cursor_setup.guide.virtual_models.is_empty() {
                    ui.label(
                        RichText::new(loc.t("常用：", "Also:"))
                            .size(11.0)
                            .color(Palette::MUTED),
                    );
                    for vm in model.cursor_setup.guide.virtual_models.clone() {
                        if quiet_button_colored(ui, &vm, 11.0, Palette::ACCENT_INK).clicked() {
                            ctx.copy_text(vm.clone());
                            model.cursor_setup.copied_field = Some("virtual_model");
                            let toast = if loc.is_en() {
                                format!("Copied model name: {vm}")
                            } else {
                                format!("已复制模型名：{vm}")
                            };
                            actions.push(UiAction::CopyText {
                                text: vm.clone(),
                                toast: Some(toast),
                            });
                        }
                    }
                }
            });
            ui.add_space(4.0);
            let rec_model = model.cursor_setup.guide.recommended_model.clone();
            if copyable_value_box(
                ui,
                &rec_model,
                loc.t("复制", "Copy"),
                model.cursor_setup.copied_field == Some("model"),
                !busy,
                loc,
            ) {
                ctx.copy_text(rec_model);
                model.cursor_setup.copied_field = Some("model");
            }

            ui.add_space(7.0);

            // Step 4: Compact Checklist
            step_header(
                ui,
                "4",
                loc.t(
                    "在 Cursor Settings → Models 开启并验证",
                    "Enable & Verify in Cursor Settings → Models",
                ),
                None,
            );
            ui.add_space(4.0);
            let checklist = cursor_setup_checklist(loc);
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for step in checklist {
                        ui.add(
                            Label::new(RichText::new(step).size(11.5).color(Palette::INK_SUB))
                                .wrap(),
                        );
                    }
                });

            if !model.cursor_setup.error.is_empty() {
                ui.add_space(5.0);
                Frame::new()
                    .fill(Palette::ERR_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(&model.cursor_setup.error)
                                    .size(11.5)
                                    .color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                    });
            }

            ui.add_space(8.0);
            horizontal_divider(ui);
            ui.add_space(7.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                if ui
                    .add_enabled_ui(!busy && cursor_has_key, |ui| {
                        primary_button(
                            ui,
                            loc.t("已完成", "Done"),
                            Some(vec2(0.0, 28.0)),
                            12.0,
                        )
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
                if ui
                    .add_enabled_ui(!busy && cursor_has_key, |ui| {
                        accent_soft_button(
                            ui,
                            loc.t("测试", "Test"),
                            Some(vec2(0.0, 28.0)),
                            12.0,
                        )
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
                if ui
                    .add_enabled_ui(!busy && cursor_installed, |ui| {
                        secondary_button(
                            ui,
                            loc.t("启动", "Launch"),
                            Some(vec2(0.0, 28.0)),
                            12.0,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::LaunchClient(Client::Cursor));
                }
            });
        });
}

fn render_smart_top_banner(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let loc = model.locale;
    let s = &model.account;
    let enabled = !model.busy && !model.account_loading;
    let has_unconfigured_installed = Client::PRIMARY_CODING.iter().any(|&c| {
        let st = model.client_state(c);
        st.installed && !st.configured
    });

    if !s.signed_in {
        Frame::new()
            .fill(Palette::ACCENT_SOFT)
            .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER_STRONG))
            .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 30.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(
                                    ui,
                                    loc.t("立即登录", "Sign In Now"),
                                    Some(vec2(0.0, 30.0)),
                                    12.5,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenAccountView {
                                panel: AccountPanel::Login,
                                from_welcome: false,
                                post_login_route: Some(WorkspaceRoute::Clients),
                            });
                        }
                        let left_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 26.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                status_dot(ui, Palette::ACCENT, 4.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(loc.t(
                                            "尚未登录 · 登录后可一键配置全部工具并查看用量",
                                            "Not signed in · Sign in for one-click setup across all tools and usage stats",
                                        ))
                                        .size(12.5)
                                        .strong()
                                        .color(Palette::ACCENT_INK),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                    },
                );
            });
        return;
    }

    if model.quota_needs_attention() {
        Frame::new()
            .fill(Palette::WARN_BG)
            .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
            .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
            .inner_margin(Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 34.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(
                                    ui,
                                    loc.t("前往账号激活", "Activate in Account"),
                                    Some(vec2(0.0, 28.0)),
                                    12.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenAccountView {
                                panel: AccountPanel::Profile,
                                from_welcome: false,
                                post_login_route: None,
                            });
                        }
                        ui.add_space(6.0);
                        let copy_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(copy_w, 34.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let exhausted = s.trial_exhausted
                                    || (s.trial_provisioned && s.trial_remaining_tokens == 0);
                                let (title, subtitle) = if exhausted {
                                    (
                                        loc.t(
                                            "平台额度已用完或套餐已到期",
                                            "Platform Quota Exhausted or Plan Expired",
                                        ),
                                        loc.t(
                                            "前往「账号」兑换体验卡 / 月卡激活码，或绑定自有模型 Key 立即恢复调用。",
                                            "Redeem a 7-Day Pass / monthly code in Account or bind your own model key to resume.",
                                        ),
                                    )
                                } else {
                                    (
                                        loc.t("待激活 · 暂无可用额度", "Inactive · No Active Quota"),
                                        loc.t(
                                            "前往「账号」兑换 7天体验卡 / 月卡激活码，或绑定自有模型 Key 开始使用。",
                                            "Redeem a 7-Day Pass / monthly code in Account or bind your own model key to get started.",
                                        ),
                                    )
                                };
                                ui.add(
                                    Label::new(
                                        RichText::new(title)
                                            .size(13.0)
                                            .strong()
                                            .color(Palette::WARN_INK),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(subtitle)
                                            .size(11.5)
                                            .color(Palette::WARN_SUB),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                    },
                );
            });
        return;
    }

    let (title, sub) = if !s.degraded && s.workspace_mode == "trial" {
        let tier = resolve_account_plan_label(s, loc);
        let title = if loc.is_en() {
            format!(
                "{tier} · {} / {} Tokens left",
                format_number(s.trial_remaining_tokens),
                format_number(s.trial_total_tokens)
            )
        } else {
            format!(
                "{tier} · 剩余 {} / {} Token",
                format_number(s.trial_remaining_tokens),
                format_number(s.trial_total_tokens)
            )
        };
        let sub = if s.requests_30d > 0 && s.saved_tokens_30d > 0 {
            if loc.is_en() {
                format!(
                    "30d: {} reqs · {}% saved ({} tokens)",
                    format_number(s.requests_30d),
                    format_percent(s.saved_pct_30d),
                    format_number(s.saved_tokens_30d)
                )
            } else {
                format!(
                    "近 30 天 {} 次调用 · 已省 {}%（{} Token）",
                    format_number(s.requests_30d),
                    format_percent(s.saved_pct_30d),
                    format_number(s.saved_tokens_30d)
                )
            }
        } else {
            loc.t(
                "所有已安装编码工具可一键自动配置并开始使用",
                "Configure all installed coding tools in one click",
            )
            .into()
        };
        (title, sub)
    } else if s.degraded {
        let who = s
            .email
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(loc.t("离线就绪", "Offline Ready"));
        let title = if loc.is_en() {
            format!("Offline Ready · {who}")
        } else {
            format!("离线就绪 · {who}")
        };
        (
            title,
            loc.t(
                "离线就绪，支持一键配置本机客户端",
                "Offline ready · One-click client setup available",
            )
            .into(),
        )
    } else {
        let tier = resolve_account_plan_label(s, loc);
        let workspace = s
            .tenant_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .or(s.email.as_deref())
            .unwrap_or(loc.t("默认工作区", "Default Workspace"));
        let title = format!("{tier} · {workspace}");
        let sub = if s.requests_30d > 0 {
            if loc.is_en() {
                format!(
                    "30d: {} reqs · {} tokens saved ({}%)",
                    format_number(s.requests_30d),
                    format_number(s.saved_tokens_30d),
                    format_percent(s.saved_pct_30d)
                )
            } else {
                format!(
                    "近 30 天 {} 次调用 · 已省 {} Token（{}%）",
                    format_number(s.requests_30d),
                    format_number(s.saved_tokens_30d),
                    format_percent(s.saved_pct_30d)
                )
            }
        } else {
            loc.t(
                "工作区已就绪 · 选择左侧客户端即可查看状态或一键配置",
                "Workspace ready · Select a client on the left to inspect or configure",
            )
            .into()
        };
        (title, sub)
    };

    let (bg, border) = if has_unconfigured_installed {
        (Palette::ACCENT_SOFT, Palette::ACCENT_BORDER)
    } else {
        (Palette::CARD, Palette::BORDER)
    };

    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 34.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if has_unconfigured_installed
                        && ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(
                                    ui,
                                    loc.t("一键配置", "Configure All"),
                                    Some(vec2(0.0, 28.0)),
                                    12.0,
                                )
                            })
                            .inner
                            .clicked()
                    {
                        actions.push(UiAction::AutoApply(None));
                    }
                    ui.add_space(6.0);
                    let copy_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(copy_w, 34.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(
                                Label::new(
                                    RichText::new(&title)
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&title);
                            ui.add(
                                Label::new(
                                    RichText::new(&sub).size(11.5).color(Palette::SLATE_600),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&sub);
                        },
                    );
                },
            );
        });
}
