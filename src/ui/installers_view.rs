use crate::desktop::Client;
use crate::desktop::worker::SupportDir;
use crate::ui::components::{
    UiIcon, accent_soft_button, card_frame, copyable_value_box, external_link, format_bytes,
    horizontal_divider, icon_label, pill_chip, primary_button, progress_bar, quiet_button,
    quiet_link_with_arrow, secondary_button, status_badge,
};
use crate::ui::model::{
    AccountPanel, AppModel, DownloadEligibility, WorkspaceRoute, clamped_percent, client_index,
};
use crate::ui::theme::{Metrics, Palette, text_semibold};
use crate::ui::view::UiAction;
use egui::{
    Align, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui, vec2,
};

pub(super) fn render_installers_view(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("installers_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_installers_header(ui, model, actions);

            let eligibility = model.download_eligibility();
            if eligibility != DownloadEligibility::Eligible {
                ui.add_space(10.0);
                render_eligibility_banner(ui, model, eligibility, actions);
            }

            ui.add_space(12.0);

            // Unified 2-column symmetrical grid for ALL 5 tools
            let gap = 12.0;
            let col_w = ((ui.available_width() - gap) / 2.0).floor().max(260.0);
            let rows: &[&[Client]] = &[
                &[Client::Codex, Client::ClaudeCode],
                &[Client::Cursor, Client::OpenCode],
                &[Client::Claude],
            ];

            for (row_idx, row) in rows.iter().enumerate() {
                if row_idx > 0 {
                    ui.add_space(12.0);
                }
                let row_min_h = 186.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &client in *row {
                        ui.allocate_ui_with_layout(
                            vec2(col_w, row_min_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(col_w);
                                render_tool_download_card(
                                    ui,
                                    model,
                                    client,
                                    eligibility,
                                    row_min_h,
                                    actions,
                                );
                            },
                        );
                    }
                });
            }

            ui.add_space(10.0);
        });
}

fn render_installers_header(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let loc = model.locale;
    card_frame()
        .inner_margin(Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 40.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            accent_soft_button(
                                ui,
                                loc.t("打开目录", "Open Folder"),
                                Some(vec2(0.0, 30.0)),
                                12.5,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenSupportDir(SupportDir::Downloads));
                    }

                    ui.add_space(8.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 40.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(text_semibold(
                                loc.t("下载中心", "Downloads"),
                                16.5,
                                Palette::INK,
                            ));
                            ui.add(
                                Label::new(
                                    RichText::new(loc.t(
                                        "获取官方签名安装包或一键复制命令行安装指令。",
                                        "Download verified official installers or copy CLI install commands.",
                                    ))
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
}

fn render_eligibility_banner(
    ui: &mut Ui,
    model: &AppModel,
    eligibility: DownloadEligibility,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let (bg, border, fg, msg, cta, target_panel, post_route) = match eligibility {
        DownloadEligibility::NotSignedIn => (
            Palette::ACCENT_SOFT,
            Palette::ACCENT_BORDER,
            Palette::ACCENT_INK,
            loc.t(
                "登录账号后可高速下载官方安装包",
                "Sign in to download verified official installers at full speed",
            ),
            loc.t("去登录", "Sign In"),
            AccountPanel::Login,
            Some(WorkspaceRoute::Installers),
        ),
        DownloadEligibility::NoQuota => (
            Palette::WARN_BG,
            Palette::WARN_BORDER,
            Palette::WARN_INK,
            loc.t(
                "激活套餐或绑定自有 Key 后即可高速下载官方安装包",
                "Activate a plan or bind your own key to enable direct downloads",
            ),
            loc.t("去激活", "Activate"),
            AccountPanel::Profile,
            None,
        ),
        DownloadEligibility::Eligible => return,
    };

    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 30.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if ui
                        .add_enabled_ui(!model.busy, |ui| {
                            primary_button(ui, cta, Some(vec2(0.0, 28.0)), 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenAccountView {
                            panel: target_panel,
                            from_welcome: false,
                            post_login_route: post_route,
                        });
                    }
                    ui.add_space(10.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(Label::new(text_semibold(msg, 12.5, fg)).truncate());
                        },
                    );
                },
            );
        });
}

