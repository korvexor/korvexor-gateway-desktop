use crate::account::{extract_cdk_code_from_text, validate_cdk_code};
use crate::ui::components::{
    accent_soft_button, card_frame, danger_button, horizontal_divider, inline_confirm_strip,
    kpi_stat_card, labeled_divider, link_button, pill_chip, primary_button, progress_bar,
    quiet_button, read_clipboard_text, secondary_button, tab_button,
};
use crate::ui::i18n::Locale;
use crate::ui::model::{
    ACCOUNTS_URL, AccountPanel, AppModel, InlineConfirm, PRIVACY_URL, TERMS_URL, WorkspaceRoute,
};
use crate::ui::theme::{Metrics, Palette};
use crate::ui::view::UiAction;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Image, Key, Label, Layout, Margin, Rect, RichText,
    ScrollArea, Shadow, Stroke, TextEdit, TextureHandle, Ui, pos2, vec2,
};

pub(super) fn render_account_view(
    ui: &mut Ui,
    model: &mut AppModel,
    logo: Option<&TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    let loc = model.locale;
    let locked = model.busy || model.account_loading;
    let oidc_pending = model.oidc_pending;
    let profile_view = model.account_profile_view();
    let resend_label = model.resend_button_label();
    let can_resend = model.can_resend_code();
    let console_url = model.console_url();
    let upgrade_url = model.profile_upgrade_url();
    let redeem_url = model.redeem_url();
    let pending_web_login_url = model.pending_web_login_url.clone();
    let pending_logout_confirm = matches!(model.pending_confirm, Some(InlineConfirm::Logout));
    let sandbox = model.sandbox;

    ScrollArea::vertical()
        .id_salt("account_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if model.account_form.panel == AccountPanel::Profile {
                render_signed_in_profile(
                    ui,
                    &profile_view,
                    &mut model.cdk_redeem,
                    locked,
                    sandbox,
                    pending_logout_confirm,
                    &console_url,
                    &upgrade_url,
                    &redeem_url,
                    loc,
                    actions,
                );
                return;
            }

            let avail_w = ui.available_width();
            let avail_h = ui.available_height();
            let split_w = avail_w.min(940.0).max(580.0_f32.min(avail_w));
            let side_pad = ((avail_w - split_w) * 0.5).max(0.0);
            let card_min_h = (avail_h - 12.0).clamp(420.0, 540.0);
            let top_pad = ((avail_h - card_min_h) * 0.2).clamp(2.0, 12.0);

            ui.add_space(top_pad);
            ui.horizontal_top(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }

                let left_w = (split_w * 0.44).floor().max(240.0);
                let right_w = (split_w - left_w).max(320.0);

                // Unified Split Card Container
                Frame::new()
                    .fill(Palette::CARD)
                    .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
                    .shadow(Shadow {
                        offset: [0, 2],
                        blur: 8,
                        spread: 0,
                        color: Palette::CARD_SHADOW,
                    })
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(split_w);
                        ui.set_min_height(card_min_h);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;

                            // Left Panel (~44%): Deep-Slate Gradient Brand Showcase
                            render_brand_split_panel(ui, left_w, card_min_h, logo, loc);

                            // Right Panel (~56%): Auth Surface
                            ui.allocate_ui_with_layout(
                                vec2(right_w, card_min_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    Frame::new()
                                        .fill(Palette::CARD)
                                        .corner_radius(CornerRadius {
                                            nw: 0,
                                            sw: 0,
                                            ne: 12,
                                            se: 12,
                                        })
                                        .inner_margin(Margin::symmetric(24, 18))
                                        .show(ui, |ui| {
                                            let inner_w = (right_w - 48.0).max(260.0);
                                            ui.set_width(inner_w);
                                            ui.set_min_height((card_min_h - 36.0).max(340.0));
                                            render_auth_right_panel(
                                                ui,
                                                &mut model.account_form,
                                                &mut model.oidc_error,
                                                locked,
                                                oidc_pending,
                                                &resend_label,
                                                can_resend,
                                                &pending_web_login_url,
                                                loc,
                                                actions,
                                            );
                                        });
                                },
                            );
                        });
                    });
            });
            ui.add_space(10.0);
        });
}

