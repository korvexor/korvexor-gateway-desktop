use crate::desktop::Client;
use crate::desktop::worker::SupportDir;
use crate::ui::components::{
    accent_soft_button, card_frame, copyable_value_box, format_bytes, pill_chip, primary_button,
    progress_bar, quiet_button, quiet_button_colored, secondary_button, status_badge,
};
use crate::ui::model::{
    AccountPanel, AppModel, DownloadEligibility, WorkspaceRoute, clamped_percent, client_index,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, Frame, Label, Layout, Margin, RichText, Stroke, Ui, vec2};

pub(super) fn render_installers_view(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    render_installers_header(ui, model, actions);
    ui.add_space(10.0);

    ui.label(
        RichText::new(loc.t(
            "官方镜像安全下载（含 SHA-256 校验与签名验证）",
            "Official Mirror Downloads (SHA-256 & Signature Verified)",
        ))
        .size(12.0)
        .strong()
        .color(Palette::MUTED),
    );
    ui.add_space(5.0);

    // 2-column side-by-side grid for relay installers (Codex & Claude Desktop)
    let gap = 10.0;
    let col_w = ((ui.available_width() - gap) / 2.0).floor().max(260.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for client in [Client::Codex, Client::Claude] {
            ui.allocate_ui_with_layout(
                vec2(col_w, 0.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_width(col_w);
                    render_relay_installer_card(ui, model, client, actions);
                },
            );
        }
    });

    ui.add_space(10.0);
    ui.label(
        RichText::new(loc.t("命令行与官方渠道安装", "CLI & Direct Tools"))
            .size(12.0)
            .strong()
            .color(Palette::MUTED),
    );
    ui.add_space(5.0);

    // 3 compact horizontal single-row strips for Claude Code, Cursor, OpenCode
    for client in [Client::ClaudeCode, Client::Cursor, Client::OpenCode] {
        render_direct_tool_strip(ui, model, client, actions);
        ui.add_space(6.0);
    }
}

