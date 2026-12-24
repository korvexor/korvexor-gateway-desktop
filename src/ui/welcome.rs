use crate::desktop::Client;
use crate::ui::components::{
    accent_soft_button, card_frame, extract_url_host, horizontal_divider, link_button, pill_chip,
    primary_button, quiet_button, secondary_button, status_dot,
};
use crate::ui::model::{
    AccountPanel, AppModel, UPGRADE_URL, WorkspaceRoute, client_display_name, client_protocol_label,
};
use crate::ui::theme::{Metrics, Palette};
use crate::ui::view::UiAction;
use egui::{
    Align, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui,
    vec2,
};

pub(super) fn render_welcome_stage(
    ui: &mut Ui,
    model: &AppModel,
    email_toggle_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let locked = model.busy || model.account_loading;
    let oidc_pending = model.oidc_pending;

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let avail_h = ui.available_height();
            let content_w = avail_w.min(868.0);
            let top_pad = ((avail_h - 460.0) * 0.25).clamp(6.0, 22.0);
            let side_pad = ((avail_w - content_w) * 0.5).max(0.0);

            ui.add_space(top_pad);
            ui.horizontal_top(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }

                let gap = 22.0;
                let left_w = ((content_w - gap) * 0.52).floor();
                let right_w = (content_w - gap - left_w).max(340.0);

                // Left Column: Brand Value Prop + Live Local Client Radar
                ui.allocate_ui_with_layout(
                    vec2(left_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(left_w);
                        render_left_hero(ui, model, actions);
                    },
                );

                ui.add_space(gap);

                // Right Column: Elevated Onboarding Action Card
                ui.allocate_ui_with_layout(
                    vec2(right_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(right_w);
                        render_right_onboarding_card(
                            ui,
                            model,
                            locked,
                            oidc_pending,
                            email_toggle_open,
                            actions,
                        );
                    },
                );
            });
            ui.add_space(12.0);
        });
}

fn render_left_hero(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    // Direct endpoint pill
    ui.horizontal(|ui| {
        pill_chip(
            ui,
            "国内直连 · api.korvexor.cn",
            Palette::ACCENT_SOFT,
            Palette::ACCENT_BORDER,
            Palette::ACCENT_INK,
        );
    });

    ui.add_space(12.0);
    ui.label(
        RichText::new("一个 Key，\n接通你的 AI 编程工具")
            .size(22.0)
            .strong()
            .color(Palette::INK),
    );
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new(
                "自动配置 Codex、Claude Code、Cursor 和 OpenCode，长对话自动省 Token。",
            )
            .size(13.0)
            .color(Palette::SLATE_600),
        )
        .wrap(),
    );

    ui.add_space(16.0);

    // Live Local Client Radar Card
    card_frame()
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let detected_count = Client::PRIMARY_CODING
                .iter()
                .filter(|&&c| model.client_state(c).installed)
                .count();

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("本机已安装工具")
                        .size(13.0)
                        .strong()
                        .color(Palette::INK),
                );
                let radar_summary = if !model.status_loaded {
                    "正在扫描…".to_owned()
                } else {
                    format!("已检测到 {detected_count} / 4")
                };
                pill_chip(
                    ui,
                    &radar_summary,
                    if detected_count > 0 {
                        Palette::OK_BG
                    } else {
                        Palette::SURFACE_2
                    },
                    if detected_count > 0 {
                        Palette::OK_BORDER
                    } else {
                        Palette::BORDER
                    },
                    if detected_count > 0 {
                        Palette::OK_INK
                    } else {
                        Palette::MUTED
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled_ui(!model.busy, |ui| quiet_button(ui, "重新扫描", 11.5))
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshStatus);
                    }
                });
            });

            ui.add_space(8.0);

            let tile_gap = 8.0;
            let tile_w = ((ui.available_width() - tile_gap) / 2.0).max(120.0);
            for row in Client::PRIMARY_CODING.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tile_gap;
                    for &client in row {
                        render_radar_tile(ui, model, client, tile_w);
                    }
                });
                ui.add_space(6.0);
            }

            // Show subtle note if Claude Desktop is also detected
            let claude_desktop = model.client_state(Client::Claude);
            if claude_desktop.installed {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    status_dot(ui, Palette::OK_DOT, 3.0);
                    let ver = claude_desktop
                        .version
                        .as_deref()
                        .map(|v| format!(" ({v})"))
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!("同时检测到 Claude Desktop{ver}"))
                            .size(11.5)
                            .color(Palette::MUTED),
                    );
                });
            }
        });

    ui.add_space(14.0);

    // 3 Compact Value Highlights
    render_value_row(
        ui,
        "不改乱原配置",
        "自动写入网关地址，随时一键还原",
    );
    ui.add_space(6.0);
    render_value_row(
        ui,
        "长对话自动省 Token",
        "自动精简重复上下文，省多少看得见",
    );
    ui.add_space(6.0);
    render_value_row(
        ui,
        "买码即用或自带 Key",
        "支持体验卡/月卡 CDK 兑换，也可直接填 Key",
    );
}