fn paint_vertical_gradient(
    ui: &Ui,
    rect: Rect,
    top: Color32,
    bottom: Color32,
    radius: CornerRadius,
) {
    ui.painter().rect_filled(rect, radius, bottom);
    let steps = 28;
    let strip_h = rect.height() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let lerp = |a: u8, b: u8| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        let color = Color32::from_rgb(
            lerp(top.r(), bottom.r()),
            lerp(top.g(), bottom.g()),
            lerp(top.b(), bottom.b()),
        );
        let y0 = rect.top() + i as f32 * strip_h;
        let y1 = if i + 1 == steps {
            rect.bottom()
        } else {
            y0 + strip_h + 0.6
        };
        let strip = Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1));
        let strip_radius = if i == 0 {
            CornerRadius {
                nw: radius.nw,
                ne: radius.ne,
                sw: 0,
                se: 0,
            }
        } else if i + 1 == steps {
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: radius.sw,
                se: radius.se,
            }
        } else {
            CornerRadius::ZERO
        };
        ui.painter().rect_filled(strip, strip_radius, color);
    }
    let accent_bar = Rect::from_min_size(
        pos2(rect.left() + 24.0, rect.top() + 18.0),
        vec2(36.0, 3.0),
    );
    ui.painter()
        .rect_filled(accent_bar, CornerRadius::same(2), Palette::BRAND_DARK_ACCENT);
}

fn render_brand_split_panel(
    ui: &mut Ui,
    width: f32,
    min_height: f32,
    logo: Option<&TextureHandle>,
    loc: Locale,
) {
    let left_radius = CornerRadius {
        nw: 12,
        sw: 12,
        ne: 0,
        se: 0,
    };

    ui.allocate_ui_with_layout(
        vec2(width, min_height),
        Layout::top_down(Align::LEFT),
        |ui| {
            let panel_rect = Rect::from_min_size(ui.cursor().min, vec2(width, min_height));
            paint_vertical_gradient(
                ui,
                panel_rect,
                Palette::BRAND_DARK_TOP,
                Palette::BRAND_DARK_BOTTOM,
                left_radius,
            );

            Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(Margin {
                    left: 24,
                    right: 22,
                    top: 30,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    let inner_w = (width - 46.0).max(180.0);
                    ui.set_width(inner_w);
                    ui.set_min_height((min_height - 50.0).max(320.0));

                    // Brand Identity
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if let Some(tex) = logo {
                            ui.add(Image::new((tex.id(), vec2(38.0, 38.0))));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new("Korvexor Gateway")
                                    .size(16.0)
                                    .strong()
                                    .color(Palette::BRAND_DARK_INK),
                            );
                            ui.label(
                                RichText::new(loc.t(
                                    "低延迟直连 · api.korvexor.cn",
                                    "Direct Route · api.korvexor.cn",
                                ))
                                .size(11.5)
                                .color(Palette::BRAND_DARK_ACCENT),
                            );
                        });
                    });

                    ui.add_space(18.0);

                    ui.add(
                        Label::new(
                            RichText::new(loc.t(
                                "一站式接入你的\nAI 编程工具",
                                "One Gateway for All Your\nAI Coding Tools",
                            ))
                            .size(20.5)
                            .strong()
                            .color(Palette::BRAND_DARK_INK),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        Label::new(
                            RichText::new(loc.t(
                                "统一管理密钥、路由与客户端配置，开箱即用。",
                                "Manage keys, routing, and client configs from one place.",
                            ))
                            .size(12.0)
                            .color(Palette::BRAND_DARK_MUTED),
                        )
                        .wrap(),
                    );

                    ui.add_space(18.0);

                    // 3 Clean Value Bullets
                    for (title, desc) in [
                        (
                            loc.t("多工具一键配置", "One-Click Multi-Tool Setup"),
                            "Codex, Claude Code, Cursor, OpenCode",
                        ),
                        (
                            loc.t("含平台额度 · 支持自有 Key", "Platform Credits & Own Keys"),
                            loc.t(
                                "7天体验卡与月卡开箱即用，支持绑定自有模型 Key",
                                "7-Day Pass & monthly tiers ready out of the box, plus your own model keys",
                            ),
                        ),
                        (
                            loc.t("签名自动更新", "Signed Auto-Updates"),
                            loc.t(
                                "官方签名安全更新，长对话自动省 Token",
                                "Signed updates with automatic token savings",
                            ),
                        ),
                    ] {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new("●")
                                    .size(8.5)
                                    .color(Palette::BRAND_DARK_ACCENT),
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new(title)
                                        .size(12.5)
                                        .strong()
                                        .color(Palette::BRAND_DARK_INK),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(desc)
                                            .size(11.5)
                                            .color(Palette::BRAND_DARK_MUTED),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                        ui.add_space(10.0);
                    }

                    // Bottom Security Footer
                    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(loc.t(
                                    "凭据由系统加密安全保存，仅写入对应工具配置",
                                    "Credentials are encrypted by your OS and written only to tool configs.",
                                ))
                                .size(11.0)
                                .color(Palette::BRAND_DARK_MUTED),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                        let line_rect = ui.available_rect_before_wrap();
                        ui.painter().line_segment(
                            [
                                pos2(line_rect.left(), line_rect.bottom()),
                                pos2(line_rect.right(), line_rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, Palette::BRAND_DARK_BORDER),
                        );
                    });
                });
        },
    );
}