fn render_tool_download_card(
    ui: &mut Ui,
    model: &mut AppModel,
    client: Client,
    eligibility: DownloadEligibility,
    min_height: f32,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let idx = client_index(client);
    let card = model.client_card_view(client);
    let install = model.installs[idx].clone();
    let sandbox = model.sandbox;
    let is_relay = card.supports_relay_installer;

    let is_active = is_relay
        && install.as_ref().is_some_and(|p| {
            matches!(
                p.phase.as_str(),
                "authorizing" | "downloading" | "verifying"
            )
        });
    let is_ready = is_relay && install.as_ref().is_some_and(|p| p.phase == "ready");
    let is_failed = is_relay && install.as_ref().is_some_and(|p| p.phase == "failed");

    let (desc, hover_caveat) = match client {
        Client::Codex => (
            loc.t(
                "OpenAI 官方编码工具，支持签名安装包与终端 CLI。",
                "Official OpenAI coding agent via signed installer or CLI.",
            ),
            Some(loc.t(
                "若桌面端要求登录 ChatGPT，可直接使用 CLI，无需 OpenAI 账号。",
                "If Desktop prompts ChatGPT sign-in, use the CLI with no OpenAI account required.",
            )),
        ),
        Client::ClaudeCode => (
            loc.t(
                "Anthropic 官方命令行编程助手，通过 npm 快速安装。",
                "Official Anthropic terminal coding agent installed via npm.",
            ),
            None,
        ),
        Client::Cursor => (
            loc.t(
                "AI 代码编辑器，安装后可在客户端页按 4 步引导接入。",
                "AI code editor; connect via the 4-step guide in Clients after install.",
            ),
            None,
        ),
        Client::OpenCode => (
            loc.t(
                "轻量开源终端编程助手，支持多协议自由切换。",
                "Lightweight open-source terminal coding agent with multi-protocol support.",
            ),
            None,
        ),
        Client::Claude => (
            loc.t(
                "Anthropic 官方桌面应用，经官方数字签名自动校验。",
                "Official Anthropic desktop app with automatic signature verification.",
            ),
            Some(loc.t(
                "macOS 版需在设置中开启「开发者模式」以导入第三方模型配置。",
                "macOS requires enabling Developer Mode in settings to import third-party configs.",
            )),
        ),
    };

    card_frame()
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            let inner_h = (min_height - 26.0).max(150.0);
            ui.set_width(inner_w);
            ui.set_min_height(inner_h);

            // 1. Header Slot (26px): Name + Version on left, Status Badge on right
            ui.allocate_ui_with_layout(
                vec2(inner_w, 26.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    status_badge(ui, card.badge_text, card.badge_tone);
                    let left_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(text_semibold(card.display_name, 15.0, Palette::INK));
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
                            ui.add(
                                Label::new(
                                    RichText::new(ver_label).size(12.0).color(Palette::MUTED),
                                )
                                .truncate(),
                            );
                        },
                    );
                },
            );

            ui.add_space(6.0);

            // 2. Description Slot (fixed 36px, 2-line budget)
            ui.allocate_ui_with_layout(vec2(inner_w, 36.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(inner_w);
                let resp = ui
                    .add(Label::new(RichText::new(desc).size(12.5).color(Palette::INK_SUB)).wrap());
                if let Some(tip) = hover_caveat {
                    resp.on_hover_text(tip);
                }
            });

            ui.add_space(8.0);

            // 3. Standardized 38px Install Channel / Progress Slot (ALWAYS present for symmetry)
            ui.allocate_ui_with_layout(vec2(inner_w, 38.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(inner_w);
                if is_active && let Some(progress) = &install {
                    Frame::new()
                        .fill(Palette::ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let phase_label = match progress.phase.as_str() {
                                "authorizing" => loc.t("准备下载…", "Preparing…"),
                                "downloading" => loc.t("下载中…", "Downloading…"),
                                "verifying" => loc.t("校验中…", "Verifying…"),
                                _ => loc.t("处理中…", "Working…"),
                            };
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(text_semibold(phase_label, 12.0, Palette::ACCENT_INK));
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
                                ui.add_space(3.0);
                                progress_bar(ui, clamped_percent(progress.received, total), false);
                            }
                        });
                } else if is_failed && let Some(progress) = &install {
                    Frame::new()
                        .fill(Palette::ERR_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(&progress.message)
                                        .size(12.0)
                                        .color(Palette::ERR_INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&progress.message);
                        });
                } else if is_ready && let Some(progress) = &install {
                    Frame::new()
                        .fill(Palette::OK_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                icon_label(
                                    ui,
                                    UiIcon::Check,
                                    loc.t(
                                        "安装包已下载并通过校验",
                                        "Installer downloaded & verified",
                                    ),
                                    12.0,
                                    true,
                                    Palette::OK_INK,
                                );
                            })
                            .response
                            .on_hover_text(&progress.message);
                        });
                } else if let Some(hint) = card.install_hint {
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
                } else {
                    let channel_text = if is_relay {
                        loc.t(
                            "官方签名安装包 · 自动校验",
                            "Signed installer · Auto-verified",
                        )
                    } else {
                        loc.t(
                            "官方桌面端 · 官网直链下载",
                            "Official desktop app · Direct download",
                        )
                    };
                    Frame::new()
                        .fill(Palette::SURFACE_2)
                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), 24.0),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    pill_chip(
                                        ui,
                                        card.protocol_label,
                                        Palette::CARD,
                                        Palette::BORDER,
                                        Palette::SLATE_600,
                                    );
                                    let left_w = ui.available_width().max(60.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(left_w, 22.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(channel_text)
                                                        .size(12.0)
                                                        .color(Palette::SLATE_600),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                },
                            );
                        });
                }
            });

            ui.add_space(10.0);
            horizontal_divider(ui);
            ui.add_space(8.0);

            // 4. Pinned 32px Footer Action Bar
            ui.allocate_ui_with_layout(
                vec2(inner_w, 32.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if quiet_link_with_arrow(
                        ui,
                        loc.t("去配置", "Configure"),
                        12.5,
                        Palette::ACCENT_INK,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::SelectClient(client));
                        actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
                    }

                    let left_w = ui.available_width().max(100.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if is_relay {
                                if is_active {
                                    if ui
                                        .add_enabled_ui(card.can_cancel_installer, |ui| {
                                            secondary_button(
                                                ui,
                                                loc.t("取消", "Cancel"),
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        actions.push(UiAction::CancelInstaller(client));
                                    }
                                } else if is_ready {
                                    if ui
                                        .add_enabled_ui(card.can_open_installer, |ui| {
                                            accent_soft_button(
                                                ui,
                                                loc.t("打开目录", "Open Folder"),
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        actions.push(UiAction::OpenInstaller(client));
                                    }
                                    if eligibility == DownloadEligibility::Eligible
                                        && ui
                                            .add_enabled_ui(card.can_prepare_installer, |ui| {
                                                quiet_button(
                                                    ui,
                                                    loc.t("重新下载", "Re-download"),
                                                    12.0,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                    {
                                        actions
                                            .push(UiAction::PrepareInstaller { client, key: None });
                                    }
                                } else {
                                    let can_dl = eligibility == DownloadEligibility::Eligible
                                        && card.can_prepare_installer;
                                    let btn = ui
                                        .add_enabled_ui(can_dl, |ui| {
                                            primary_button(
                                                ui,
                                                loc.t("下载安装包", "Download"),
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner;
                                    let btn = if sandbox {
                                        btn.on_disabled_hover_text(loc.t(
                                            "沙盒模式不执行实际下载",
                                            "Downloads are disabled in sandbox mode",
                                        ))
                                    } else if eligibility == DownloadEligibility::NotSignedIn {
                                        btn.on_disabled_hover_text(
                                            loc.t("请先登录账号", "Sign in to enable download"),
                                        )
                                    } else if eligibility == DownloadEligibility::NoQuota {
                                        btn.on_disabled_hover_text(loc.t(
                                            "请先激活套餐或绑定自有 Key",
                                            "Activate a plan or bind your own key first",
                                        ))
                                    } else {
                                        btn
                                    };
                                    if btn.clicked() {
                                        actions
                                            .push(UiAction::PrepareInstaller { client, key: None });
                                    }
                                }

                                if !is_active
                                    && card.can_official_download
                                    && external_link(ui, loc.t("官网", "Official"), 12.5, true)
                                        .clicked()
                                {
                                    actions.push(UiAction::OpenOfficialDownload(client));
                                }
                            } else if ui
                                .add_enabled_ui(card.can_official_download, |ui| {
                                    accent_soft_button(
                                        ui,
                                        loc.t("官方下载", "Official Download"),
                                        Some(vec2(0.0, 30.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenOfficialDownload(client));
                            }
                        },
                    );
                },
            );
        });
}