fn render_installers_header(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let loc = model.locale;
    card_frame()
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 34.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            secondary_button(
                                ui,
                                loc.t("扫描", "Scan"),
                                Some(vec2(0.0, 28.0)),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshStatus);
                    }
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            accent_soft_button(
                                ui,
                                loc.t("打开目录", "Open Folder"),
                                Some(vec2(0.0, 28.0)),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenSupportDir(SupportDir::Downloads));
                    }

                    ui.add_space(6.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 34.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                RichText::new(loc.t("下载中心", "Downloads"))
                                    .size(15.0)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(loc.t(
                                        "安全下载经核验的官方客户端安装包，或复制命令行一键安装。",
                                        "Download verified official installers or copy CLI install commands.",
                                    ))
                                    .size(11.5)
                                    .color(Palette::INK_SUB),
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
    let loc = model.locale;
    let idx = client_index(client);
    let card = model.client_card_view(client);
    let install = model.installs[idx].clone();
    let eligibility = model.download_eligibility();
    let busy = model.busy;
    let sandbox = model.sandbox;

    let is_active = install.as_ref().is_some_and(|p| {
        matches!(p.phase.as_str(), "authorizing" | "downloading" | "verifying")
    });
    let is_ready = install.as_ref().is_some_and(|p| p.phase == "ready");
    let is_failed = install.as_ref().is_some_and(|p| p.phase == "failed");

    card_frame()
        .inner_margin(Margin::symmetric(13, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Header Row
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                ui.label(
                    RichText::new(card.display_name)
                        .size(14.5)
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
                    loc.t("未安装", "Not Installed").to_owned()
                };
                ui.label(RichText::new(ver_label).size(11.5).color(Palette::MUTED));
                status_badge(ui, card.badge_text, card.badge_tone);
            });

            ui.add_space(4.0);
            let desc = match client {
                Client::Codex => loc.t(
                    "官方桌面安装包与离线许可证（SHA-256 校验），也支持 CLI 安装。",
                    "Official desktop installer (SHA-256 verified) or CLI install.",
                ),
                Client::Claude => loc.t(
                    "官方 Claude Desktop 安装包（SHA-256 与厂商签名校验）。",
                    "Official Claude Desktop installer (SHA-256 & signature verified).",
                ),
                _ => "",
            };
            ui.add(Label::new(RichText::new(desc).size(11.5).color(Palette::INK_SUB)).wrap());

            let fresh_pc_note = match client {
                Client::Codex => Some(loc.t(
                    "提示：若桌面版提示登录 ChatGPT，用下方 CLI 命令即可免 OpenAI 账号直接使用。",
                    "Tip: If Desktop prompts ChatGPT sign-in, use the CLI below — no OpenAI account needed.",
                )),
                Client::Claude => Some(loc.t(
                    "提示：macOS 版需开启 Developer Mode 导入配置；终端用户可用下方 Claude Code。",
                    "Tip: macOS requires Developer Mode import; terminal users can use Claude Code below.",
                )),
                _ => None,
            };
            if let Some(note) = fresh_pc_note {
                ui.add_space(3.0);
                ui.add(
                    Label::new(RichText::new(note).size(11.0).color(Palette::MUTED)).truncate(),
                )
                .on_hover_text(note);
            }

            // Optional CLI hint for Codex
            if let Some(hint) = card.install_hint {
                ui.add_space(6.0);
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

            // Live Progress Bar / Ready / Error Callout (compact inline)
            if let Some(progress) = &install {
                ui.add_space(6.0);
                if is_active {
                    Frame::new()
                        .fill(Palette::ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let phase_label = match progress.phase.as_str() {
                                "authorizing" => loc.t("申请下载授权…", "Authorizing…"),
                                "downloading" => loc.t("正在下载…", "Downloading…"),
                                "verifying" => loc.t("校验签名…", "Verifying…"),
                                _ => loc.t("正在处理…", "Working…"),
                            };
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(phase_label)
                                        .size(12.0)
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
                                            .size(11.0)
                                            .color(Palette::ACCENT_INK),
                                        );
                                    });
                                }
                            });
                            if let Some(total) = progress.total
                                && total > 0
                            {
                                ui.add_space(4.0);
                                progress_bar(ui, clamped_percent(progress.received, total), false);
                            }
                        });
                } else if is_ready {
                    Frame::new()
                        .fill(Palette::OK_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(loc.t(
                                        "✓ 安装包已下载并通过安全校验",
                                        "✓ Installer downloaded & verified",
                                    ))
                                    .size(11.5)
                                    .strong()
                                    .color(Palette::OK_INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&progress.message);
                        });
                } else if is_failed {
                    Frame::new()
                        .fill(Palette::ERR_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(&progress.message)
                                        .size(11.5)
                                        .color(Palette::ERR_INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&progress.message);
                        });
                } else if !progress.message.trim().is_empty() {
                    Frame::new()
                        .fill(Palette::SURFACE)
                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(&progress.message)
                                        .size(11.5)
                                        .color(Palette::SLATE_600),
                                )
                                .truncate(),
                            );
                        });
                }
            }

            ui.add_space(8.0);

            // Action Buttons Row
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

                if is_active {
                    if ui
                        .add_enabled_ui(card.can_cancel_installer, |ui| {
                            secondary_button(
                                ui,
                                loc.t("取消", "Cancel"),
                                Some(vec2(0.0, 28.0)),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::CancelInstaller(client));
                    }
                } else {
                    match eligibility {
                        DownloadEligibility::NotSignedIn => {
                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    primary_button(
                                        ui,
                                        loc.t("登录后下载", "Sign in to Download"),
                                        Some(vec2(0.0, 28.0)),
                                        12.0,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenAccountView {
                                    panel: AccountPanel::Login,
                                    from_welcome: false,
                                    post_login_route: Some(WorkspaceRoute::Installers),
                                });
                            }
                        }
                        DownloadEligibility::NoQuota => {
                            let dl_label = if is_ready {
                                loc.t("重新下载", "Re-download")
                            } else {
                                loc.t("下载", "Download")
                            };
                            ui.add_enabled_ui(false, |ui| {
                                primary_button(ui, dl_label, Some(vec2(0.0, 28.0)), 12.0)
                            })
                            .inner
                            .on_disabled_hover_text(loc.t(
                                "当前账号暂无可用额度",
                                "No active quota on this account",
                            ));

                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    accent_soft_button(
                                        ui,
                                        loc.t("获取额度 →", "Get Quota →"),
                                        Some(vec2(0.0, 28.0)),
                                        12.0,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
                            }
                        }
                        DownloadEligibility::Eligible => {
                            let dl_label = if is_ready {
                                loc.t("重新下载", "Re-download")
                            } else {
                                loc.t("下载", "Download")
                            };
                            let dl_btn = ui
                                .add_enabled_ui(card.can_prepare_installer, |ui| {
                                    primary_button(ui, dl_label, Some(vec2(0.0, 28.0)), 12.0)
                                })
                                .inner;
                            let dl_btn = if sandbox {
                                dl_btn.on_disabled_hover_text(loc.t(
                                    "沙盒模式不执行实际下载",
                                    "Downloads are disabled in sandbox mode",
                                ))
                            } else {
                                dl_btn
                            };
                            if dl_btn.clicked() {
                                actions.push(UiAction::PrepareInstaller { client, key: None });
                            }
                        }
                    }
                }

                if is_ready
                    && ui
                        .add_enabled_ui(card.can_open_installer, |ui| {
                            accent_soft_button(
                                ui,
                                loc.t("打开目录", "Open Folder"),
                                Some(vec2(0.0, 28.0)),
                                12.0,
                            )
                        })
                        .inner
                        .clicked()
                {
                    actions.push(UiAction::OpenInstaller(client));
                }

                if ui
                    .add_enabled_ui(card.can_official_download, |ui| {
                        secondary_button(
                            ui,
                            loc.t("官方下载", "Official"),
                            Some(vec2(0.0, 28.0)),
                            12.0,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenOfficialDownload(client));
                }

                if quiet_button_colored(
                    ui,
                    loc.t("去配置 →", "Configure →"),
                    11.5,
                    Palette::ACCENT_INK,
                )
                .clicked()
                {
                    actions.push(UiAction::SelectClient(client));
                    actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
                }
            });

            if !is_active {
                match eligibility {
                    DownloadEligibility::NotSignedIn => {
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(loc.t(
                                    "登录账号且有可用额度即可直接下载",
                                    "Sign in with active quota to download directly",
                                ))
                                .size(11.0)
                                .color(Palette::MUTED),
                            )
                            .truncate(),
                        );
                    }
                    DownloadEligibility::NoQuota => {
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(loc.t(
                                    "暂无可用额度，兑换体验卡 / 月卡激活码或绑定自有模型 Key 后可下载",
                                    "No quota yet; redeem a plan code or bind your own model key to download",
                                ))
                                .size(11.0)
                                .color(Palette::WARN_INK),
                            )
                            .truncate(),
                        );
                    }
                    DownloadEligibility::Eligible => {}
                }
            }
        });
}

