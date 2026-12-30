use crate::account::extract_cdk_code_from_text;
use crate::ui::components::{
    accent_soft_button, card_frame, format_date_short, horizontal_divider, pill_chip,
    primary_button, progress_bar, quiet_button, secondary_button,
};
use crate::ui::model::{
    AccountPanel, AppModel, BIND_PROVIDER_URL, UPGRADE_URL, WorkspaceRoute, format_number,
    format_percent, format_tier_localized,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, FontId, Frame, Key, Label, Layout, Margin, RichText, Stroke, TextEdit, Ui, vec2};

pub(super) fn render_plan_tab(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    render_plan_summary_card(ui, model, actions);
    ui.add_space(12.0);
    render_cdk_redeem_card(ui, model, actions);
}

fn render_plan_summary_card(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let s = &model.account;
    let loc = model.locale;
    let locked = model.busy || model.account_loading;

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Header row
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(loc.t("当前套餐与额度", "Current Plan & Quota"))
                    .size(15.5)
                    .strong()
                    .color(Palette::INK),
            );
            let tier_text = if !s.signed_in {
                loc.t("未登录", "Signed Out").to_owned()
            } else if let Some(plan) = s
                .subscription_plan_name
                .as_deref()
                .filter(|v| !v.trim().is_empty())
            {
                plan.to_owned()
            } else if s.degraded {
                loc.t("基础模式", "Basic Mode").to_owned()
            } else {
                format_tier_localized(s.tier.as_deref(), loc)
            };
            let (bg, border, fg) = if !s.signed_in {
                (Palette::SURFACE_2, Palette::BORDER, Palette::SLATE_600)
            } else if s.trial_exhausted && s.workspace_mode != "byok" {
                (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
            } else {
                (Palette::ACCENT_SOFT, Palette::ACCENT_BORDER, Palette::ACCENT_INK)
            };
            pill_chip(ui, &tier_text, bg, border, fg);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if s.signed_in {
                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            quiet_button(ui, loc.t("刷新", "Refresh"), 12.0)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshAccount(true));
                    }
                    if let Some(email) = s.email.as_deref().filter(|v| !v.trim().is_empty()) {
                        ui.label(RichText::new(email).size(12.0).color(Palette::MUTED));
                    }
                } else if ui
                    .add_enabled_ui(!locked, |ui| {
                        accent_soft_button(
                            ui,
                            loc.t("登录账号", "Sign In"),
                            Some(vec2(0.0, 26.0)),
                            12.0,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenAccountView {
                        panel: AccountPanel::Login,
                        from_welcome: false,
                        post_login_route: Some(WorkspaceRoute::PlanCdk),
                    });
                }
            });
        });

        ui.add_space(12.0);

        // 3 Metric Tiles
        let gap = 10.0;
        let col_w = ((ui.available_width() - gap * 2.0) / 3.0).floor().max(180.0);
        let inner_w = (col_w - 24.0).max(120.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Metric 1: Workspace & Expiry
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 10))
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(loc.t("工作区与有效期", "Workspace & Expiry"))
                                .size(11.5)
                                .color(Palette::MUTED),
                        );
                        let ws = if !s.signed_in {
                            loc.t("本地访客模式", "Local Guest Mode").to_owned()
                        } else {
                            s.tenant_name
                                .as_deref()
                                .filter(|v| !v.trim().is_empty())
                                .unwrap_or(loc.t("默认工作区", "Default Workspace"))
                                .to_owned()
                        };
                        ui.add(
                            Label::new(
                                RichText::new(&ws).size(13.5).strong().color(Palette::INK),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&ws);
                        let expiry = s
                            .subscription_ends_at
                            .as_deref()
                            .or(s.trial_expire_at.as_deref())
                            .filter(|v| !v.trim().is_empty())
                            .map(|d| {
                                let short = format_date_short(d);
                                if loc.is_en() {
                                    format!("Valid until {short}")
                                } else {
                                    format!("有效期至 {short}")
                                }
                            })
                            .unwrap_or_else(|| {
                                if s.signed_in {
                                    loc.t("按当前套餐 / 余额生效", "Active per current plan / balance")
                                        .into()
                                } else {
                                    loc.t("登录后同步云端套餐", "Sign in to sync your plan")
                                        .into()
                                }
                            });
                        ui.add(
                            Label::new(RichText::new(expiry).size(11.5).color(Palette::SLATE_600))
                                .truncate(),
                        );
                    });
                });

            // Metric 2: Quota / Trial Balance
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 10))
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(loc.t("额度 / 调用状态", "Quota / Status"))
                                .size(11.5)
                                .color(Palette::MUTED),
                        );
                        if !s.signed_in {
                            ui.label(
                                RichText::new(loc.t("未绑定账号", "Not Signed In"))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.label(
                                RichText::new(loc.t(
                                    "登录后兑换体验卡或月卡即可使用",
                                    "Sign in to redeem a pass or monthly plan",
                                ))
                                .size(11.5)
                                .color(Palette::SLATE_600),
                            );
                        } else if !s.degraded
                            && (s.trial_provisioned || s.workspace_mode == "trial")
                            && s.trial_total_tokens > 0
                        {
                            let text = format!(
                                "{} / {} Token",
                                format_number(s.trial_remaining_tokens),
                                format_number(s.trial_total_tokens)
                            );
                            let tip = if loc.is_en() {
                                format!("Remaining: {text}")
                            } else {
                                format!("剩余 {text}")
                            };
                            ui.add(
                                Label::new(
                                    RichText::new(&text)
                                        .size(13.5)
                                        .strong()
                                        .color(if s.trial_exhausted {
                                            Palette::WARN_INK
                                        } else {
                                            Palette::INK
                                        }),
                                )
                                .truncate(),
                            )
                            .on_hover_text(tip);
                            ui.add_space(3.0);
                            let ratio =
                                s.trial_remaining_tokens as f64 / s.trial_total_tokens as f64;
                            let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
                            progress_bar(ui, pct, s.trial_exhausted);
                        } else if s.call_ready || s.workspace_mode == "byok" {
                            ui.label(
                                RichText::new(loc.t("已就绪 · 正常可用", "Ready · Active"))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::OK_INK),
                            );
                            ui.label(
                                RichText::new(loc.t(
                                    "全客户端共享当前工作区额度",
                                    "Shared across all clients in this workspace",
                                ))
                                .size(11.5)
                                .color(Palette::SLATE_600),
                            );
                        } else {
                            let exhausted = s.trial_exhausted
                                || (s.trial_provisioned && s.trial_remaining_tokens == 0);
                            if exhausted {
                                ui.label(
                                    RichText::new(loc.t(
                                        "平台额度已用完或套餐已到期",
                                        "Quota Exhausted or Plan Expired",
                                    ))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::WARN_INK),
                                );
                                ui.label(
                                    RichText::new(loc.t(
                                        "兑换卡密或绑定自有模型 Key 后立即恢复",
                                        "Redeem a card code or bind your own model key to resume",
                                    ))
                                    .size(11.5)
                                    .color(Palette::WARN_SUB),
                                );
                            } else {
                                ui.label(
                                    RichText::new(loc.t(
                                        "待激活 · 暂无可用额度",
                                        "Inactive · No Active Quota",
                                    ))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::WARN_INK),
                                );
                                ui.label(
                                    RichText::new(loc.t(
                                        "兑换 7天体验卡 / 月卡激活码，或绑定自有模型 Key",
                                        "Redeem a 7-Day Pass / monthly code, or bind your own model key",
                                    ))
                                    .size(11.5)
                                    .color(Palette::WARN_SUB),
                                );
                            }
                        }
                    });
                });

            // Metric 3: 30d Token Savings
            Frame::new()
                .fill(Palette::SURFACE)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 10))
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(loc.t("近 30 天已省 Token", "30-Day Token Savings"))
                                .size(11.5)
                                .color(Palette::MUTED),
                        );
                        if s.signed_in && !s.degraded && s.requests_30d > 0 {
                            let saved = if loc.is_en() {
                                format!("{} tokens saved", format_number(s.saved_tokens_30d))
                            } else {
                                format!("省 {} Token", format_number(s.saved_tokens_30d))
                            };
                            ui.add(
                                Label::new(
                                    RichText::new(&saved)
                                        .size(13.5)
                                        .strong()
                                        .color(Palette::OK_INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&saved);
                            let sub = if loc.is_en() {
                                format!(
                                    "{} reqs · {}% saved",
                                    format_number(s.requests_30d),
                                    format_percent(s.saved_pct_30d)
                                )
                            } else {
                                format!(
                                    "{} 次调用 · 已省 {}%",
                                    format_number(s.requests_30d),
                                    format_percent(s.saved_pct_30d)
                                )
                            };
                            ui.add(
                                Label::new(
                                    RichText::new(sub).size(11.5).color(Palette::SLATE_600),
                                )
                                .truncate(),
                            );
                        } else {
                            ui.label(
                                RichText::new(loc.t("暂无调用记录", "No Usage Yet"))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.label(
                                RichText::new(loc.t(
                                    "配置客户端使用后自动统计",
                                    "Tracked automatically once configured",
                                ))
                                .size(11.5)
                                .color(Palette::SLATE_600),
                            );
                        }
                    });
                });
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            for perk in [
                loc.t("一套 Key 通用 4 款工具", "One key for 4 coding tools"),
                loc.t("自动省 Token", "Automatic token savings"),
                loc.t("低延迟稳定直连", "Low-latency direct routing"),
            ] {
                pill_chip(
                    ui,
                    perk,
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::SLATE_600,
                );
            }
        });
    });
}

