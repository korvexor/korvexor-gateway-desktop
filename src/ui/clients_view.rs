use crate::desktop::Client;
use crate::ui::components::{
    accent_soft_button, card_frame, copyable_value_box, horizontal_divider, inline_confirm_strip,
    link_button, pill_chip, primary_button, quiet_button, quiet_button_colored, secondary_button,
    status_badge, status_dot, step_header,
};
use crate::ui::model::{
    AccountPanel, AppModel, BadgeTone, ClientOperation, InlineConfirm, WorkspaceRoute,
    client_index, format_number, format_percent, format_tier,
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
    ui.add_space(12.0);

    let visible = model.visible_clients();
    if !visible.contains(&model.selected_client) {
        model.select_client(Client::Codex);
    }

    let total_w = ui.available_width();
    let total_h = ui.available_height().max(260.0);
    let list_w = 236.0_f32.min((total_w * 0.34).max(200.0));
    let gap = 12.0;
    let detail_w = (total_w - list_w - gap).max(340.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left Master Pane: Client List
        ui.allocate_ui_with_layout(
            vec2(list_w, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(list_w);
                ui.set_min_height(total_h);
                render_client_master_list(ui, model, &visible, actions);
            },
        );

        // Right Detail Pane: Full-Height Scrollable Client Configuration Workspace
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
                        ui.add_space(8.0);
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
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("客户端")
                .size(13.5)
                .strong()
                .color(Palette::INK),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled_ui(!model.busy, |ui| quiet_button(ui, "扫描", 11.5))
                .inner
                .clicked()
            {
                actions.push(UiAction::RefreshStatus);
            }
        });
    });
    ui.add_space(6.0);

    ScrollArea::vertical()
        .id_salt("client_master_list_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
                    .inner_margin(Margin::symmetric(11, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let dot_color = match card.badge_tone {
                                BadgeTone::Connected => Palette::OK_DOT,
                                BadgeTone::Attention => Palette::WARN_DOT,
                                BadgeTone::Neutral => Palette::BORDER_HOVER,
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
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let ver_label = if let Some(ver) = &card.version {
                                if ver.starts_with('v') {
                                    ver.clone()
                                } else {
                                    format!("v{ver}")
                                }
                            } else if card.installed {
                                "已安装".to_owned()
                            } else {
                                "未安装".to_owned()
                            };
                            ui.label(RichText::new(ver_label).size(11.0).color(Palette::MUTED));
                            ui.label(RichText::new("·").size(11.0).color(Palette::BORDER_HOVER));
                            ui.label(
                                RichText::new(card.protocol_label)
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
                            pos2(r.left() + 2.0, r.top() + 8.0),
                            vec2(3.0, r.height() - 16.0),
                        ),
                        CornerRadius::same(2),
                        Palette::ACCENT,
                    );
                }
                if click_resp.clicked() {
                    actions.push(UiAction::SelectClient(client));
                }
                ui.add_space(7.0);
            }

            if !model.should_show_claude_desktop_card() {
                ui.add_space(4.0);
                if quiet_button_colored(ui, "+ 显示 Claude Desktop", 11.5, Palette::MUTED).clicked()
                {
                    actions.push(UiAction::ToggleShowClaudeDesktop(true));
                }
            }
        });
}