fn render_radar_tile(ui: &mut Ui, model: &AppModel, client: Client, width: f32) {
    let state = model.client_state(client);
    let (bg, border, dot, status_text, status_color) = if !model.status_loaded {
        (
            Palette::SURFACE,
            Palette::BORDER,
            Palette::MUTED,
            "检测中".to_owned(),
            Palette::MUTED,
        )
    } else if state.installed {
        let label = state
            .version
            .as_deref()
            .map(|v| {
                if v.starts_with('v') {
                    v.to_owned()
                } else {
                    format!("v{v}")
                }
            })
            .unwrap_or_else(|| "已安装".to_owned());
        (
            Palette::HERO_TINT,
            Palette::OK_BORDER,
            Palette::OK_DOT,
            label,
            Palette::OK_INK,
        )
    } else {
        (
            Palette::SURFACE,
            Palette::BORDER,
            Palette::BORDER_HOVER,
            "未安装".to_owned(),
            Palette::MUTED,
        )
    };

    let inner_w = (width - 20.0).max(90.0);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    status_dot(ui, dot, 3.5);
                    ui.add(
                        Label::new(
                            RichText::new(client_display_name(client))
                                .size(12.5)
                                .strong()
                                .color(Palette::INK),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(&status_text)
                                    .size(11.0)
                                    .strong()
                                    .color(status_color),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&status_text);
                    });
                });
                ui.label(
                    RichText::new(client_protocol_label(client))
                        .size(11.0)
                        .color(Palette::MUTED),
                );
            });
        });
}

fn render_value_row(ui: &mut Ui, title: &str, desc: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(2.0);
        ui.label(RichText::new("●").size(9.0).color(Palette::ACCENT));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(title).size(12.5).strong().color(Palette::INK));
                ui.label(RichText::new("—").size(12.0).color(Palette::MUTED));
                ui.label(RichText::new(desc).size(12.0).color(Palette::SLATE_600));
            });
        });
    });
}