fn render_cdk_redeem_card(ui: &mut Ui, model: &mut AppModel, actions: &mut Vec<UiAction>) {
    let loc = model.locale;
    let signed_in = model.account.signed_in;
    let sandbox = model.sandbox;
    let locked = model.busy || model.account_loading || model.cdk_redeem.busy;
    let oidc_pending = model.oidc_pending;
    let redeem_url = model.redeem_url();

    card_frame()
        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(loc.t("CDK 激活码兑换", "CDK Activation"))
                        .size(15.5)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    loc.t("即时生效", "Instant"),
                    Palette::ACCENT_SOFT,
                    Palette::ACCENT_BORDER,
                    Palette::ACCENT_INK,
                );
            });
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new(loc.t(
                        "粘贴 7天体验卡或轻量 / 进阶 / 旗舰月卡激活码立即开通，全部套餐均含平台可用额度且支持绑定自有模型 Key。",
                        "Paste a 7-Day Pass or Lite / Pro / Max Monthly code to activate immediately. Every tier includes platform credits and supports your own model key.",
                    ))
                    .size(12.5)
                    .color(Palette::SLATE_600),
                )
                .wrap(),
            );

            ui.add_space(12.0);

            if !signed_in {
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            ui.label(
                                RichText::new(loc.t(
                                    "请先登录 Korvexor 账号后再兑换 CDK 激活码：",
                                    "Sign in to your Korvexor account to redeem a CDK code:",
                                ))
                                .size(12.5)
                                .color(Palette::INK_SUB),
                            );
                            if ui
                                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                    primary_button(
                                        ui,
                                        loc.t("浏览器一键登录 ↗", "Sign in with Browser ↗"),
                                        Some(vec2(0.0, 30.0)),
                                        12.5,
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
                                    secondary_button(
                                        ui,
                                        loc.t("邮箱登录", "Email Sign In"),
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
                                    post_login_route: Some(WorkspaceRoute::PlanCdk),
                                });
                            }
                        });
                    });
            } else {
                // Input Row + Paste Button + Primary Redeem CTA
                let validation = model.validate_cdk_input();
                let input_non_empty = !model.cdk_redeem.code_input.trim().is_empty();
                let can_submit = !locked && validation.is_ok();
                let btn_label = if model.cdk_redeem.busy {
                    loc.t("兑换中…", "Redeeming…")
                } else {
                    loc.t("兑换", "Redeem")
                };

                let mut submit_now = false;
                let row_w = ui.available_width();
                let paste_btn_w = if loc.is_en() { 96.0 } else { 96.0 };
                let btn_w = 88.0;
                let input_w = (row_w - paste_btn_w - btn_w - 20.0).max(160.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let resp = ui
                        .add_enabled_ui(!locked, |ui| {
                            Frame::new()
                                .fill(Palette::SURFACE)
                                .stroke(Stroke::new(1.0_f32, Palette::CODE_BORDER))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(2, 1))
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        vec2((input_w - 6.0).max(140.0), 34.0),
                                        TextEdit::singleline(&mut model.cdk_redeem.code_input)
                                            .frame(false)
                                            .font(FontId::monospace(14.0))
                                            .hint_text(loc.t(
                                                "例如：KXV-XXXX-XXXX-XXXX",
                                                "e.g. KXV-XXXX-XXXX-XXXX",
                                            ))
                                            .char_limit(64)
                                            .margin(Margin::symmetric(10, 7)),
                                    )
                                })
                                .inner
                        })
                        .inner;
                    if resp.changed() {
                        model.cdk_redeem.feedback_err = None;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && can_submit {
                        submit_now = true;
                    }

                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            secondary_button(
                                ui,
                                loc.t("粘贴兑换码", "Paste Code"),
                                Some(vec2(paste_btn_w, 36.0)),
                                12.5,
                            )
                            .on_hover_text(loc.t(
                                "从剪贴板自动识别并填入 KXV- 兑换码",
                                "Auto-detect and fill a KXV- code from clipboard",
                            ))
                        })
                        .inner
                        .clicked()
                    {
                        if let Some(raw) = read_clipboard_text()
                            && let Some(extracted) = extract_cdk_code_from_text(&raw)
                        {
                            model.cdk_redeem.code_input = extracted;
                            model.cdk_redeem.feedback_err = None;
                        } else {
                            model.cdk_redeem.feedback_err = Some(
                                loc.t(
                                    "剪贴板中未检测到有效文本或兑换码，请先复制后再试",
                                    "No valid CDK code found in clipboard. Copy a code and try again.",
                                )
                                .into(),
                            );
                        }
                    }

                    if ui
                        .add_enabled_ui(can_submit, |ui| {
                            primary_button(ui, btn_label, Some(vec2(btn_w, 36.0)), 13.0)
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

                // Live format validation feedback
                ui.add_space(6.0);
                if input_non_empty {
                    match &validation {
                        Ok(normalized) => {
                            let ok_text = if loc.is_en() {
                                format!("✓ Valid format · Ready to submit: {normalized}")
                            } else {
                                format!("✓ 格式有效 · 将提交：{normalized}")
                            };
                            ui.label(RichText::new(ok_text).size(11.5).color(Palette::OK_INK));
                        }
                        Err(err) => {
                            ui.label(RichText::new(err).size(11.5).color(Palette::WARN_INK));
                        }
                    }
                } else if sandbox {
                    ui.label(
                        RichText::new(loc.t(
                            "沙盒演示码：输入 KVX-SANDBOX-PRO 模拟升级旗舰月卡（30天），输入 KVX-FORBIDDEN 模拟 403 权限提示。",
                            "Sandbox demo codes: KVX-SANDBOX-PRO (Max Monthly 30d) or KVX-FORBIDDEN (403 error).",
                        ))
                        .size(11.5)
                        .color(Palette::MUTED),
                    );
                } else {
                    ui.label(
                        RichText::new(loc.t(
                            "支持直接粘贴，自动忽略空格与大小写。",
                            "Spaces and letter case are ignored automatically.",
                        ))
                        .size(11.5)
                        .color(Palette::MUTED),
                    );
                }

                // Success Celebration Banner
                if let Some(ok_msg) = &model.cdk_redeem.feedback_ok {
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(Palette::OK_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), 42.0),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    if primary_button(
                                        ui,
                                        loc.t("去配置", "Configure"),
                                        Some(vec2(88.0, 30.0)),
                                        12.5,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::Navigate(WorkspaceRoute::Clients));
                                    }
                                    ui.add_space(8.0);
                                    let left_w = ui.available_width().max(120.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(left_w, 40.0),
                                        Layout::top_down(Align::LEFT),
                                        |ui| {
                                            ui.label(
                                                RichText::new(loc.t(
                                                    "✓ 套餐激活 / 续期成功！",
                                                    "✓ Plan Activated / Renewed!",
                                                ))
                                                .size(13.0)
                                                .strong()
                                                .color(Palette::OK_INK),
                                            );
                                            ui.add(
                                                Label::new(
                                                    RichText::new(ok_msg)
                                                        .size(12.0)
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

                // Repeat-trial / skipped-grant warning banner
                if let Some(warn_msg) = &model.cdk_redeem.feedback_warn {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(Palette::WARN_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(warn_msg)
                                        .size(12.5)
                                        .color(Palette::WARN_INK),
                                )
                                .wrap(),
                            );
                        });
                }

                // Friendly Error Banner (403 / invalid / used)
                if let Some(err_msg) = &model.cdk_redeem.feedback_err {
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(Palette::ERR_BG)
                        .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(err_msg)
                                        .size(12.5)
                                        .color(Palette::ERR_INK),
                                )
                                .wrap(),
                            );
                        });
                }
            }

            // Clean BYOK & Console quick links footer (no Weidian links)
            ui.add_space(12.0);
            horizontal_divider(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(
                            ui,
                            loc.t("绑定自有模型 Key ↗", "Bind Own Model Key ↗"),
                            Some(vec2(0.0, 28.0)),
                            12.0,
                        )
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(BIND_PROVIDER_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, loc.t("控制台 ↗", "Console ↗"), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(UPGRADE_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, loc.t("网页兑换 ↗", "Web Redeem ↗"), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(redeem_url));
                }
            });
        });
}

fn read_clipboard_text() -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;

        const CF_UNICODETEXT: u32 = 13;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd_new_owner: isize) -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalLock(mem: *mut c_void) -> *const u16;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
        }

        unsafe {
            if OpenClipboard(0) == 0 {
                return None;
            }
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let ptr = GlobalLock(handle);
                if ptr.is_null() {
                    return None;
                }
                let mut len = 0usize;
                while len < 4096 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                let _ = GlobalUnlock(handle);
                Some(text)
            })();
            let _ = CloseClipboard();
            result
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/pbpaste")
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8(out.stdout).ok()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}
