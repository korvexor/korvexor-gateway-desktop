use crate::desktop::Client;
use crate::ui::components::{
    accent_soft_button, card_frame, horizontal_divider, link_button, pill_chip, primary_button,
    quiet_button, quiet_button_colored, secondary_button, status_badge,
};
use crate::ui::model::{
    AccountPanel, AppModel, ClientOperation, KeyEditorMode, WorkspaceTab, format_number,
    format_percent, format_tier,
};
use crate::ui::theme::{Metrics, Palette};
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui, vec2};

pub(super) fn render_clients_tab(
    ui: &mut Ui,
    model: &AppModel,
    actions: &mut Vec<UiAction>,
) {
    render_smart_top_banner(ui, model, actions);
    ui.add_space(12.0);

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let gap = 12.0;
            let col_w = ((ui.available_width() - gap) / 2.0).max(340.0);

            // Primary 2x2 Coding Tools Grid: Codex, Claude Code, Cursor, OpenCode
            for row in Client::PRIMARY_CODING.chunks(2) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &client in row {
                        ui.allocate_ui_with_layout(
                            vec2(col_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(col_w);
                                render_client_card(ui, model, client, actions);
                            },
                        );
                    }
                });
                ui.add_space(12.0);
            }

            // Secondary Claude Desktop Section (auto-shown when installed/configured or toggled)
            if model.should_show_claude_desktop_card() {
                let claude_state = model.client_state(Client::Claude);
                let manually_expanded = model.show_claude_desktop
                    && !claude_state.installed
                    && !claude_state.configured
                    && claude_state.key_mask.is_none()
                    && claude_state.profile_path.is_none();

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("桌面应用（3P 策略）")
                            .size(12.0)
                            .strong()
                            .color(Palette::MUTED),
                    );
                    if manually_expanded {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if quiet_button_colored(ui, "收起", 11.5, Palette::MUTED).clicked() {
                                actions.push(UiAction::ToggleShowClaudeDesktop(false));
                            }
                        });
                    }
                });
                ui.add_space(4.0);
                render_client_card(ui, model, Client::Claude, actions);
                ui.add_space(8.0);
            } else {
                ui.horizontal(|ui| {
                    if quiet_button_colored(
                        ui,
                        "+ 显示 Claude Desktop（桌面应用 3P 策略）",
                        12.0,
                        Palette::MUTED,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::ToggleShowClaudeDesktop(true));
                    }
                });
                ui.add_space(6.0);
            }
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
        // Guest Mode Strip
        Frame::new()
            .fill(Palette::SURFACE_2)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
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
                                accent_soft_button(ui, "登录 / 注册", Some(vec2(0.0, 28.0)), 12.0)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenAccountDialog {
                                panel: AccountPanel::Login,
                                post_login_tab: None,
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
                                            "本地 API Key 模式 · 登录后可自动签发 Key、兑换 CDK 并查看 AST 省钱统计",
                                        )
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
        return;
    }

    // Logged in with 0 quota / expired plan / setup_required -> sleek non-intrusive amber banner
    let quota_zero_or_expired = !s.degraded
        && (s.workspace_mode == "setup_required"
            || (s.trial_exhausted && s.workspace_mode != "byok")
            || (s.workspace_mode == "trial" && s.trial_remaining_tokens == 0));

    if quota_zero_or_expired {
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
                                primary_button(ui, "前往套餐与 CDK →", Some(vec2(0.0, 28.0)), 12.0)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::SwitchTab(WorkspaceTab::PlanCdk));
                        }
                        ui.add_space(6.0);
                        let copy_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(copy_w, 34.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let title = if s.trial_exhausted || s.trial_remaining_tokens == 0 {
                                    "体验额度已用完或套餐已到期"
                                } else {
                                    "工作区尚未启用可用额度"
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
                                        RichText::new("前往「套餐与 CDK」兑换激活码或购买套餐，立即恢复全部客户端调用。")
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

    // Active signed-in banner
    let (title, sub) = if !s.degraded && s.workspace_mode == "trial" {
        let title = format!(
            "Free 体验包 · 剩余 {} / {} Token",
            format_number(s.trial_remaining_tokens),
            format_number(s.trial_total_tokens)
        );
        let sub = if s.requests_30d > 0 && s.saved_tokens_30d > 0 {
            format!(
                "近 30 天 {} 次调用 · AST 已省 {}%（{} Token）",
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
                "近 30 天 {} 次调用 · AST 已省 {} Token（{}%）",
                format_number(s.requests_30d),
                format_number(s.saved_tokens_30d),
                format_percent(s.saved_pct_30d)
            )
        } else {
            "工作区已就绪 · 1 个账号统一管理本机所有 AI 编程工具".into()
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
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            secondary_button(ui, "套餐与 CDK", Some(vec2(0.0, 28.0)), 12.0)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::SwitchTab(WorkspaceTab::PlanCdk));
                    }
                    if has_unconfigured_installed
                        && ui
                            .add_enabled_ui(enabled, |ui| {
                                primary_button(ui, "一键配置全部", Some(vec2(0.0, 28.0)), 12.0)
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
                                Label::new(RichText::new(&sub).size(12.0).color(Palette::SLATE_600))
                                    .truncate(),
                            )
                            .on_hover_text(&sub);
                        },
                    );
                },
            );
        });
}

