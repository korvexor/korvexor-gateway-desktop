use crate::ui::components::{
    accent_soft_button, card_frame, danger_button, horizontal_divider, inline_confirm_strip,
    labeled_divider, link_button, pill_chip, primary_button, profile_stat_card, progress_bar,
    quiet_button, secondary_button, tab_button,
};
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
    let locked = model.busy || model.account_loading;
    let oidc_pending = model.oidc_pending;
    let profile_view = model.account_profile_view();
    let resend_label = model.resend_button_label();
    let can_resend = model.can_resend_code();
    let console_url = model.console_url();
    let upgrade_url = model.profile_upgrade_url();
    let pending_web_login_url = model.pending_web_login_url.clone();
    let pending_logout_confirm = matches!(model.pending_confirm, Some(InlineConfirm::Logout));

    if model.account_form.panel == AccountPanel::Profile {
        render_signed_in_profile(
            ui,
            &profile_view,
            locked,
            pending_logout_confirm,
            &console_url,
            &upgrade_url,
            actions,
        );
        return;
    }

    ScrollArea::vertical()
        .id_salt("account_split_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let avail_h = ui.available_height();
            let split_w = avail_w.min(940.0).max(580.0_f32.min(avail_w));
            let side_pad = ((avail_w - split_w) * 0.5).max(0.0);
            let card_min_h = (avail_h - 16.0).clamp(470.0, 560.0);
            let top_pad = ((avail_h - card_min_h) * 0.35).clamp(4.0, 22.0);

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
                            render_brand_split_panel(ui, left_w, card_min_h, logo);

                            // Right Panel (~56%): Spacious Auth Surface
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
                                        .inner_margin(Margin::symmetric(28, 26))
                                        .show(ui, |ui| {
                                            let inner_w = (right_w - 56.0).max(260.0);
                                            ui.set_width(inner_w);
                                            ui.set_min_height((card_min_h - 52.0).max(360.0));
                                            render_auth_right_panel(
                                                ui,
                                                &mut model.account_form,
                                                locked,
                                                oidc_pending,
                                                &resend_label,
                                                can_resend,
                                                &pending_web_login_url,
                                                actions,
                                            );
                                        });
                                },
                            );
                        });
                    });
            });
            ui.add_space(12.0);
        });
}

