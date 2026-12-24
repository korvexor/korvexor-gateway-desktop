use crate::desktop::Client;
use crate::desktop::worker::SupportDir;
use crate::ui::components::{
    accent_soft_button, card_frame, copyable_value_box, format_bytes, horizontal_divider,
    link_button, pill_chip, primary_button, progress_bar, quiet_button, quiet_button_colored,
    secondary_button, status_badge,
};
use crate::ui::model::{
    AccountPanel, AppModel, WorkspaceRoute, clamped_percent, client_index,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, Frame, Key, Label, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui, vec2};

pub(super) fn render_installers_view(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    render_installers_header(ui, model, actions);
    ui.add_space(12.0);

    ScrollArea::vertical()
        .id_salt("installers_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new("官方镜像安全下载（含 SHA-256 校验与签名验证）")
                    .size(12.5)
                    .strong()
                    .color(Palette::MUTED),
            );
            ui.add_space(6.0);

            for client in [Client::Codex, Client::Claude] {
                render_relay_installer_card(ui, model, client, actions);
                ui.add_space(10.0);
            }

            ui.add_space(4.0);
            ui.label(
                RichText::new("命令行与官方渠道安装")
                    .size(12.5)
                    .strong()
                    .color(Palette::MUTED),
            );
            ui.add_space(6.0);

            for client in [Client::ClaudeCode, Client::Cursor, Client::OpenCode] {
                render_direct_tool_card(ui, model, client, actions);
                ui.add_space(10.0);
            }
        });
}

fn render_installers_header(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    card_frame()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 38.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            secondary_button(ui, "重新扫描本机", Some(vec2(0.0, 30.0)), 12.0)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshStatus);
                    }
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            accent_soft_button(ui, "打开下载目录", Some(vec2(0.0, 30.0)), 12.0)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenSupportDir(SupportDir::Downloads));
                    }

                    ui.add_space(6.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 36.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new("软件下载与安装中心")
                                    .size(15.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "安全下载经核验的官方客户端安装包，或复制命令行一键安装。",
                                    )
                                    .size(12.0)
                                    .color(Palette::MUTED),
                                )
                                .truncate(),
                            );
                        },
                    );
                },
            );
        });
}