fn render_client_card(
    ui: &mut Ui,
    model: &AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let card = model.client_card_view(client);
    let state = model.client_state(client);
    let has_key_mask = card.key_mask.is_some();

    card_frame()
        .inner_margin(Margin::symmetric(15, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Row 1: Client Title + Install/Version + Status Pill
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(card.display_name)
                        .size(15.5)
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
                    "未检测到".to_owned()
                };
                ui.label(RichText::new(ver_label).size(11.5).color(Palette::MUTED));

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_badge(ui, card.badge_text, card.badge_tone);
                });
            });

            ui.add_space(7.0);

            // Row 2: Protocol + Mode + Model + Key Mask + Latency chips
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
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
                    )
                    .on_hover_text("最近一次连接探测延迟");
                }
                if let Some(mask) = &card.key_mask {
                    ui.label(
                        RichText::new(mask)
                            .monospace()
                            .size(11.5)
                            .color(Palette::MUTED),
                    )
                    .on_hover_text("已保存的 Gateway API Key");
                }
            });

            ui.add_space(8.0);

            // Row 3: Config path with tooltip + OpenConfigDir button (or install command when missing)
            if let Some(path) = &card.config_path {
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 24.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if ui
                                    .add_enabled_ui(!model.busy, |ui| {
                                        quiet_button_colored(ui, "打开目录", 11.5, Palette::ACCENT_INK)
                                            .on_hover_text(format!("打开配置目录：{path}"))
                                    })
                                    .inner
                                    .clicked()
                                {
                                    actions.push(UiAction::OpenConfigDir(client));
                                }
                                let left_w = ui.available_width().max(40.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 20.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(path)
                                                    .monospace()
                                                    .size(11.0)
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
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 24.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if quiet_button_colored(ui, "复制命令", 11.5, Palette::ACCENT_INK)
                                    .clicked()
                                {
                                    actions.push(UiAction::CopyText {
                                        text: hint.to_owned(),
                                        toast: Some(format!("已复制安装命令：{hint}")),
                                    });
                                }
                                let left_w = ui.available_width().max(40.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 20.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(hint)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(Palette::SLATE_600),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(hint);
                                    },
                                );
                            },
                        );
                    });
            }

            ui.add_space(10.0);

            // Row 4: Contextual Action Bar
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);

                // Primary 1-click CTA
                if card.can_apply {
                    if matches!(client, Client::Cursor) {
                        if has_key_mask {
                            if primary_button(ui, "打开配置向导", Some(vec2(104.0, 30.0)), 12.5)
                                .clicked()
                            {
                                actions.push(UiAction::OpenCursorSetup);
                            }
                        } else if card.can_auto_apply {
                            if primary_button(ui, "一键配置", Some(vec2(88.0, 30.0)), 12.5)
                                .on_hover_text("自动签发 Key 并打开 Cursor 配置向导")
                                .clicked()
                            {
                                actions.push(UiAction::AutoApply(Some(Client::Cursor)));
                            }
                        } else if primary_button(
                            ui,
                            "打开配置向导",
                            Some(vec2(104.0, 30.0)),
                            12.5,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::OpenKeyEditor {
                                client: Client::Cursor,
                                mode: KeyEditorMode::Apply,
                            });
                        }
                    } else if card.can_auto_apply && !card.configured && !has_key_mask {
                        if primary_button(ui, "一键配置", Some(vec2(88.0, 30.0)), 12.5)
                            .on_hover_text("自动签发专属 Key 并写入配置")
                            .clicked()
                        {
                            actions.push(UiAction::AutoApply(Some(client)));
                        }
                    } else if primary_button(ui, card.apply_label, Some(vec2(88.0, 30.0)), 12.5)
                        .clicked()
                    {
                        actions.push(UiAction::OpenKeyEditor {
                            client,
                            mode: KeyEditorMode::Apply,
                        });
                    }
                } else if !card.installed {
                    if ui
                        .add_enabled_ui(card.can_official_download, |ui| {
                            primary_button(ui, "下载安装 ↗", Some(vec2(96.0, 30.0)), 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::OpenOfficialDownload(client));
                    }
                } else {
                    ui.add_enabled_ui(false, |ui| {
                        primary_button(ui, card.apply_label, Some(vec2(88.0, 30.0)), 12.5)
                    });
                }

                // Test connection
                if ui
                    .add_enabled_ui(card.can_test_inference, |ui| {
                        secondary_button(ui, "测试连接", Some(vec2(76.0, 30.0)), 12.0)
                            .on_hover_text("向 Gateway 发送轻量探针并测量延迟")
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

                // Launch or Restart
                if state.restart_state == "pending" && card.can_restart {
                    if accent_soft_button(ui, "重启生效", Some(vec2(72.0, 30.0)), 12.0).clicked() {
                        actions.push(UiAction::OperateClient {
                            client,
                            operation: ClientOperation::Restart,
                            confirm: !model.sandbox,
                        });
                    }
                } else if card.installed {
                    let can_launch = !model.busy;
                    let tip = if state.desktop_app_installed {
                        format!("启动 {}", card.short_name)
                    } else {
                        format!("打开 {} 终端或应用", card.short_name)
                    };
                    if ui
                        .add_enabled_ui(can_launch, |ui| {
                            secondary_button(ui, "启动", Some(vec2(52.0, 30.0)), 12.0)
                                .on_hover_text(tip)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::LaunchClient(client));
                    }
                }

                // Restore original config
                if ui
                    .add_enabled_ui(card.can_restore, |ui| {
                        secondary_button(ui, "恢复原配置", Some(vec2(82.0, 30.0)), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::OperateClient {
                        client,
                        operation: ClientOperation::Restore,
                        confirm: !model.sandbox && state.automatic && state.supports_restart,
                    });
                }
            });

            // Row 5: Footer utilities (Note / Update Key / Official Download / Relay Installer)
            let has_footer_items = card.note.is_some()
                || card.can_prepare_installer
                || card.show_cancel_installer
                || card.show_open_installer
                || !card.installed
                || (matches!(client, Client::Cursor) && has_key_mask);

            if has_footer_items {
                ui.add_space(9.0);
                horizontal_divider(ui);
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if matches!(client, Client::Cursor)
                        && has_key_mask
                        && card.can_apply
                        && quiet_button(ui, "更换 Key", 11.5).clicked()
                    {
                        actions.push(UiAction::OpenKeyEditor {
                            client: Client::Cursor,
                            mode: KeyEditorMode::Apply,
                        });
                    }

                    if card.supports_relay_installer
                        && card.can_prepare_installer
                        && quiet_button(ui, "镜像下载", 11.5).clicked()
                    {
                        actions.push(UiAction::PrepareInstaller(client));
                    }

                    if card.show_cancel_installer
                        && ui
                            .add_enabled_ui(card.can_cancel_installer, |ui| {
                                quiet_button(ui, "取消下载", 11.5)
                            })
                            .inner
                            .clicked()
                    {
                        actions.push(UiAction::CancelInstaller(client));
                    }

                    if card.show_open_installer
                        && ui
                            .add_enabled_ui(card.can_open_installer, |ui| {
                                quiet_button(ui, "打开文件夹", 11.5)
                            })
                            .inner
                            .clicked()
                    {
                        actions.push(UiAction::OpenInstaller(client));
                    }

                    if !card.installed
                        && card.can_official_download
                        && link_button(ui, "官网下载 ↗", 11.5).clicked()
                    {
                        actions.push(UiAction::OpenOfficialDownload(client));
                    }

                    if let Some(note) = &card.note {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let color = if note.error {
                                Palette::ERR_INK
                            } else {
                                Palette::ACCENT_INK
                            };
                            let resp = ui
                                .add_enabled_ui(card.can_show_status, |ui| {
                                    quiet_button_colored(ui, &note.label, 11.5, color)
                                })
                                .inner;
                            if !note.detail.is_empty() {
                                let resp = resp.on_hover_text(&note.detail);
                                if resp.clicked() {
                                    if matches!(client, Client::Cursor)
                                        && state.configuration_state == "import_pending"
                                    {
                                        actions.push(UiAction::OpenCursorSetup);
                                    } else {
                                        actions.push(UiAction::OpenClientStatus(client));
                                    }
                                }
                            }
                        });
                    }
                });
            }
        });
}