fn render_right_onboarding_card(
    ui: &mut Ui,
    model: &AppModel,
    locked: bool,
    oidc_pending: bool,
    email_toggle_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    card_frame()
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.label(
                RichText::new("欢迎使用 Korvexor Gateway")
                    .size(16.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new("登录后兑换体验卡（CDK）或绑定自有 Key，自动完成配置。")
                        .size(12.5)
                        .color(Palette::MUTED),
                )
                .wrap(),
            );

            ui.add_space(14.0);

            // Primary CTA: Browser 1-click OIDC Login / Register
            if oidc_pending {
                Frame::new()
                    .fill(Palette::ACCENT_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new("等待浏览器完成登录授权…")
                                        .size(13.0)
                                        .strong()
                                        .color(Palette::ACCENT_INK),
                                );
                                ui.label(
                                    RichText::new("在浏览器完成后会自动回来")
                                        .size(11.5)
                                        .color(Palette::SLATE_600),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 28.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if secondary_button(ui, "取消登录", Some(vec2(88.0, 28.0)), 12.0)
                                    .clicked()
                                {
                                    actions.push(UiAction::CancelOidcLogin);
                                }
                            },
                        );
                    });
            } else {
                let full_w = ui.available_width();
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(
                            ui,
                            "浏览器一键登录 / 注册 ↗",
                            Some(vec2(full_w, 40.0)),
                            13.5,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::StartOidcLogin {
                        post_login_route: None,
                    });
                }
            }

            if let Some(err) = &model.oidc_error {
                ui.add_space(8.0);
                Frame::new()
                    .fill(Palette::ERR_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(err).size(12.0).color(Palette::ERR_INK))
                                .wrap(),
                        );
                    });
            }

            ui.add_space(10.0);

            // Secondary: Email OTP Login toggle
            let full_w = ui.available_width();
            let toggle_label = if *email_toggle_open {
                "收起邮箱验证码登录"
            } else {
                "邮箱验证码登录 / 注册"
            };
            if ui
                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                    secondary_button(ui, toggle_label, Some(vec2(full_w, 34.0)), 13.0)
                })
                .inner
                .clicked()
            {
                *email_toggle_open = !*email_toggle_open;
            }

            if *email_toggle_open {
                ui.add_space(8.0);
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("在桌面端内直接完成邮箱注册验证或密码登录：")
                                .size(11.5)
                                .color(Palette::MUTED),
                        );
                        ui.add_space(6.0);
                        let half_w = ((ui.available_width() - 8.0) / 2.0).max(110.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                    accent_soft_button(
                                        ui,
                                        "邮箱验证码注册",
                                        Some(vec2(half_w, 30.0)),
                                        12.0,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenAccountView {
                                    panel: AccountPanel::Register,
                                    from_welcome: true,
                                    post_login_route: None,
                                });
                            }
                            if ui
                                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                    secondary_button(
                                        ui,
                                        "邮箱密码登录",
                                        Some(vec2(half_w, 30.0)),
                                        12.0,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenAccountView {
                                    panel: AccountPanel::Login,
                                    from_welcome: true,
                                    post_login_route: None,
                                });
                            }
                        });
                    });
            }

            ui.add_space(14.0);

            // Dedicated CDK Fast-Track Box
            Frame::new()
                .fill(Palette::ACCENT_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                .inner_margin(Margin::symmetric(12, 11))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("有体验卡 / CDK？")
                                .size(13.0)
                                .strong()
                                .color(Palette::ACCENT_INK),
                        );
                        pill_chip(
                            ui,
                            "直达兑换",
                            Color32::WHITE,
                            Palette::ACCENT_BORDER,
                            Palette::ACCENT,
                        );
                    });
                    ui.add_space(3.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "登录后粘贴兑换码即可开通，本机工具通用。",
                            )
                            .size(11.5)
                            .color(Palette::SLATE_600),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if ui
                            .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                accent_soft_button(
                                    ui,
                                    "登录后立即兑换 →",
                                    Some(vec2(0.0, 28.0)),
                                    12.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::StartOidcLogin {
                                post_login_route: Some(WorkspaceRoute::PlanCdk),
                            });
                        }
                        if ui
                            .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                quiet_button(ui, "邮箱登录兑换", 12.0)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenAccountView {
                                panel: AccountPanel::Login,
                                from_welcome: true,
                                post_login_route: Some(WorkspaceRoute::PlanCdk),
                            });
                        }
                        if let Some(purchase_url) = model.cdk_purchase_url() {
                            let host = extract_url_host(purchase_url);
                            if ui
                                .add_enabled_ui(!locked, |ui| {
                                    quiet_button(ui, "购买 CDK ↗", 12.0)
                                        .on_hover_text(format!("在浏览器中打开 {host}"))
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenPurchase(purchase_url.to_owned()));
                            }
                        } else if ui
                            .add_enabled_ui(!locked, |ui| {
                                quiet_button(ui, "获取 CDK ↗", 12.0)
                                    .on_hover_text("前往控制台套餐页了解获取方式")
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenExternal(UPGRADE_URL.to_owned()));
                        }
                    });
                });

            ui.add_space(14.0);
            horizontal_divider(ui);
            ui.add_space(10.0);

            // Subtle Guest Escape Hatch
            ui.horizontal(|ui| {
                ui.with_layout(Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            link_button(ui, "已有 API Key？跳过登录直接配置 →", 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::DismissWelcomeAsGuest);
                    }
                });
            });
        });
}