fn render_client_detail_pane(
    ctx: &egui::Context,
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    let card = model.client_card_view(client);
    let state_restart_pending = model.client_state(client).restart_state == "pending";
    let state_desktop_app_installed = model.client_state(client).desktop_app_installed;
    let state_automatic = model.client_state(client).automatic;
    let state_supports_restart = model.client_state(client).supports_restart;
    let state_config_state = model.client_state(client).configuration_state;
    let state_profile_path = model.client_state(client).profile_path.clone();
    let has_key_mask = card.key_mask.is_some();

    // 1. Overview & Action Card
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Title + Version + Status Badge
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(7.0, 4.0);
            ui.label(
                RichText::new(card.display_name)
                    .size(17.0)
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
                "已安装".to_owned()
            } else {
                "未检测到安装".to_owned()
            };
            ui.label(RichText::new(ver_label).size(12.0).color(Palette::MUTED));
            status_badge(ui, card.badge_text, card.badge_tone);
        });

        ui.add_space(8.0);

        // Metadata Pills
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            pill_chip(
                ui,
                card.protocol_label,
                Palette::SURFACE_2,
                Palette::BORDER,
                Palette::SLATE_600,
            );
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
                .on_hover_text("Korvexor 智能自动路由");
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

        // Config path or install command strip
        if let Some(path) = &card.config_path {
            ui.add_space(10.0);
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 24.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if ui
                                .add_enabled_ui(!model.busy, |ui| {
                                    quiet_button_colored(ui, "打开目录", 11.5, Palette::ACCENT_INK)
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenConfigDir(client));
                            }
                            if quiet_button(ui, "复制", 11.5).clicked() {
                                actions.push(UiAction::CopyText {
                                    text: path.clone(),
                                    toast: Some(format!("已复制配置路径：{path}")),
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
            ui.add_space(10.0);
            if copyable_value_box(ui, hint, "复制", false, true) {
                actions.push(UiAction::CopyText {
                    text: hint.to_owned(),
                    toast: Some(format!("已复制安装命令：{hint}")),
                });
            }
        }

        ui.add_space(12.0);

        // Wrapped Primary Action Bar
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

            if card.can_auto_apply {
                let auto_label = if card.configured || has_key_mask {
                    "重新配置"
                } else {
                    "配置"
                };
                if primary_button(ui, auto_label, Some(vec2(0.0, 32.0)), 12.5)
                    .on_hover_text("使用当前登录账号自动签发专属 Key 并完成配置")
                    .clicked()
                {
                    actions.push(UiAction::AutoApply(Some(client)));
                }
            } else if !card.installed {
                if ui
                    .add_enabled_ui(!model.busy, |ui| {
                        primary_button(ui, "下载", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::Navigate(WorkspaceRoute::Installers));
                }
                if ui
                    .add_enabled_ui(card.can_official_download, |ui| {
                        secondary_button(ui, "官方下载", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenOfficialDownload(client));
                }
            }

            if ui
                .add_enabled_ui(card.can_test_inference, |ui| {
                    secondary_button(ui, "测试", Some(vec2(0.0, 32.0)), 12.5)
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
                if accent_soft_button(ui, "重启", Some(vec2(0.0, 32.0)), 12.5).clicked() {
                    actions.push(UiAction::OperateClient {
                        client,
                        operation: ClientOperation::Restart,
                        confirm: !model.sandbox,
                    });
                }
            } else if card.installed {
                let tip = if state_desktop_app_installed {
                    format!("启动 {}", card.short_name)
                } else {
                    format!("打开 {} 终端或应用", card.short_name)
                };
                if ui
                    .add_enabled_ui(!model.busy, |ui| {
                        secondary_button(ui, "启动", Some(vec2(0.0, 32.0)), 12.5)
                            .on_hover_text(tip)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::LaunchClient(client));
                }
            }

            if card.can_restore
                && secondary_button(ui, "恢复", Some(vec2(0.0, 32.0)), 12.5)
                    .on_hover_text("还原此客户端的原始配置")
                    .clicked()
            {
                actions.push(UiAction::OperateClient {
                    client,
                    operation: ClientOperation::Restore,
                    confirm: !model.sandbox && state_automatic && state_supports_restart,
                });
            }

            if card.installed && card.supports_relay_installer {
                if quiet_button_colored(ui, "安装包 →", 12.0, Palette::ACCENT_INK).clicked() {
                    actions.push(UiAction::Navigate(WorkspaceRoute::Installers));
                }
            }
        });

        // Inline 2-step confirmation strip for Restart / Restore (replaces confirm modal!)
        match &model.pending_confirm {
            Some(InlineConfirm::Restart(target)) if *target == client => {
                ui.add_space(10.0);
                let (confirmed, cancelled) = inline_confirm_strip(
                    ui,
                    &format!("确认重启 {}？", card.short_name),
                    &format!("请先保存 {} 中尚未提交的工作。", card.short_name),
                    "确认重启",
                    !model.busy,
                );
                if confirmed {
                    actions.push(UiAction::ExecuteConfirm(InlineConfirm::Restart(client)));
                } else if cancelled {
                    actions.push(UiAction::CancelConfirm);
                }
            }
            Some(InlineConfirm::Restore(target)) if *target == client => {
                ui.add_space(10.0);
                let (confirmed, cancelled) = inline_confirm_strip(
                    ui,
                    &format!("确认恢复 {} 的原始配置？", card.short_name),
                    &format!("恢复后将还原原配置并重启 {}，请先保存当前工作。", card.short_name),
                    "确认恢复",
                    !model.busy,
                );
                if confirmed {
                    actions.push(UiAction::ExecuteConfirm(InlineConfirm::Restore(client)));
                } else if cancelled {
                    actions.push(UiAction::CancelConfirm);
                }
            }
            _ => {}
        }

        // Inline Claude Desktop 3P Import / Restore Guidance Callout (replaces ClientStatusDialog!)
        if matches!(client, Client::Claude) && state_config_state == "import_pending" {
            ui.add_space(12.0);
            Frame::new()
                .fill(Palette::ACCENT_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("待完成：导入 Claude Desktop 配置文件")
                            .size(13.0)
                            .strong()
                            .color(Palette::ACCENT_INK),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "请在 Claude Desktop 的第三方推理（3P）设置中导入下方生成的 JSON 文件，然后重启应用并点击确认。",
                            )
                            .size(12.0)
                            .color(Palette::INK_SUB),
                        )
                        .wrap(),
                    );
                    if let Some(path) = &state_profile_path {
                        ui.add_space(6.0);
                        if copyable_value_box(
                            ui,
                            path,
                            "复制",
                            model.claude_path_copied,
                            !model.busy,
                        ) {
                            ctx.copy_text(path.clone());
                            model.claude_path_copied = true;
                        }
                    }
                    ui.add_space(8.0);
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            primary_button(ui, "已完成", Some(vec2(0.0, 30.0)), 12.5)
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
            ui.add_space(12.0);
            Frame::new()
                .fill(Palette::WARN_BG)
                .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("待确认：切回原始配置")
                            .size(13.0)
                            .strong()
                            .color(Palette::WARN_INK),
                    );
                    ui.add_space(4.0);
                    let detail = if matches!(client, Client::Cursor) {
                        "请先在 Cursor Settings → Models 关闭 Override OpenAI Base URL，再点击确认以清理本机保存的 Key。"
                    } else {
                        "请先在 Claude Desktop 切回官方配置并重启应用，再点击确认以完成清理。"
                    };
                    ui.add(
                        Label::new(RichText::new(detail).size(12.0).color(Palette::WARN_SUB))
                            .wrap(),
                    );
                    ui.add_space(8.0);
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            primary_button(ui, "确认恢复", Some(vec2(0.0, 30.0)), 12.5)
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
        {
            ui.add_space(10.0);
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
                .inner_margin(Margin::symmetric(11, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&note.label)
                            .size(12.5)
                            .strong()
                            .color(title_fg),
                    );
                    if !note.detail.trim().is_empty() {
                        ui.add_space(3.0);
                        ui.add(
                            Label::new(
                                RichText::new(&note.detail)
                                    .size(12.0)
                                    .color(Palette::INK_SUB),
                            )
                            .wrap(),
                        );
                    }
                });
        }
    });

    ui.add_space(12.0);

    // 2. Client-specific Inline Configuration Panel (NO MODALS!)
    if matches!(client, Client::Cursor) {
        render_inline_cursor_guide(ctx, ui, model, clipboard_clear_secs_left, actions);
        ui.add_space(12.0);
        render_inline_key_editor_card(ui, model, client, actions);
    } else {
        render_inline_key_editor_card(ui, model, client, actions);
    }
}