fn styled_auth_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    password: bool,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        ui.scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.bg_fill = Palette::CARD;
            w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
            w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::SLATE_600);
            w.active.bg_stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
            ui.add_sized(
                vec2(ui.available_width(), 34.0),
                TextEdit::singleline(value)
                    .password(password)
                    .hint_text(RichText::new(hint).color(Palette::PLACEHOLDER))
                    .margin(Margin::symmetric(11, 7)),
            )
        })
        .inner
    })
    .inner
}

#[allow(clippy::too_many_arguments)]
fn render_auth_right_panel(
    ui: &mut Ui,
    form: &mut crate::ui::model::AccountFormState,
    oidc_error: &mut Option<String>,
    locked: bool,
    oidc_pending: bool,
    resend_label: &str,
    can_resend: bool,
    pending_web_login_url: &str,
    loc: Locale,
    actions: &mut Vec<UiAction>,
) {
    let title = match form.panel {
        AccountPanel::Verify => loc.t("验证邮箱", "Verify Email"),
        AccountPanel::Register => loc.t("创建账号", "Create Account"),
        AccountPanel::Login | AccountPanel::Profile => loc.t("登录账号", "Sign In"),
    };
    ui.label(RichText::new(title).size(17.5).strong().color(Palette::INK));
    ui.add_space(3.0);
    let subtitle = match form.panel {
        AccountPanel::Verify => loc.t(
            "输入邮件中的 6 位验证码以完成注册",
            "Enter the 6-digit code sent to your email",
        ),
        AccountPanel::Register => loc.t(
            "注册后可兑换 7天体验卡 / 月卡，一键配置客户端",
            "Redeem a 7-Day Pass or monthly code and configure clients in one click",
        ),
        AccountPanel::Login | AccountPanel::Profile => loc.t(
            "登录后自动配置客户端，随时查看剩余额度",
            "Auto-configure clients and track remaining quota after sign-in",
        ),
    };
    ui.label(RichText::new(subtitle).size(12.0).color(Palette::INK_SUB));

    if form.show_tabs() {
        ui.add_space(12.0);

        // Segmented Login / Register Tabs
        Frame::new()
            .fill(Palette::SURFACE_2)
            .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(3))
            .show(ui, |ui| {
                let tab_w = (ui.available_width() - 4.0) / 2.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui
                        .add_enabled_ui(!locked && !oidc_pending, |ui| {
                            tab_button(
                                ui,
                                loc.t("登录", "Sign In"),
                                form.panel == AccountPanel::Login,
                                tab_w,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Login));
                    }
                    if ui
                        .add_enabled_ui(!locked && !oidc_pending, |ui| {
                            tab_button(
                                ui,
                                loc.t("注册", "Register"),
                                form.panel == AccountPanel::Register,
                                tab_w,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Register));
                    }
                });
            });

        ui.add_space(12.0);

        // Prominent Full-Width Primary Browser OIDC Button
        if oidc_pending {
            Frame::new()
                .fill(Palette::ACCENT_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(loc.t(
                                "等待浏览器完成授权…",
                                "Waiting for browser authorization…",
                            ))
                            .size(12.5)
                            .strong()
                            .color(Palette::ACCENT_INK),
                        );
                    });
                    ui.add_space(7.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                        if accent_soft_button(
                            ui,
                            loc.t("重新打开浏览器", "Reopen Browser"),
                            Some(vec2(0.0, 26.0)),
                            12.0,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::ReopenOidcBrowser);
                        }
                        if secondary_button(
                            ui,
                            loc.t("取消", "Cancel"),
                            Some(vec2(64.0, 26.0)),
                            12.0,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::CancelOidcLogin);
                        }
                    });
                });
        } else {
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked, |ui| {
                    primary_button(
                        ui,
                        loc.t("浏览器一键登录", "Sign in with Browser"),
                        Some(vec2(full_w, 36.0)),
                        13.0,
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

        if let Some(oidc_err) = oidc_error.clone() {
            ui.add_space(8.0);
            Frame::new()
                .fill(Palette::ERR_BG)
                .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let text_w = (ui.available_width() - 28.0).max(140.0);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(&oidc_err)
                                            .size(12.0)
                                            .color(Palette::ERR_INK),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if quiet_button(ui, "✕", 11.5).clicked() {
                                *oidc_error = None;
                            }
                        });
                    });
                });
        }

        ui.add_space(10.0);
        labeled_divider(ui, loc.t("或使用邮箱账号", "or continue with email"));
        ui.add_space(8.0);
    } else {
        ui.add_space(12.0);
    }

    if !form.error.is_empty() {
        Frame::new()
            .fill(Palette::ERR_BG)
            .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(11, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    Label::new(
                        RichText::new(&form.error)
                            .size(12.0)
                            .color(Palette::ERR_INK),
                    )
                    .wrap(),
                );
            });
        ui.add_space(8.0);
    }

    match form.panel {
        AccountPanel::Login => {
            ui.label(
                RichText::new(loc.t("邮箱", "Email"))
                    .size(12.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(4.0);
            let email_resp = styled_auth_input(
                ui,
                &mut form.login_email,
                "you@example.com",
                false,
                !locked && !oidc_pending,
            );
            if email_resp.changed() {
                form.error.clear();
            }

            ui.add_space(10.0);
            ui.label(
                RichText::new(loc.t("密码", "Password"))
                    .size(12.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(4.0);
            let pw_resp = styled_auth_input(
                ui,
                &mut form.login_password,
                loc.t("请输入密码", "Enter password"),
                true,
                !locked && !oidc_pending,
            );
            let enter = pw_resp.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && !locked
                && !oidc_pending;

            if let Some(msg) = &form.turnstile_message {
                let url = form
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
                ui.add_space(8.0);
                Frame::new()
                    .fill(Palette::WARN_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(msg).size(12.0).color(Palette::WARN_INK))
                                .wrap(),
                        );
                        ui.add_space(6.0);
                        if ui
                            .add_enabled_ui(!locked, |ui| {
                                accent_soft_button(
                                    ui,
                                    loc.t("网页登录 ↗", "Web Sign In ↗"),
                                    Some(vec2(0.0, 28.0)),
                                    12.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenExternal(url));
                        }
                    });
            }

            ui.add_space(14.0);
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                    secondary_button(
                        ui,
                        loc.t("邮箱登录", "Sign in with Email"),
                        Some(vec2(full_w, 34.0)),
                        12.5,
                    )
                })
                .inner
                .clicked()
                || enter
            {
                actions.push(UiAction::SubmitLogin {
                    email: form.login_email.clone(),
                    password: form.login_password.clone(),
                });
            }
        }

        AccountPanel::Register => {
            ui.label(
                RichText::new(loc.t("邮箱", "Email"))
                    .size(12.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(4.0);
            let email_resp = styled_auth_input(
                ui,
                &mut form.register_email,
                "you@example.com",
                false,
                !locked && !oidc_pending,
            );
            if email_resp.changed() {
                form.error.clear();
            }

            ui.add_space(9.0);
            ui.label(
                RichText::new(loc.t("密码", "Password"))
                    .size(12.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(4.0);
            let pw_resp = styled_auth_input(
                ui,
                &mut form.register_password,
                loc.t("至少 8 位密码", "At least 8 characters"),
                true,
                !locked && !oidc_pending,
            );
            let enter = pw_resp.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && !locked
                && !oidc_pending;

            if form.email_exists {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(loc.t("该邮箱已注册，", "Email already registered. "))
                            .size(12.0)
                            .color(Palette::INK_SUB),
                    );
                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            link_button(ui, loc.t("去登录 →", "Sign in →"), 12.0)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchRegisterToLogin);
                    }
                });
            }

            ui.add_space(9.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                let cb = ui
                    .add_enabled_ui(!locked && !oidc_pending, |ui| {
                        ui.checkbox(
                            &mut form.register_terms_accepted,
                            RichText::new(loc.t("我已阅读并同意", "I agree to the"))
                                .size(12.0)
                                .color(Palette::INK_SUB),
                        )
                    })
                    .inner;
                if cb.changed() && form.register_terms_accepted {
                    form.error.clear();
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        link_button(ui, loc.t("《服务条款》", "Terms"), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(TERMS_URL.to_owned()));
                }
                ui.label(
                    RichText::new(loc.t("和", "and"))
                        .size(12.0)
                        .color(Palette::INK_SUB),
                );
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        link_button(ui, loc.t("《隐私政策》", "Privacy Policy"), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(PRIVACY_URL.to_owned()));
                }
            });

            ui.add_space(12.0);
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                    secondary_button(
                        ui,
                        loc.t("注册并发送验证码", "Register & Send Code"),
                        Some(vec2(full_w, 34.0)),
                        12.5,
                    )
                })
                .inner
                .clicked()
                || enter
            {
                actions.push(UiAction::SubmitRegister {
                    email: form.register_email.clone(),
                    password: form.register_password.clone(),
                    terms_accepted: form.register_terms_accepted,
                });
            }
        }

        AccountPanel::Verify => {
            let sent_text = if loc.is_en() {
                format!("Verification code sent to {}", form.verify_email)
            } else {
                format!("验证码已发送至 {}", form.verify_email)
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(RichText::new(&sent_text).size(12.0).color(Palette::INK_SUB));
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        link_button(ui, loc.t("修改邮箱", "Change Email"), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
                }
            });

            ui.add_space(12.0);
            ui.label(
                RichText::new(loc.t("6 位验证码", "6-Digit Code"))
                    .size(12.5)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(4.0);
            let code_resp = ui
                .add_enabled_ui(!locked, |ui| {
                    ui.scope(|ui| {
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.bg_fill = Palette::CARD;
                        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
                        w.active.bg_stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
                        ui.add_sized(
                            vec2(ui.available_width(), 38.0),
                            TextEdit::singleline(&mut form.verify_code)
                                .font(FontId::monospace(18.0))
                                .hint_text(RichText::new("000000").color(Palette::PLACEHOLDER))
                                .char_limit(6)
                                .margin(Margin::symmetric(12, 8)),
                        )
                    })
                    .inner
                })
                .inner;
            let enter =
                code_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;

            ui.add_space(8.0);
            let hint_display = if form.verify_hint.trim().is_empty()
                || form.verify_hint == "未收到验证码？"
            {
                loc.t("未收到验证码？", "Didn't receive the code?")
            } else {
                form.verify_hint.as_str()
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(RichText::new(hint_display).size(12.0).color(Palette::MUTED));
                if ui
                    .add_enabled_ui(can_resend, |ui| link_button(ui, resend_label, 12.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::ResendCode);
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(
                            ui,
                            loc.t("验证登录", "Verify & Sign In"),
                            Some(vec2(128.0, 34.0)),
                            12.5,
                        )
                    })
                    .inner
                    .clicked()
                    || enter
                {
                    actions.push(UiAction::SubmitVerify {
                        code: form.verify_code.clone(),
                    });
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(
                            ui,
                            loc.t("返回", "Back"),
                            Some(vec2(80.0, 34.0)),
                            12.5,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
                }
            });
        }

        AccountPanel::Profile => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn render_signed_in_profile(
    ui: &mut Ui,
    profile_view: &crate::ui::model::AccountProfileView,
    cdk_redeem: &mut crate::ui::model::CdkRedeemState,
    locked: bool,
    sandbox: bool,
    pending_logout_confirm: bool,
    console_url: &str,
    upgrade_url: &str,
    redeem_url: &str,
    loc: Locale,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    let content_w = avail_w.min(940.0);
    let side_pad = ((avail_w - content_w) * 0.5).max(0.0);

    ui.horizontal_top(|ui| {
        if side_pad > 0.0 {
            ui.add_space(side_pad);
        }

        ui.allocate_ui_with_layout(
            vec2(content_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(content_w);

                // 1. Identity Hero Card
                card_frame()
                    .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                    .inner_margin(Margin::symmetric(18, 15))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // Avatar Badge + Online Dot
                            let initial = profile_view
                                .email
                                .chars()
                                .next()
                                .filter(|c| c.is_alphanumeric())
                                .map(|c| c.to_ascii_uppercase().to_string())
                                .unwrap_or_else(|| "K".to_owned());
                            let (avatar_rect, _) =
                                ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                avatar_rect.center(),
                                21.0,
                                Palette::ACCENT,
                            );
                            let galley = ui.fonts(|f| {
                                f.layout_no_wrap(
                                    initial,
                                    FontId::proportional(17.5),
                                    Color32::WHITE,
                                )
                            });
                            ui.painter().galley(
                                pos2(
                                    avatar_rect.center().x - galley.size().x * 0.5,
                                    avatar_rect.center().y - galley.size().y * 0.5,
                                ),
                                galley,
                                Color32::WHITE,
                            );
                            let dot_center =
                                pos2(avatar_rect.center().x + 14.5, avatar_rect.center().y + 14.5);
                            ui.painter().circle_filled(dot_center, 6.0, Palette::CARD);
                            ui.painter()
                                .circle_filled(dot_center, 4.3, Palette::OK_DOT);

                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&profile_view.email)
                                            .size(15.5)
                                            .strong()
                                            .color(Palette::INK),
                                    );
                                    let (pill_bg, pill_border, pill_fg) = if profile_view.quota_warn
                                    {
                                        (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
                                    } else {
                                        (
                                            Palette::ACCENT_SOFT,
                                            Palette::ACCENT_BORDER,
                                            Palette::ACCENT_INK,
                                        )
                                    };
                                    pill_chip(ui, &profile_view.tier, pill_bg, pill_border, pill_fg);
                                });
                                let ws_text = if loc.is_en() {
                                    format!("Workspace: {}", profile_view.workspace)
                                } else {
                                    format!("工作区：{}", profile_view.workspace)
                                };
                                ui.label(
                                    RichText::new(ws_text)
                                        .size(12.0)
                                        .color(Palette::INK_SUB),
                                );
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if !pending_logout_confirm
                                    && ui
                                        .add_enabled_ui(!locked, |ui| {
                                            danger_button(
                                                ui,
                                                loc.t("退出登录", "Sign Out"),
                                                Some(vec2(0.0, 30.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                {
                                    actions.push(UiAction::RequestConfirm(InlineConfirm::Logout));
                                }
                                if ui
                                    .add_enabled_ui(!locked, |ui| {
                                        secondary_button(
                                            ui,
                                            loc.t("刷新", "Refresh"),
                                            Some(vec2(0.0, 30.0)),
                                            12.5,
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    actions.push(UiAction::RefreshAccount(true));
                                }
                            });
                        });

                        if pending_logout_confirm {
                            ui.add_space(10.0);
                            let (confirmed, cancelled) = inline_confirm_strip(
                                ui,
                                loc.t("确认退出当前账号？", "Sign out of this account?"),
                                loc.t(
                                    "退出登录不会删除本机已写入的客户端配置。",
                                    "Signing out will not remove local client configurations.",
                                ),
                                loc.t("确认退出", "Sign Out"),
                                !locked,
                                loc,
                            );
                            if confirmed {
                                actions.push(UiAction::ExecuteConfirm(InlineConfirm::Logout));
                            } else if cancelled {
                                actions.push(UiAction::CancelConfirm);
                            }
                        }
                    });

                ui.add_space(10.0);

                // 2. Three High-Impact KPI Cards + Quota Meter
                card_frame()
                    .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                    .inner_margin(Margin::symmetric(18, 15))
                    .show(ui, |ui| {
                        let inner_w = ui.available_width();
                        ui.set_width(inner_w);

                        let gap = 10.0;
                        let col_w = ((inner_w - gap * 2.0) / 3.0).floor().max(140.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            kpi_stat_card(
                                ui,
                                loc.t("剩余额度与有效期", "Quota & Expiry"),
                                &profile_view.quota_value,
                                &profile_view.quota_sub,
                                if profile_view.quota_warn {
                                    Palette::WARN_INK
                                } else {
                                    Palette::ACCENT_INK
                                },
                                col_w,
                            );
                            kpi_stat_card(
                                ui,
                                loc.t("近 30 天已省额度", "30-Day Saved"),
                                &profile_view.saved_value,
                                &profile_view.saved_sub,
                                Palette::OK_INK,
                                col_w,
                            );
                            kpi_stat_card(
                                ui,
                                loc.t("已配置工具数", "Configured Tools"),
                                &profile_view.configured_value,
                                &profile_view.configured_sub,
                                Palette::INK,
                                col_w,
                            );
                        });

                        if let Some(meter) = &profile_view.trial_meter {
                            ui.add_space(10.0);
                            Frame::new()
                                .fill(Palette::CANVAS)
                                .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
                                .corner_radius(CornerRadius::same(9))
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(loc.t(
                                                "平台可用额度",
                                                "Platform Quota Remaining",
                                            ))
                                            .size(12.5)
                                            .color(Palette::INK_SUB),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(&meter.text)
                                                        .size(13.0)
                                                        .strong()
                                                        .color(Palette::INK),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(5.0);
                                    progress_bar(ui, meter.percent, meter.warn);
                                });
                        }
                    });

                ui.add_space(10.0);

                // 3. Compact Inline「兑换卡密」Strip + Quick Console / Plan Management Links
                card_frame()
                    .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                    .inner_margin(Margin::symmetric(18, 15))
                    .show(ui, |ui| {
                        let inner_w = ui.available_width();
                        ui.set_width(inner_w);

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                            ui.label(
                                RichText::new(loc.t("兑换卡密", "Redeem Activation Code"))
                                    .size(14.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.label(
                                RichText::new(loc.t(
                                    "输入 7天体验卡 / 月卡激活码，即时开通或续期",
                                    "Enter a 7-Day Pass or monthly code to activate or renew",
                                ))
                                .size(12.0)
                                .color(Palette::MUTED),
                            );
                        });

                        ui.add_space(9.0);

                        let cdk_locked = locked || cdk_redeem.busy;
                        let input_non_empty = !cdk_redeem.code_input.trim().is_empty();
                        let validation = validate_cdk_code(&cdk_redeem.code_input);
                        let can_submit = !cdk_locked && validation.is_ok();
                        let btn_label = if cdk_redeem.busy {
                            loc.t("兑换中…", "Redeeming…")
                        } else {
                            loc.t("兑换", "Redeem")
                        };

                        let mut submit_now = false;
                        let paste_btn_w = if loc.is_en() { 76.0 } else { 72.0 };
                        let redeem_btn_w = if loc.is_en() { 88.0 } else { 76.0 };
                        let input_w =
                            (ui.available_width() - paste_btn_w - redeem_btn_w - 16.0).max(160.0);

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let resp = ui
                                .add_enabled_ui(!cdk_locked, |ui| {
                                    Frame::new()
                                        .fill(Palette::SURFACE)
                                        .stroke(Stroke::new(1.0_f32, Palette::CODE_BORDER))
                                        .corner_radius(CornerRadius::same(7))
                                        .inner_margin(Margin::symmetric(2, 1))
                                        .show(ui, |ui| {
                                            ui.add_sized(
                                                vec2((input_w - 6.0).max(140.0), 32.0),
                                                TextEdit::singleline(&mut cdk_redeem.code_input)
                                                    .frame(false)
                                                    .font(FontId::monospace(13.5))
                                                    .hint_text(loc.t(
                                                        "输入或粘贴激活码，例如 KXV-XXXX-XXXX-XXXX",
                                                        "Enter or paste code, e.g. KXV-XXXX-XXXX-XXXX",
                                                    ))
                                                    .char_limit(64)
                                                    .margin(Margin::symmetric(10, 6)),
                                            )
                                        })
                                        .inner
                                })
                                .inner;
                            if resp.changed() {
                                cdk_redeem.feedback_err = None;
                            }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(Key::Enter))
                                && can_submit
                            {
                                submit_now = true;
                            }

                            if ui
                                .add_enabled_ui(!cdk_locked, |ui| {
                                    secondary_button(
                                        ui,
                                        loc.t("粘贴", "Paste"),
                                        Some(vec2(paste_btn_w, 34.0)),
                                        12.5,
                                    )
                                    .on_hover_text(loc.t(
                                        "从剪贴板自动识别并填入 KXV- 激活码",
                                        "Auto-detect and paste a KXV- code from clipboard",
                                    ))
                                })
                                .inner
                                .clicked()
                            {
                                if let Some(raw) = read_clipboard_text()
                                    && let Some(extracted) = extract_cdk_code_from_text(&raw)
                                {
                                    cdk_redeem.code_input = extracted;
                                    cdk_redeem.feedback_err = None;
                                } else {
                                    cdk_redeem.feedback_err = Some(
                                        loc.t(
                                            "剪贴板中未检测到有效激活码，请先复制后再试",
                                            "No valid activation code found in clipboard.",
                                        )
                                        .into(),
                                    );
                                }
                            }

                            if ui
                                .add_enabled_ui(can_submit, |ui| {
                                    primary_button(
                                        ui,
                                        btn_label,
                                        Some(vec2(redeem_btn_w, 34.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                submit_now = true;
                            }
                        });

                        if submit_now {
                            actions.push(UiAction::RedeemCdk);
                        }

                        ui.add_space(5.0);
                        if input_non_empty {
                            match &validation {
                                Ok(normalized) => {
                                    let ok_text = if loc.is_en() {
                                        format!("✓ Ready to redeem: {normalized}")
                                    } else {
                                        format!("✓ 格式有效 · 将提交：{normalized}")
                                    };
                                    ui.label(
                                        RichText::new(ok_text).size(11.5).color(Palette::OK_INK),
                                    );
                                }
                                Err(err) => {
                                    ui.label(
                                        RichText::new(err).size(11.5).color(Palette::WARN_INK),
                                    );
                                }
                            }
                        } else if sandbox {
                            ui.label(
                                RichText::new(loc.t(
                                    "沙盒演示码：输入 KXV-SANDBOX-PRO 模拟升级旗舰月卡，输入 KXV-FORBIDDEN 模拟权限提示。",
                                    "Sandbox demo codes: KXV-SANDBOX-PRO (Max Monthly) or KXV-FORBIDDEN (403 error).",
                                ))
                                .size(11.5)
                                .color(Palette::MUTED),
                            );
                        } else {
                            ui.label(
                                RichText::new(loc.t(
                                    "支持直接粘贴订单内容，自动提取 KXV- 激活码并忽略空格大小写。",
                                    "Paste order text directly — KXV- codes are detected automatically.",
                                ))
                                .size(11.5)
                                .color(Palette::MUTED),
                            );
                        }

                        if let Some(ok_msg) = &cdk_redeem.feedback_ok {
                            ui.add_space(8.0);
                            Frame::new()
                                .fill(Palette::OK_BG)
                                .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.allocate_ui_with_layout(
                                        vec2(ui.available_width(), 38.0),
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if primary_button(
                                                ui,
                                                loc.t("去配置", "Configure"),
                                                Some(vec2(84.0, 28.0)),
                                                12.0,
                                            )
                                            .clicked()
                                            {
                                                actions.push(UiAction::Navigate(
                                                    WorkspaceRoute::Clients,
                                                ));
                                            }
                                            ui.add_space(8.0);
                                            let left_w = ui.available_width().max(120.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(left_w, 36.0),
                                                Layout::top_down(Align::LEFT),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(loc.t(
                                                            "✓ 激活 / 续期成功",
                                                            "✓ Activated / Renewed",
                                                        ))
                                                        .size(12.5)
                                                        .strong()
                                                        .color(Palette::OK_INK),
                                                    );
                                                    ui.add(
                                                        Label::new(
                                                            RichText::new(ok_msg)
                                                                .size(11.5)
                                                                .color(Palette::INK_SUB),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(ok_msg);
                                                },
                                            );
                                        },
                                    );
                                });
                        }

                        if let Some(warn_msg) = &cdk_redeem.feedback_warn {
                            ui.add_space(7.0);
                            Frame::new()
                                .fill(Palette::WARN_BG)
                                .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(11, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(warn_msg)
                                                .size(12.0)
                                                .color(Palette::WARN_INK),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        if let Some(err_msg) = &cdk_redeem.feedback_err {
                            ui.add_space(7.0);
                            Frame::new()
                                .fill(Palette::ERR_BG)
                                .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(11, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(err_msg)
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
                                .add_enabled_ui(!locked, |ui| {
                                    accent_soft_button(
                                        ui,
                                        loc.t("打开控制台 ↗", "Open Console ↗"),
                                        Some(vec2(0.0, 30.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenExternal(console_url.to_owned()));
                            }
                            if ui
                                .add_enabled_ui(!locked, |ui| {
                                    secondary_button(
                                        ui,
                                        loc.t("管理套餐 / 绑自有 Key ↗", "Manage Plan / Own Key ↗"),
                                        Some(vec2(0.0, 30.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenExternal(upgrade_url.to_owned()));
                            }
                            if ui
                                .add_enabled_ui(!locked, |ui| {
                                    quiet_button(
                                        ui,
                                        loc.t("网页兑换 ↗", "Web Redeem ↗"),
                                        12.0,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::OpenExternal(redeem_url.to_owned()));
                            }
                        });
                    });
            },
        );
    });
    ui.add_space(10.0);
}