fn paint_vertical_gradient(ui: &Ui, rect: Rect, top: Color32, bottom: Color32, radius: CornerRadius) {
    // Base rounded clip fill
    ui.painter().rect_filled(rect, radius, bottom);
    let steps = 28;
    let strip_h = rect.height() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let lerp = |a: u8, b: u8| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t).round().clamp(0.0, 255.0) as u8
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
    // Subtle cyan top accent bar on brand edge
    let accent_bar = Rect::from_min_size(
        pos2(rect.left() + 26.0, rect.top() + 22.0),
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
                    left: 26,
                    right: 24,
                    top: 38,
                    bottom: 24,
                })
                .show(ui, |ui| {
                    let inner_w = (width - 50.0).max(180.0);
                    ui.set_width(inner_w);
                    ui.set_min_height((min_height - 62.0).max(340.0));

                    // Brand Identity
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if let Some(tex) = logo {
                            ui.add(Image::new((tex.id(), vec2(40.0, 40.0))));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new("Korvexor Gateway")
                                    .size(16.5)
                                    .strong()
                                    .color(Palette::BRAND_DARK_INK),
                            );
                            ui.label(
                                RichText::new("国内直连 · api.korvexor.cn")
                                    .size(11.5)
                                    .color(Palette::BRAND_DARK_ACCENT),
                            );
                        });
                    });

                    ui.add_space(24.0);

                    ui.add(
                        Label::new(
                            RichText::new("一站式接入你的\nAI 编程工具")
                                .size(22.0)
                                .strong()
                                .color(Palette::BRAND_DARK_INK),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.add(
                        Label::new(
                            RichText::new("统一管理密钥、路由与客户端配置，开箱即用。")
                                .size(12.5)
                                .color(Palette::BRAND_DARK_MUTED),
                        )
                        .wrap(),
                    );

                    ui.add_space(24.0);

                    // 3 Clean Value Bullets
                    for (title, desc) in [
                        ("多工具一键配置", "Codex、Claude Code、Cursor、OpenCode"),
                        ("托管 / BYOK 灵活路由", "体验卡、月卡 CDK 或绑定自有上游 Key"),
                        ("签名自动更新", "Ed25519 双重校验，长对话自动省 Token"),
                    ] {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new("●")
                                    .size(8.5)
                                    .color(Palette::BRAND_DARK_ACCENT),
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new(title)
                                        .size(13.0)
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
                        ui.add_space(13.0);
                    }

                    // Bottom Security Footer
                    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                        ui.add(
                            Label::new(
                                RichText::new("账号与桌面端密钥存于系统安全凭据库；CLI 配置文件按最小权限写入本机目录")
                                    .size(11.0)
                                    .color(Palette::BRAND_DARK_MUTED),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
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
                vec2(ui.available_width(), 38.0),
                TextEdit::singleline(value)
                    .password(password)
                    .hint_text(RichText::new(hint).color(Palette::PLACEHOLDER))
                    .margin(Margin::symmetric(12, 9)),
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
    locked: bool,
    oidc_pending: bool,
    resend_label: &str,
    can_resend: bool,
    pending_web_login_url: &str,
    actions: &mut Vec<UiAction>,
) {
    let title = match form.panel {
        AccountPanel::Verify => "验证邮箱",
        AccountPanel::Register => "创建账号",
        AccountPanel::Login | AccountPanel::Profile => "登录账号",
    };
    ui.label(RichText::new(title).size(18.0).strong().color(Palette::INK));
    ui.add_space(4.0);
    let subtitle = match form.panel {
        AccountPanel::Verify => "输入邮件中的 6 位验证码以完成注册",
        AccountPanel::Register => "注册后可兑换体验卡 CDK 或一键配置客户端",
        AccountPanel::Login | AccountPanel::Profile => "同步套餐额度，一键签发配置密钥",
    };
    ui.label(RichText::new(subtitle).size(12.5).color(Palette::INK_SUB));

    if form.show_tabs() {
        ui.add_space(16.0);

        // Crisp Segmented Login / Register Tabs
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
                            tab_button(ui, "登录", form.panel == AccountPanel::Login, tab_w)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Login));
                    }
                    if ui
                        .add_enabled_ui(!locked && !oidc_pending, |ui| {
                            tab_button(ui, "注册", form.panel == AccountPanel::Register, tab_w)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Register));
                    }
                });
            });

        ui.add_space(16.0);

        // Prominent Full-Width Primary Browser OIDC Button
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
                        ui.label(
                            RichText::new("等待浏览器完成授权…")
                                .size(13.0)
                                .strong()
                                .color(Palette::ACCENT_INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary_button(ui, "取消", Some(vec2(62.0, 26.0)), 12.0).clicked()
                            {
                                actions.push(UiAction::CancelOidcLogin);
                            }
                        });
                    });
                });
        } else {
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked, |ui| {
                    primary_button(ui, "浏览器一键登录", Some(vec2(full_w, 40.0)), 13.5)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::StartOidcLogin {
                    post_login_route: None,
                });
            }
        }

        ui.add_space(14.0);
        labeled_divider(ui, "或使用邮箱账号");
        ui.add_space(12.0);
    } else {
        ui.add_space(16.0);
    }

    if !form.error.is_empty() {
        Frame::new()
            .fill(Palette::ERR_BG)
            .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    Label::new(
                        RichText::new(&form.error)
                            .size(12.5)
                            .color(Palette::ERR_INK),
                    )
                    .wrap(),
                );
            });
        ui.add_space(12.0);
    }

    match form.panel {
        AccountPanel::Login => {
            ui.label(RichText::new("邮箱").size(13.0).strong().color(Palette::INK));
            ui.add_space(5.0);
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

            ui.add_space(12.0);
            ui.label(RichText::new("密码").size(13.0).strong().color(Palette::INK));
            ui.add_space(5.0);
            let pw_resp = styled_auth_input(
                ui,
                &mut form.login_password,
                "请输入密码",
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
                ui.add_space(12.0);
                Frame::new()
                    .fill(Palette::WARN_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(msg).size(12.5).color(Palette::WARN_INK))
                                .wrap(),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add_enabled_ui(!locked, |ui| {
                                accent_soft_button(
                                    ui,
                                    "网页登录 ↗",
                                    Some(vec2(0.0, 30.0)),
                                    12.5,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenExternal(url));
                        }
                    });
            }

            ui.add_space(18.0);
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                    secondary_button(ui, "邮箱登录", Some(vec2(full_w, 38.0)), 13.0)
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
            ui.label(RichText::new("邮箱").size(13.0).strong().color(Palette::INK));
            ui.add_space(5.0);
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

            ui.add_space(12.0);
            ui.label(RichText::new("密码").size(13.0).strong().color(Palette::INK));
            ui.add_space(5.0);
            let pw_resp = styled_auth_input(
                ui,
                &mut form.register_password,
                "至少 8 位密码",
                true,
                !locked && !oidc_pending,
            );
            let enter = pw_resp.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && !locked
                && !oidc_pending;

            if form.email_exists {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("该邮箱已注册，").size(12.5).color(Palette::INK_SUB));
                    if ui
                        .add_enabled_ui(!locked, |ui| link_button(ui, "去登录 →", 12.5))
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchRegisterToLogin);
                    }
                });
            }

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                let cb = ui
                    .add_enabled_ui(!locked && !oidc_pending, |ui| {
                        ui.checkbox(
                            &mut form.register_terms_accepted,
                            RichText::new("我已阅读并同意")
                                .size(12.5)
                                .color(Palette::INK_SUB),
                        )
                    })
                    .inner;
                if cb.changed() && form.register_terms_accepted {
                    form.error.clear();
                }
                if ui
                    .add_enabled_ui(!locked, |ui| link_button(ui, "《服务条款》", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(TERMS_URL.to_owned()));
                }
                ui.label(RichText::new("和").size(12.5).color(Palette::INK_SUB));
                if ui
                    .add_enabled_ui(!locked, |ui| link_button(ui, "《隐私政策》", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(PRIVACY_URL.to_owned()));
                }
            });

            ui.add_space(16.0);
            let full_w = ui.available_width();
            if ui
                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                    secondary_button(ui, "注册并发送验证码", Some(vec2(full_w, 38.0)), 13.0)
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
            let sent_text = format!("验证码已发送至 {}", form.verify_email);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(RichText::new(&sent_text).size(12.5).color(Palette::INK_SUB));
                if ui
                    .add_enabled_ui(!locked, |ui| link_button(ui, "修改邮箱", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new("6 位验证码")
                    .size(13.0)
                    .strong()
                    .color(Palette::INK),
            );
            ui.add_space(5.0);
            let code_resp = ui
                .add_enabled_ui(!locked, |ui| {
                    ui.scope(|ui| {
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.bg_fill = Palette::CARD;
                        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
                        w.active.bg_stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
                        ui.add_sized(
                            vec2(ui.available_width(), 42.0),
                            TextEdit::singleline(&mut form.verify_code)
                                .font(FontId::monospace(18.0))
                                .hint_text(RichText::new("000000").color(Palette::PLACEHOLDER))
                                .char_limit(6)
                                .margin(Margin::symmetric(12, 9)),
                        )
                    })
                    .inner
                })
                .inner;
            let enter =
                code_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(
                    RichText::new(&form.verify_hint)
                        .size(12.5)
                        .color(Palette::MUTED),
                );
                if ui
                    .add_enabled_ui(can_resend, |ui| link_button(ui, resend_label, 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::ResendCode);
                }
            });

            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "验证登录", Some(vec2(124.0, 38.0)), 13.0)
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
                        secondary_button(ui, "返回", Some(vec2(82.0, 38.0)), 13.0)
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

