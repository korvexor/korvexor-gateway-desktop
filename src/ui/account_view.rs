use crate::ui::components::{
    accent_soft_button, card_frame, horizontal_divider, inline_confirm_strip, link_button,
    primary_button, profile_stat_card, progress_bar, quiet_button, secondary_button, tab_button,
};
use crate::ui::model::{
    ACCOUNTS_URL, AccountPanel, AppModel, InlineConfirm, WorkspaceRoute,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{
    Align, CornerRadius, FontId, Frame, Key, Label, Layout, Margin, RichText, ScrollArea, Stroke,
    TextEdit, Ui, vec2,
};

pub(super) fn render_account_view(
    ui: &mut Ui,
    model: &mut AppModel,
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
    let show_back_to_welcome = model.account_opened_from_welcome && !model.account.signed_in;
    let pending_logout_confirm = matches!(model.pending_confirm, Some(InlineConfirm::Logout));

    ScrollArea::vertical()
        .id_salt("account_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let card_w = avail_w.min(540.0);
            let side_pad = ((avail_w - card_w) * 0.5).max(0.0);

            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }

                ui.allocate_ui_with_layout(
                    vec2(card_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(card_w);

                        if show_back_to_welcome {
                            if ui
                                .add_enabled_ui(!locked, |ui| {
                                    quiet_button(ui, "← 返回欢迎页", 12.5)
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::ReturnToWelcome);
                            }
                            ui.add_space(6.0);
                        }

                        card_frame()
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(20))
                            .show(ui, |ui| {
                                let content_width = (card_w - 40.0).max(280.0);
                                ui.set_width(content_width);
                                render_account_card_body(
                                    ui,
                                    &mut model.account_form,
                                    content_width,
                                    locked,
                                    oidc_pending,
                                    pending_logout_confirm,
                                    &profile_view,
                                    &resend_label,
                                    can_resend,
                                    &console_url,
                                    &upgrade_url,
                                    &pending_web_login_url,
                                    actions,
                                );
                            });
                        ui.add_space(12.0);
                    },
                );
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_account_card_body(
    ui: &mut Ui,
    form: &mut crate::ui::model::AccountFormState,
    content_width: f32,
    locked: bool,
    oidc_pending: bool,
    pending_logout_confirm: bool,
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
        let title = match form.panel {
            AccountPanel::Profile => "Korvexor 账号概览",
            AccountPanel::Verify => "验证邮箱地址",
            AccountPanel::Register | AccountPanel::Login => "登录或注册 Korvexor 账号",
        };
        ui.label(
            RichText::new(title)
                .size(16.5)
                .strong()
                .color(Palette::INK),
        );
    });

    if form.show_tabs() {
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new("登录后可兑换体验卡 / 月卡 CDK、一键自动配置全部客户端并查看省量统计。")
                    .size(12.0)
                    .color(Palette::MUTED),
            )
            .wrap(),
        );
        ui.add_space(12.0);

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

        ui.add_space(12.0);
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
                                form.panel == AccountPanel::Register,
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
                            tab_button(ui, "邮箱密码登录", form.panel == AccountPanel::Login, tab_w)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchAccountPanel(AccountPanel::Login));
                    }
                });
            });
    }

    if !form.error.is_empty() {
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
                        RichText::new(&form.error)
                            .size(12.5)
                            .color(Palette::ERR_INK),
                    )
                    .wrap(),
                );
            });
    }

    ui.add_space(14.0);

    match form.panel {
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
                    TextEdit::singleline(&mut form.register_email)
                        .hint_text("you@example.com")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10, 7)),
                )
            });
            ui.add_space(10.0);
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
                        TextEdit::singleline(&mut form.register_password)
                            .password(true)
                            .hint_text("至少 8 位密码")
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 7)),
                    )
                })
                .inner;
            let enter = pw_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;
            ui.add_space(5.0);
            ui.add(
                Label::new(
                    RichText::new("至少 8 位密码，注册后可兑换体验卡或绑定自有 Key")
                        .size(12.0)
                        .color(Palette::MUTED),
                )
                .wrap(),
            );

            if form.email_exists {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("该邮箱已注册，")
                            .size(12.5)
                            .color(Palette::MUTED),
                    );
                    if ui
                        .add_enabled_ui(!locked, |ui| link_button(ui, "直接去登录 →", 12.5))
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchRegisterToLogin);
                    }
                });
            }

            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "发送验证码并注册", Some(vec2(0.0, 34.0)), 13.0)
                    })
                    .inner
                    .clicked()
                    || enter
                {
                    actions.push(UiAction::SubmitRegister {
                        email: form.register_email.clone(),
                        password: form.register_password.clone(),
                    });
                }
            });
        }

        AccountPanel::Verify => {
            let sent_text = format!("验证码已发送至 {}", form.verify_email);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(RichText::new(&sent_text).size(12.5).color(Palette::MUTED));
                if ui
                    .add_enabled_ui(!locked, |ui| link_button(ui, "修改邮箱", 12.5))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::BackToRegister);
                }
            });

            ui.add_space(12.0);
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
                        TextEdit::singleline(&mut form.verify_code)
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

            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "验证并登录", Some(vec2(0.0, 34.0)), 13.0)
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
                    .add_enabled_ui(!locked, |ui| secondary_button(ui, "返回上一步", Some(vec2(0.0, 34.0)), 12.5))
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
                    TextEdit::singleline(&mut form.login_email)
                        .hint_text("you@example.com")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10, 7)),
                )
            });
            ui.add_space(10.0);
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
                        TextEdit::singleline(&mut form.login_password)
                            .password(true)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 7)),
                    )
                })
                .inner;
            let enter = pw_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !locked;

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
                                primary_button(ui, "去网页登录 ↗", Some(vec2(0.0, 30.0)), 12.5)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenExternal(url));
                        }
                    });
            }

            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "登录", Some(vec2(100.0, 34.0)), 13.0)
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
            });
        }

        AccountPanel::Profile => {
            let col_w = (content_width - 10.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                profile_stat_card(ui, "账号邮箱", &profile_view.email, col_w);
                profile_stat_card(ui, "工作区", &profile_view.workspace, col_w);
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                profile_stat_card(ui, "套餐方案", &profile_view.tier, col_w);
                profile_stat_card(ui, "近 30 天用量与省量", &profile_view.usage_30d, col_w);
            });

            if let Some(meter) = &profile_view.trial_meter {
                ui.add_space(12.0);
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("体验卡余量")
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
            horizontal_divider(ui);
            ui.add_space(12.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "套餐与 CDK", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(ui, "打开控制台 ↗", Some(vec2(0.0, 32.0)), 12.5)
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
                if !pending_logout_confirm
                    && ui
                        .add_enabled_ui(!locked, |ui| quiet_button(ui, "退出登录", 12.5))
                        .inner
                        .clicked()
                {
                    actions.push(UiAction::RequestConfirm(InlineConfirm::Logout));
                }
            });

            if pending_logout_confirm {
                ui.add_space(10.0);
                let (confirmed, cancelled) = inline_confirm_strip(
                    ui,
                    "确认退出当前 Korvexor 账号？",
                    "退出登录不会删除本机已写入的客户端配置。",
                    "确认退出",
                    !locked,
                );
                if confirmed {
                    actions.push(UiAction::ExecuteConfirm(InlineConfirm::Logout));
                } else if cancelled {
                    actions.push(UiAction::CancelConfirm);
                }
            }
        }
    }
}