fn render_direct_tool_strip(
    ui: &mut Ui,
    model: &AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let card = model.client_card_view(client);

    card_frame()
        .inner_margin(Margin::symmetric(13, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 30.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if quiet_button_colored(
                        ui,
                        loc.t("去配置 →", "Configure →"),
                        11.5,
                        Palette::ACCENT_INK,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::SelectClient(client));
                        actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
                    }

                    if ui
                        .add_enabled_ui(card.can_official_download, |ui| {
                            secondary_button(
                                ui,
                                loc.t("官方下载", "Official"),
                                Some(vec2(0.0, 26.0)),
                                11.5,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenOfficialDownload(client));
                    }

                    if let Some(hint) = card.install_hint {
                        if quiet_button(ui, loc.t("复制命令", "Copy Cmd"), 11.5)
                            .on_hover_text(hint)
                            .clicked()
                        {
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

                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(card.display_name)
                                    .size(13.5)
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
                                loc.t("未安装", "Not Installed").to_owned()
                            };
                            ui.label(RichText::new(ver_label).size(11.5).color(Palette::MUTED));
                            status_badge(ui, card.badge_text, card.badge_tone);
                            pill_chip(
                                ui,
                                card.protocol_label,
                                Palette::SURFACE_2,
                                Palette::BORDER,
                                Palette::SLATE_600,
                            );
                            if let Some(hint) = card.install_hint {
                                ui.add(
                                    Label::new(
                                        RichText::new(hint)
                                            .monospace()
                                            .size(11.0)
                                            .color(Palette::MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(hint);
                            }
                        },
                    );
                },
            );
        });
}