fn render_signed_in_profile(
    ui: &mut Ui,
    profile_view: &crate::ui::model::AccountProfileView,
    locked: bool,
    pending_logout_confirm: bool,
    console_url: &str,
    upgrade_url: &str,
    actions: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("account_profile_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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

                        // Identity Hero Card
                        card_frame()
                            .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                            .inner_margin(Margin::symmetric(20, 18))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    // Avatar Badge
                                    let initial = profile_view
                                        .email
                                        .chars()
                                        .next()
                                        .filter(|c| c.is_alphanumeric())
                                        .map(|c| c.to_ascii_uppercase().to_string())
                                        .unwrap_or_else(|| "K".to_owned());
                                    let (avatar_rect, _) =
                                        ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
                                    ui.painter().rect_filled(
                                        avatar_rect,
                                        CornerRadius::same(22),
                                        Palette::ACCENT,
                                    );
                                    let galley = ui.fonts(|f| {
                                        f.layout_no_wrap(
                                            initial,
                                            FontId::proportional(18.0),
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

                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&profile_view.email)
                                                    .size(16.0)
                                                    .strong()
                                                    .color(Palette::INK),
                                            );
                                            pill_chip(
                                                ui,
                                                &profile_view.tier,
                                                Palette::ACCENT_SOFT,
                                                Palette::ACCENT_BORDER,
                                                Palette::ACCENT_INK,
                                            );
                                        });
                                        ui.label(
                                            RichText::new(format!("工作区：{}", profile_view.workspace))
                                                .size(12.5)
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
                                                        "退出登录",
                                                        Some(vec2(0.0, 32.0)),
                                                        12.5,
                                                    )
                                                })
                                                .inner
                                                .clicked()
                                        {
                                            actions.push(UiAction::RequestConfirm(
                                                InlineConfirm::Logout,
                                            ));
                                        }
                                        if ui
                                            .add_enabled_ui(!locked, |ui| {
                                                secondary_button(
                                                    ui,
                                                    "刷新",
                                                    Some(vec2(0.0, 32.0)),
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
                                    ui.add_space(12.0);
                                    let (confirmed, cancelled) = inline_confirm_strip(
                                        ui,
                                        "确认退出当前账号？",
                                        "退出登录不会删除本机已写入的客户端配置。",
                                        "确认退出",
                                        !locked,
                                    );
                                    if confirmed {
                                        actions.push(UiAction::ExecuteConfirm(
                                            InlineConfirm::Logout,
                                        ));
                                    } else if cancelled {
                                        actions.push(UiAction::CancelConfirm);
                                    }
                                }
                            });

                        ui.add_space(12.0);

                        // Account Metrics & Actions Card
                        card_frame()
                            .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
                            .inner_margin(Margin::symmetric(20, 18))
                            .show(ui, |ui| {
                                let inner_w = ui.available_width();
                                ui.set_width(inner_w);

                                let col_w = (inner_w - 12.0) / 2.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    profile_stat_card(ui, "账号邮箱", &profile_view.email, col_w);
                                    profile_stat_card(ui, "工作区", &profile_view.workspace, col_w);
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    profile_stat_card(ui, "当前套餐", &profile_view.tier, col_w);
                                    profile_stat_card(
                                        ui,
                                        "近 30 天用量与省量",
                                        &profile_view.usage_30d,
                                        col_w,
                                    );
                                });

                                if let Some(meter) = &profile_view.trial_meter {
                                    ui.add_space(12.0);
                                    Frame::new()
                                        .fill(Palette::CANVAS)
                                        .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
                                        .corner_radius(CornerRadius::same(9))
                                        .inner_margin(Margin::symmetric(14, 11))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("体验卡余量")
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
                                            ui.add_space(6.0);
                                            progress_bar(ui, meter.percent, meter.warn);
                                        });
                                }

                                ui.add_space(16.0);
                                horizontal_divider(ui);
                                ui.add_space(14.0);

                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(
                                                ui,
                                                "套餐",
                                                Some(vec2(0.0, 32.0)),
                                                12.5,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
                                    }
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            secondary_button(
                                                ui,
                                                "控制台 ↗",
                                                Some(vec2(0.0, 32.0)),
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
                                            quiet_button(ui, "升级 / 绑 Key ↗", 12.5)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        actions.push(UiAction::OpenExternal(upgrade_url.to_owned()));
                                    }
                                });
                            });
                    },
                );
            });
            ui.add_space(12.0);
        });
}