fn render_relay_installer_card(
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let idx = client_index(client);
    let card = model.client_card_view(client);
    let install = model.installs[idx].clone();
    let needs_guest_key = model.should_prompt_key_for_installer(client);
    let busy = model.busy;
    let sandbox = model.sandbox;

    let is_active = install.as_ref().is_some_and(|p| {
        matches!(p.phase.as_str(), "authorizing" | "downloading" | "verifying")
    });
    let is_ready = install.as_ref().is_some_and(|p| p.phase == "ready");
    let is_failed = install.as_ref().is_some_and(|p| p.phase == "failed");

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Header Row
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(7.0, 4.0);
            ui.label(
                RichText::new(card.display_name)
                    .size(15.0)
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
                "本机已安装".to_owned()
            } else {
                "本机未安装".to_owned()
            };
            ui.label(RichText::new(ver_label).size(12.0).color(Palette::MUTED));
            status_badge(ui, card.badge_text, card.badge_tone);

            pill_chip(
                ui,
                "SHA-256 + 厂商签名校验",
                Palette::SURFACE_2,
                Palette::BORDER,
                Palette::SLATE_600,
            );
        });

        ui.add_space(5.0);
        let desc = match client {
            Client::Codex => {
                "提供官方桌面安装包与离线许可证（下载到系统「下载/Korvexor」目录，手动安装）；也支持下方 CLI 命令安装。"
            }
            Client::Claude => {
                "提供官方 Claude Desktop 安装包（下载并核验后保存在系统「下载/Korvexor」目录，手动双击安装）。"
            }
            _ => "",
        };
        ui.add(Label::new(RichText::new(desc).size(12.0).color(Palette::SLATE_600)).wrap());

        // Optional CLI hint for Codex
        if let Some(hint) = card.install_hint {
            ui.add_space(8.0);
            if copyable_value_box(ui, hint, "复制命令", false, true) {
                actions.push(UiAction::CopyText {
                    text: hint.to_owned(),
                    toast: Some(format!("已复制安装命令：{hint}")),
                });
            }
        }

        // Live Progress Bar / Ready / Error Callout (always inline, never a popup!)
        if let Some(progress) = &install {
            ui.add_space(10.0);
            if is_active {
                Frame::new()
                    .fill(Palette::ACCENT_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let phase_label = match progress.phase.as_str() {
                            "authorizing" => "正在申请下载授权…",
                            "downloading" => "正在下载官方安装包…",
                            "verifying" => "正在校验 SHA-256 与签名…",
                            _ => "正在处理…",
                        };
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(phase_label)
                                    .size(12.5)
                                    .strong()
                                    .color(Palette::ACCENT_INK),
                            );
                            if let Some(total) = progress.total
                                && total > 0
                            {
                                let pct = clamped_percent(progress.received, total);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} ({pct}%)",
                                            format_bytes(progress.received),
                                            format_bytes(total)
                                        ))
                                        .monospace()
                                        .size(11.5)
                                        .color(Palette::ACCENT_INK),
                                    );
                                });
                            }
                        });
                        if let Some(total) = progress.total
                            && total > 0
                        {
                            ui.add_space(6.0);
                            progress_bar(ui, clamped_percent(progress.received, total), false);
                        }
                        if !progress.message.trim().is_empty() {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(
                                    RichText::new(&progress.message)
                                        .size(11.5)
                                        .color(Palette::SLATE_600),
                                )
                                .wrap(),
                            );
                        }
                    });
            } else if is_ready {
                Frame::new()
                    .fill(Palette::OK_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("✓ 安装包已下载并通过安全校验")
                                .size(12.5)
                                .strong()
                                .color(Palette::OK_INK),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            Label::new(
                                RichText::new(&progress.message)
                                    .size(12.0)
                                    .color(Palette::INK_SUB),
                            )
                            .wrap(),
                        );
                    });
            } else if is_failed {
                Frame::new()
                    .fill(Palette::ERR_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("镜像下载未完成")
                                .size(12.5)
                                .strong()
                                .color(Palette::ERR_INK),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            Label::new(
                                RichText::new(&progress.message)
                                    .size(12.0)
                                    .color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                    });
            } else if !progress.message.trim().is_empty() {
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(&progress.message)
                                    .size(12.0)
                                    .color(Palette::SLATE_600),
                            )
                            .wrap(),
                        );
                    });
            }
        }

        ui.add_space(10.0);

        // Action Buttons Row (always wrapped, zero clipping)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

            if is_active {
                if ui
                    .add_enabled_ui(card.can_cancel_installer, |ui| {
                        secondary_button(ui, "取消下载", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::CancelInstaller(client));
                }
            } else {
                let dl_label = if is_ready {
                    "重新镜像下载"
                } else {
                    "镜像下载安装包"
                };
                let dl_btn = ui
                    .add_enabled_ui(card.can_prepare_installer, |ui| {
                        primary_button(ui, dl_label, Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner;
                let dl_btn = if sandbox {
                    dl_btn.on_disabled_hover_text("隔离开发模式不执行实际下载")
                } else {
                    dl_btn
                };
                if dl_btn.clicked() {
                    if needs_guest_key {
                        model.installer_key_drawers[idx].expanded = true;
                        model.installer_key_drawers[idx].error.clear();
                    } else {
                        actions.push(UiAction::PrepareInstaller { client, key: None });
                    }
                }
            }

            if is_ready
                && ui
                    .add_enabled_ui(card.can_open_installer, |ui| {
                        accent_soft_button(ui, "打开安装包文件夹", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
            {
                actions.push(UiAction::OpenInstaller(client));
            }

            if ui
                .add_enabled_ui(card.can_official_download, |ui| {
                    secondary_button(ui, "官方下载 ↗", Some(vec2(0.0, 32.0)), 12.5)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OpenOfficialDownload(client));
            }

            if quiet_button_colored(ui, "前往配置 →", 12.0, Palette::ACCENT_INK).clicked() {
                actions.push(UiAction::SelectClient(client));
                actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
            }
        });

        // Inline Guest Key Drawer (replaces KeyEditorDialog(PrepareInstaller) modal!)
        if model.installer_key_drawers[idx].expanded {
            ui.add_space(10.0);
            horizontal_divider(ui);
            ui.add_space(10.0);

            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("输入 Gateway API Key 以授权镜像下载")
                            .size(13.0)
                            .strong()
                            .color(Palette::INK),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "镜像下载需要校验你的 Korvexor 账号或有效 API Key；你也可以直接使用上方「官方下载 ↗」。",
                            )
                            .size(12.0)
                            .color(Palette::MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);

                    let drawer = &mut model.installer_key_drawers[idx];
                    let resp = ui
                        .add_enabled_ui(!busy, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut drawer.input)
                                    .password(true)
                                    .hint_text("粘贴 Gateway API Key (kvx_...)")
                                    .desired_width(f32::INFINITY)
                                    .margin(Margin::symmetric(10, 7)),
                            )
                        })
                        .inner;
                    if resp.changed() {
                        drawer.error.clear();
                    }
                    let submitted_via_enter = resp.lost_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter))
                        && !busy
                        && drawer.submitted_key().is_some();

                    if !drawer.error.is_empty() {
                        ui.add_space(6.0);
                        ui.add(
                            Label::new(
                                RichText::new(&drawer.error)
                                    .size(12.0)
                                    .color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                    }

                    let key_to_send = drawer.submitted_key();
                    let can_start = !busy && key_to_send.is_some();
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        if ui
                            .add_enabled_ui(can_start, |ui| {
                                primary_button(ui, "开始镜像下载", Some(vec2(0.0, 30.0)), 12.5)
                            })
                            .inner
                            .clicked()
                            || submitted_via_enter
                        {
                            actions.push(UiAction::PrepareInstaller {
                                client,
                                key: key_to_send,
                            });
                        }
                        if ui
                            .add_enabled_ui(!busy, |ui| quiet_button(ui, "收起", 12.0))
                            .inner
                            .clicked()
                        {
                            model.installer_key_drawers[idx].close_and_clear();
                        }
                        if link_button(ui, "登录账号免填 Key →", 12.0).clicked() {
                            actions.push(UiAction::OpenAccountView {
                                panel: AccountPanel::Login,
                                from_welcome: false,
                                post_login_route: Some(WorkspaceRoute::Installers),
                            });
                        }
                    });
                });
        }
    });
}

