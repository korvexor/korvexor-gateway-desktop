use crate::account::{CdkStoreItem, extract_cdk_code_from_text, validate_purchase_url};
use crate::ui::components::{
    accent_soft_button, card_frame, extract_url_host, format_date_short, horizontal_divider,
    pill_chip, primary_button, progress_bar, quiet_button, secondary_button,
};
use crate::ui::model::{
    AccountPanel, AppModel, BIND_PROVIDER_URL, UPGRADE_URL, WorkspaceRoute, format_number,
    format_percent, format_tier,
};
use crate::ui::theme::{Metrics, Palette};
use crate::ui::view::UiAction;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Key, Label, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, Ui, vec2,
};

pub(super) fn render_plan_tab(
    ui: &mut Ui,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_plan_summary_card(ui, model, actions);
            ui.add_space(12.0);
            render_cdk_redeem_card(ui, model, actions);
            ui.add_space(12.0);
            render_buy_cdk_card(ui, model, actions);
            ui.add_space(10.0);
        });
}

fn render_plan_summary_card(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let s = &model.account;
    let locked = model.busy || model.account_loading;

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Header row
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("当前套餐与额度")
                    .size(15.5)
                    .strong()
                    .color(Palette::INK),
            );
            let tier_text = if !s.signed_in {
                "未登录".to_owned()
            } else if let Some(plan) = s
                .subscription_plan_name
                .as_deref()
                .filter(|v| !v.trim().is_empty())
            {
                plan.to_owned()
            } else if s.degraded {
                "基础模式".to_owned()
            } else {
                format_tier(s.tier.as_deref())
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
                        .add_enabled_ui(!locked, |ui| quiet_button(ui, "刷新", 12.0))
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
                        accent_soft_button(ui, "登录账号", Some(vec2(0.0, 26.0)), 12.0)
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
                        ui.label(RichText::new("工作区与有效期").size(11.5).color(Palette::MUTED));
                        let ws = if !s.signed_in {
                            "本地访客模式".to_owned()
                        } else {
                            s.tenant_name
                                .as_deref()
                                .filter(|v| !v.trim().is_empty())
                                .unwrap_or("默认工作区")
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
                            .map(|d| format!("有效期至 {}", format_date_short(d)))
                            .unwrap_or_else(|| {
                                if s.signed_in {
                                    "按当前套餐 / 余额生效".into()
                                } else {
                                    "登录后同步云端套餐".into()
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
                        ui.label(RichText::new("额度 / 调用状态").size(11.5).color(Palette::MUTED));
                        if !s.signed_in {
                            ui.label(
                                RichText::new("未绑定账号")
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.label(
                                RichText::new("登录后兑换体验卡即可使用")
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
                            .on_hover_text(format!("剩余 {text}"));
                            ui.add_space(3.0);
                            let ratio =
                                s.trial_remaining_tokens as f64 / s.trial_total_tokens as f64;
                            let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
                            progress_bar(ui, pct, s.trial_exhausted);
                        } else if s.call_ready || s.workspace_mode == "byok" {
                            ui.label(
                                RichText::new("已就绪 · 正常可用")
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::OK_INK),
                            );
                            ui.label(
                                RichText::new("全客户端共享当前工作区额度")
                                    .size(11.5)
                                    .color(Palette::SLATE_600),
                            );
                        } else {
                            let exhausted = s.trial_exhausted
                                || (s.trial_provisioned && s.trial_remaining_tokens == 0);
                            if exhausted {
                                ui.label(
                                    RichText::new("体验额度已用完或套餐已到期")
                                        .size(13.5)
                                        .strong()
                                        .color(Palette::WARN_INK),
                                );
                                ui.label(
                                    RichText::new("兑换 CDK 后立即恢复可用")
                                        .size(11.5)
                                        .color(Palette::WARN_SUB),
                                );
                            } else {
                                ui.label(
                                    RichText::new("待激活 · 暂无托管额度")
                                        .size(13.5)
                                        .strong()
                                        .color(Palette::WARN_INK),
                                );
                                ui.label(
                                    RichText::new("购买体验卡/月卡或绑定自有 Key")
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
                            RichText::new("近 30 天已省 Token")
                                .size(11.5)
                                .color(Palette::MUTED),
                        );
                        if s.signed_in && !s.degraded && s.requests_30d > 0 {
                            let saved = format!("省 {} Token", format_number(s.saved_tokens_30d));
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
                            let sub = format!(
                                "{} 次调用 · 压缩率 {}%",
                                format_number(s.requests_30d),
                                format_percent(s.saved_pct_30d)
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(sub).size(11.5).color(Palette::SLATE_600),
                                )
                                .truncate(),
                            );
                        } else {
                            ui.label(
                                RichText::new("暂无调用记录")
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::INK),
                            );
                            ui.label(
                                RichText::new("配置客户端使用后自动统计")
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
                "一套 Key 通用 4 款工具",
                "自动省 Token",
                "国内直连稳定",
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
    let signed_in = model.account.signed_in;
    let sandbox = model.sandbox;
    let locked = model.busy || model.account_loading || model.cdk_redeem.busy;
    let oidc_pending = model.oidc_pending;

    card_frame()
        .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CDK 激活码兑换")
                        .size(15.5)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    "即时生效",
                    Palette::ACCENT_SOFT,
                    Palette::ACCENT_BORDER,
                    Palette::ACCENT_INK,
                );
            });
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "粘贴体验卡或月卡 CDK，立即生效。",
                    )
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
                                RichText::new("请先登录 Korvexor 账号后再兑换 CDK 激活码：")
                                    .size(12.5)
                                    .color(Palette::INK_SUB),
                            );
                            if ui
                                .add_enabled_ui(!locked && !oidc_pending, |ui| {
                                    primary_button(
                                        ui,
                                        "浏览器一键登录 ↗",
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
                                    secondary_button(ui, "邮箱登录", Some(vec2(0.0, 30.0)), 12.5)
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
                return;
            }

            // Input Row + Paste Button + Primary Redeem CTA
            let validation = model.validate_cdk_input();
            let input_non_empty = !model.cdk_redeem.code_input.trim().is_empty();
            let can_submit = !locked && validation.is_ok();
            let btn_label = if model.cdk_redeem.busy {
                "兑换中…"
            } else {
                "兑换"
            };

            let mut submit_now = false;
            let row_w = ui.available_width();
            let paste_btn_w = 96.0;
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
                                        .hint_text("例如：KXV-XXXX-XXXX-XXXX")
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
                        secondary_button(ui, "粘贴兑换码", Some(vec2(paste_btn_w, 36.0)), 12.5)
                            .on_hover_text("从剪贴板自动识别并填入 KXV- 兑换码")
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
                        model.cdk_redeem.feedback_err =
                            Some("剪贴板中未检测到有效文本或兑换码，请先复制后再试".into());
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
                        ui.label(
                            RichText::new(format!("✓ 格式有效 · 将提交：{normalized}"))
                                .size(11.5)
                                .color(Palette::OK_INK),
                        );
                    }
                    Err(err) => {
                        ui.label(RichText::new(err).size(11.5).color(Palette::WARN_INK));
                    }
                }
            } else if sandbox {
                ui.label(
                    RichText::new(
                        "沙盒演示码：输入 KVX-SANDBOX-PRO 模拟升级进阶托管版（30天），输入 KVX-FORBIDDEN 模拟 403 权限提示。",
                    )
                    .size(11.5)
                    .color(Palette::MUTED),
                );
            } else {
                ui.label(
                    RichText::new("支持直接粘贴，自动忽略空格与大小写。")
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
                                    "去配置",
                                    Some(vec2(86.0, 30.0)),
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
                                            RichText::new("✓ 套餐激活 / 续期成功！")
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
        });
}

fn render_buy_cdk_card(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let locked = model.busy;
    let purchase_url = model
        .cdk_purchase_url()
        .and_then(|u| validate_purchase_url(u).ok());
    let store_items: Vec<CdkStoreItem> = model
        .cdk_store_items()
        .iter()
        .filter_map(|item| {
            let valid_url = validate_purchase_url(&item.url).ok()?;
            let mut sanitized = item.clone();
            sanitized.url = valid_url;
            Some(sanitized)
        })
        .collect();
    let redeem_url = model.redeem_url();

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        if !store_items.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("微店官方套餐 · 自动发货 CDK")
                        .size(15.0)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    "官方商店",
                    Palette::ACCENT_SOFT,
                    Palette::ACCENT_BORDER,
                    Palette::ACCENT_INK,
                );
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "选择适合你的体验卡或月卡，微店付款后自动发码，复制到上方即可一键激活。也可绑定自有 API Key（BYOK）。",
                    )
                    .size(12.5)
                    .color(Palette::SLATE_600),
                )
                .wrap(),
            );
            ui.add_space(12.0);

            let cols = if store_items.len() == 4 {
                2
            } else {
                store_items.len().clamp(1, 3)
            };
            let gap = 10.0;
            let card_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                .floor()
                .max(185.0);
            let inner_w = (card_w - 24.0).max(140.0);

            for chunk in store_items.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for item in chunk {
                        let highlighted = !item.badge.is_empty();
                        let stroke = if highlighted {
                            Stroke::new(1.2_f32, Palette::ACCENT_BORDER)
                        } else {
                            Stroke::new(1.0_f32, Palette::BORDER)
                        };
                        Frame::new()
                            .fill(Palette::SURFACE)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 11))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                ui.set_max_width(inner_w);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(&item.title)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(Palette::INK),
                                            )
                                            .truncate(),
                                        );
                                        if !item.badge.is_empty() {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    pill_chip(
                                                        ui,
                                                        &item.badge,
                                                        Palette::ACCENT_SOFT,
                                                        Palette::ACCENT_BORDER,
                                                        Palette::ACCENT_INK,
                                                    );
                                                },
                                            );
                                        }
                                    });
                                    if !item.price_label.is_empty() {
                                        ui.label(
                                            RichText::new(&item.price_label)
                                                .size(19.0)
                                                .strong()
                                                .color(Palette::ACCENT_INK),
                                        );
                                    }
                                    if !item.quota_label.is_empty() {
                                        ui.add(
                                            Label::new(
                                                RichText::new(&item.quota_label)
                                                    .size(11.5)
                                                    .color(Palette::SLATE_600),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    let host = extract_url_host(&item.url);
                                    if ui
                                        .add_enabled_ui(!locked, |ui| {
                                            primary_button(
                                                ui,
                                                "前往微店购买 ↗",
                                                Some(vec2(inner_w, 30.0)),
                                                12.5,
                                            )
                                            .on_hover_text(format!("将在默认浏览器中打开：{host}"))
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        actions.push(UiAction::OpenPurchase(item.url.clone()));
                                    }
                                });
                            });
                    }
                });
                ui.add_space(8.0);
            }

            horizontal_divider(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if let Some(url) = purchase_url {
                    let host = extract_url_host(&url);
                    if ui
                        .add_enabled_ui(!locked, |ui| {
                            secondary_button(ui, "微店全部商品 ↗", Some(vec2(0.0, 28.0)), 12.0)
                                .on_hover_text(format!("将在默认浏览器中打开：{host}"))
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenPurchase(url));
                    }
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, "绑定自有 Key (BYOK) ↗", 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(BIND_PROVIDER_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "控制台 ↗", 12.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(UPGRADE_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| quiet_button(ui, "网页兑换 ↗", 12.0))
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(redeem_url));
                }
            });
        } else if let Some(url) = purchase_url {
            let host = extract_url_host(&url);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("购买 / 获取 CDK 激活码")
                        .size(15.0)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    &host,
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::MUTED,
                );
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "前往官方微店购买体验卡或月卡 CDK，复制后在上方兑换；也可绑定自有 API Key（BYOK）。",
                    )
                    .size(12.5)
                    .color(Palette::SLATE_600),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        primary_button(ui, "购买 CDK ↗", Some(vec2(0.0, 32.0)), 13.0)
                            .on_hover_text(format!("将在默认浏览器中打开：{host}"))
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenPurchase(url));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(ui, "绑定自有 Key (BYOK) ↗", Some(vec2(0.0, 32.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(BIND_PROVIDER_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, "控制台 ↗", 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(UPGRADE_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, "网页兑换 ↗", 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(redeem_url));
                }
            });
        } else {
            // Polished commercial guide card when purchase URL is unset / placeholder
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("如何获取 CDK 激活码？")
                        .size(15.0)
                        .strong()
                        .color(Palette::INK),
                );
                pill_chip(
                    ui,
                    "官方指南",
                    Palette::ACCENT_SOFT,
                    Palette::ACCENT_BORDER,
                    Palette::ACCENT_INK,
                );
            });
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "当前暂无托管额度，可前往微店购买体验卡/月卡或配置自有 API Key (BYOK)。",
                    )
                    .size(12.5)
                    .color(Palette::SLATE_600),
                )
                .wrap(),
            );

            ui.add_space(10.0);

            let gap = 8.0;
            let step_w = ((ui.available_width() - gap * 2.0) / 3.0).floor().max(160.0);
            let inner_w = (step_w - 22.0).max(110.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (num, title, desc) in [
                    ("1", "选体验卡或月卡", "在控制台浏览 7天体验卡、自有 Key 版、轻量托管版与进阶托管版"),
                    ("2", "获取官方 CDK", "通过微店官方商店或团队管理员获取兑换码"),
                    ("3", "粘贴立即开通", "点击「粘贴兑换码」并兑换，额度立即生效"),
                ] {
                    Frame::new()
                        .fill(Palette::SURFACE)
                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            ui.set_max_width(inner_w);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.horizontal(|ui| {
                                    pill_chip(
                                        ui,
                                        num,
                                        Palette::ACCENT,
                                        Palette::ACCENT,
                                        Color32::WHITE,
                                    );
                                    ui.label(
                                        RichText::new(title)
                                            .size(12.5)
                                            .strong()
                                            .color(Palette::INK),
                                    );
                                });
                                ui.add(
                                    Label::new(
                                        RichText::new(desc).size(11.5).color(Palette::MUTED),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
            });

            ui.add_space(12.0);
            horizontal_divider(ui);
            ui.add_space(10.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        accent_soft_button(ui, "控制台 ↗", Some(vec2(0.0, 30.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(UPGRADE_URL.to_owned()));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        secondary_button(ui, "网页兑换 ↗", Some(vec2(0.0, 30.0)), 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(redeem_url));
                }
                if ui
                    .add_enabled_ui(!locked, |ui| {
                        quiet_button(ui, "绑定自有 Key (BYOK) ↗", 12.5)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OpenExternal(BIND_PROVIDER_URL.to_owned()));
                }
            });
        }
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