fn render_inline_key_editor_card(
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let card = model.client_card_view(client);
    let idx = client_index(client);
    let busy = model.busy;
    let signed_in = model.account.signed_in;
    let account_loading = model.account_loading;
    let sandbox = model.sandbox;
    let has_saved_key = card.key_mask.is_some();
    let info_automatic = model.client_state(client).automatic;
    let info_supports_restart = model.client_state(client).supports_restart;

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        ui.horizontal_wrapped(|ui| {
            let heading = if matches!(client, Client::Cursor) {
                "手动设置 / 更换 Cursor Gateway API Key"
            } else if has_saved_key {
                "修改 Gateway API Key 与配置"
            } else {
                "手动配置 Gateway API Key"
            };
            ui.label(
                RichText::new(heading)
                    .size(14.5)
                    .strong()
                    .color(Palette::INK),
            );
            if has_saved_key {
                pill_chip(
                    ui,
                    "已保存 Key",
                    Palette::OK_BG,
                    Palette::OK_BORDER,
                    Palette::OK_INK,
                );
            }
        });

        ui.add_space(4.0);
        let subtitle = if !card.can_apply {
            format!("请先在「下载」安装 {} 后再写入配置。", card.short_name)
        } else if info_automatic && info_supports_restart && !sandbox {
            "输入新 Key（或留空沿用已保存 Key），保存后自动写入并重启客户端。".to_owned()
        } else if matches!(client, Client::Cursor) {
            "保存后可直接在上方的 4 步引导中复制，不修改 Cursor 本地文件。".to_owned()
        } else {
            "输入 Gateway API Key（或留空沿用已保存 Key）并写入本地配置。".to_owned()
        };
        ui.add(Label::new(RichText::new(subtitle).size(12.0).color(Palette::INK_SUB)).wrap());

        ui.add_space(10.0);

        let placeholder = if has_saved_key {
            "留空使用已保存的 Key，或粘贴新 Key (kvx_...)"
        } else {
            "粘贴 Gateway API Key (例如 kvx_...)"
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

            let eye_label = if form.reveal { "隐藏" } else { "显示" };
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
            ui.add_space(8.0);
            Frame::new()
                .fill(Palette::ERR_BG)
                .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(RichText::new(&form.error).size(12.0).color(Palette::ERR_INK))
                            .wrap(),
                    );
                });
        }

        let can_submit = card.can_apply && form.can_submit(busy, has_saved_key);
        let submitted_key = form.submitted_key();

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if ui
                .add_enabled_ui(can_submit, |ui| {
                    primary_button(ui, card.submit_label, Some(vec2(0.0, 32.0)), 12.5)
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
                    .add_enabled_ui(!busy, |ui| quiet_button(ui, "清空", 12.0))
                    .inner
                    .clicked()
            {
                model.client_key_forms[idx].clear_secret();
                model.client_key_forms[idx].error.clear();
            }
        });

        ui.add_space(10.0);
        horizontal_divider(ui);
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            let prompt_enabled = !busy && !account_loading;
            if signed_in {
                ui.label(
                    RichText::new("已登录账号")
                        .size(12.0)
                        .color(Palette::MUTED),
                );
                if ui
                    .add_enabled_ui(prompt_enabled && card.can_auto_apply, |ui| {
                        link_button(ui, "自动签发并应用", 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::AutoApply(Some(client)));
                }
            } else {
                ui.label(
                    RichText::new("没有 Key？")
                        .size(12.0)
                        .color(Palette::MUTED),
                );
                if ui
                    .add_enabled_ui(prompt_enabled, |ui| {
                        link_button(ui, "登录账号自动获取 →", 12.0)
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
    });
}

fn render_inline_cursor_guide(
    ctx: &egui::Context,
    ui: &mut Ui,
    model: &mut AppModel,
    clipboard_clear_secs_left: Option<u64>,
    actions: &mut Vec<UiAction>,
) {
    let busy = model.busy;
    let cursor_installed = model.client_state(Client::Cursor).installed;
    let cursor_has_key = model.client_state(Client::Cursor).key_mask.is_some();
    let cursor_key_mask = model.client_state(Client::Cursor).key_mask.clone();

    card_frame()
        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(
                    RichText::new("Cursor 4 步配置引导")
                        .size(15.0)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    "安全不改本地文件",
                    Palette::OK_BG,
                    Palette::OK_BORDER,
                    Palette::OK_INK,
                );
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new("按下面 4 步依次粘贴到 Cursor Settings → Models 即可完成接入。")
                        .size(12.0)
                        .color(Palette::MUTED),
                )
                .wrap(),
            );

            ui.add_space(12.0);

            // Step 1: Base URL
            step_header(ui, "1", "复制 Base URL", Some("必须以 /v1 结尾"));
            ui.add_space(5.0);
            let base_url = model.cursor_setup.guide.base_url.clone();
            if copyable_value_box(
                ui,
                &base_url,
                "复制",
                model.cursor_setup.copied_field == Some("base_url"),
                !busy,
            ) {
                ctx.copy_text(base_url);
                model.cursor_setup.copied_field = Some("base_url");
            }

            ui.add_space(12.0);

            // Step 2: Gateway API Key
            step_header(
                ui,
                "2",
                "复制 Gateway API Key",
                Some("复制后 60 秒自动清空剪贴板"),
            );
            ui.add_space(5.0);
            let display_key = cursor_key_mask
                .as_deref()
                .map(|m| format!("kvx_{m}"))
                .unwrap_or_else(|| {
                    if model.cursor_setup.raw_key.is_some() {
                        "kvx_••••••••••••".to_owned()
                    } else if cursor_has_key {
                        "正在从系统安全凭据库读取…".to_owned()
                    } else {
                        "尚未保存 Key（请点上方一键配置或在下方保存）".to_owned()
                    }
                });
            let can_copy_key = !busy && model.cursor_setup.raw_key.is_some();
            let key_copied = model.cursor_setup.copied_field == Some("api_key");
            if copyable_value_box(ui, &display_key, "复制", key_copied, can_copy_key)
                && let Some(secret) = model.cursor_setup.raw_key.clone()
            {
                model.cursor_setup.copied_field = Some("api_key");
                actions.push(UiAction::CopySecretWithAutoClear { text: secret });
            }
            if let Some(secs) = clipboard_clear_secs_left {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("API Key 已复制，{secs} 秒后自动清空剪贴板"))
                        .size(11.5)
                        .color(Palette::ACCENT_INK),
                );
            }

            ui.add_space(12.0);

            // Step 3: Recommended Model
            step_header(
                ui,
                "3",
                "在 Cursor 中添加模型（+ Add Model → korvexor/auto）",
                None,
            );
            ui.add_space(5.0);
            let rec_model = model.cursor_setup.guide.recommended_model.clone();
            if copyable_value_box(
                ui,
                &rec_model,
                "复制",
                model.cursor_setup.copied_field == Some("model"),
                !busy,
            ) {
                ctx.copy_text(rec_model);
                model.cursor_setup.copied_field = Some("model");
            }
            if !model.cursor_setup.guide.virtual_models.is_empty() {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new("常用模型名（点按复制）：")
                            .size(11.5)
                            .color(Palette::MUTED),
                    );
                    for vm in model.cursor_setup.guide.virtual_models.clone() {
                        if quiet_button_colored(ui, &vm, 11.5, Palette::ACCENT_INK).clicked() {
                            ctx.copy_text(vm.clone());
                            model.cursor_setup.copied_field = Some("virtual_model");
                            actions.push(UiAction::CopyText {
                                text: vm.clone(),
                                toast: Some(format!("已复制模型名：{vm}")),
                            });
                        }
                    }
                });
            }

            ui.add_space(12.0);

            // Step 4: Checklist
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
                    for step in &model.cursor_setup.guide.checklist {
                        ui.add(
                            Label::new(RichText::new(*step).size(12.0).color(Palette::INK_SUB))
                                .wrap(),
                        );
                    }
                });

            if !model.cursor_setup.error.is_empty() {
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
                                RichText::new(&model.cursor_setup.error)
                                    .size(12.0)
                                    .color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                    });
            }

            ui.add_space(12.0);
            horizontal_divider(ui);
            ui.add_space(10.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!busy && cursor_has_key, |ui| {
                        primary_button(ui, "已完成", Some(vec2(0.0, 32.0)), 12.5)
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
                        accent_soft_button(ui, "测试", Some(vec2(0.0, 32.0)), 12.5)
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
                        secondary_button(ui, "启动", Some(vec2(0.0, 32.0)), 12.5)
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
    let s = &model.account;
    let enabled = !model.busy && !model.account_loading;
    let has_unconfigured_installed = Client::PRIMARY_CODING.iter().any(|&c| {
        let st = model.client_state(c);
        st.installed && !st.configured
    });

    if !s.signed_in {
        Frame::new()
            .fill(Palette::CARD)
            .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
            .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
            .inner_margin(Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(ui, "登录账号", Some(vec2(0.0, 28.0)), 12.0)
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
                            vec2(left_w, 24.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "手动 Key 模式 · 登录账号解锁一键配置、CDK 兑换与省量统计",
                                        )
                                        .size(12.5)
                                        .color(Palette::INK_SUB),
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
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 36.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add_enabled_ui(enabled, |ui| quiet_button(ui, "刷新", 12.0))
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::RefreshAccount(false));
                        }
                        if ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(
                                    ui,
                                    "前往套餐",
                                    Some(vec2(0.0, 28.0)),
                                    12.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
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
                                        "体验额度已用完或套餐已到期",
                                        "前往「套餐与 CDK」兑换激活码或购买套餐，立即恢复全部客户端调用。",
                                    )
                                } else {
                                    (
                                        "当前暂无托管额度",
                                        "当前暂无托管额度，可前往微店购买体验卡/月卡或配置自有 API Key (BYOK)。",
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
                                            .size(12.0)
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
        let title = format!(
            "体验卡 · 剩余 {} / {} Token",
            format_number(s.trial_remaining_tokens),
            format_number(s.trial_total_tokens)
        );
        let sub = if s.requests_30d > 0 && s.saved_tokens_30d > 0 {
            format!(
                "近 30 天 {} 次调用 · 已省 {}%（{} Token）",
                format_number(s.requests_30d),
                format_percent(s.saved_pct_30d),
                format_number(s.saved_tokens_30d)
            )
        } else {
            "所有已安装编码工具可一键自动签发 Key 并完成配置".into()
        };
        (title, sub)
    } else if s.degraded {
        let who = s
            .email
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("基础模式");
        (
            format!("已登录 · {who}"),
            "基础模式已就绪，支持一键签发 API Key 与配置客户端".into(),
        )
    } else {
        let tier = s
            .subscription_plan_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format_tier(s.tier.as_deref()));
        let workspace = s
            .tenant_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .or(s.email.as_deref())
            .unwrap_or("默认工作区");
        let title = format!("{tier} · {workspace}");
        let sub = if s.requests_30d > 0 {
            format!(
                "近 30 天 {} 次调用 · 已省 {} Token（{}%）",
                format_number(s.requests_30d),
                format_number(s.saved_tokens_30d),
                format_percent(s.saved_pct_30d)
            )
        } else {
            "工作区已就绪 · 选择左侧客户端即可查看状态或一键配置".into()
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
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add_enabled_ui(enabled, |ui| quiet_button(ui, "刷新", 12.0))
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshAccount(false));
                    }
                    if has_unconfigured_installed
                        && ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(ui, "一键配置", Some(vec2(0.0, 28.0)), 12.0)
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
                                    RichText::new(&sub).size(12.0).color(Palette::SLATE_600),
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