fn render_direct_tool_card(
    ui: &mut Ui,
    model: &AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let card = model.client_card_view(client);

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(7.0, 4.0);
            ui.label(
                RichText::new(card.display_name)
                    .size(15.0)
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
                "本机已安装".to_owned()
            } else {
                "本机未安装".to_owned()
            };
            ui.label(RichText::new(ver_label).size(12.0).color(Palette::MUTED));
            status_badge(ui, card.badge_text, card.badge_tone);
            pill_chip(
                ui,
                card.protocol_label,
                Palette::SURFACE_2,
                Palette::BORDER,
                Palette::SLATE_600,
            );
        });

        if let Some(hint) = card.install_hint {
            ui.add_space(8.0);
            if copyable_value_box(ui, hint, "复制命令", false, true) {
                actions.push(UiAction::CopyText {
                    text: hint.to_owned(),
                    toast: Some(format!("已复制安装命令：{hint}")),
                });
            }
        }

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if ui
                .add_enabled_ui(card.can_official_download, |ui| {
                    secondary_button(ui, "官网下载 / 文档 ↗", Some(vec2(0.0, 30.0)), 12.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OpenOfficialDownload(client));
            }
            if quiet_button_colored(ui, "前往配置 →", 12.0, Palette::ACCENT_INK).clicked() {
                actions.push(UiAction::SelectClient(client));
                actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
            }
        });
    });
}
