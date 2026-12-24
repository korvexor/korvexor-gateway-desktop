use crate::desktop::Client;
use crate::gateway::GATEWAY_ROOT;
use crate::ui::components::{
    card_frame, horizontal_divider, link_button, pill_chip, primary_button, quiet_button,
    quiet_button_colored, secondary_button, status_badge,
};
use crate::ui::model::{
    AppModel, BadgeTone, ClientOperation, WorkspaceRoute, client_display_name, client_index,
    client_protocol_label,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui, vec2};

pub(super) fn render_diagnostics_tab(
    ui: &mut Ui,
    model: &AppModel,
    actions: &mut Vec<UiAction>,
) {
    render_diagnostics_toolbar(ui, model, actions);
    ui.add_space(12.0);

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let ordered = [
                Client::Codex,
                Client::ClaudeCode,
                Client::Cursor,
                Client::OpenCode,
                Client::Claude,
            ];
            for client in ordered {
                render_diagnostic_client_row(ui, model, client, actions);
                ui.add_space(8.0);
            }
        });
}

fn render_diagnostics_toolbar(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let testable_count = model
        .clients
        .iter()
        .filter(|c| c.key_mask.is_some())
        .count();
    let can_run_all = !model.busy && !model.diagnostics_running && testable_count > 0;
    let run_label = if model.diagnostics_running {
        "正在逐项检测…"
    } else {
        "一键全部检测"
    };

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
                        .add_enabled_ui(!model.busy && !model.diagnostics_running, |ui| {
                            secondary_button(ui, "重新扫描客户端", Some(vec2(0.0, 32.0)), 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshStatus);
                    }

                    let run_btn = ui
                        .add_enabled_ui(can_run_all, |ui| {
                            primary_button(ui, run_label, Some(vec2(114.0, 32.0)), 12.5)
                        })
                        .inner;
                    let run_btn = if testable_count == 0 {
                        run_btn.on_disabled_hover_text("请先在「客户端」页至少配置一个客户端")
                    } else {
                        run_btn.on_hover_text(format!("探测全部 {testable_count} 个已配置客户端的连接与延迟"))
                    };
                    if run_btn.clicked() {
                        actions.push(UiAction::RunAllDiagnostics);
                    }

                    ui.add_space(8.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 36.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("连接与环境诊断")
                                        .size(15.0)
                                        .strong()
                                        .color(Palette::INK),
                                );
                                if model.diagnostics_running {
                                    ui.spinner();
                                }
                            });
                            ui.add(
                                Label::new(
                                    RichText::new(format!(
                                        "Gateway: {GATEWAY_ROOT} · 已配置可检测 {testable_count} / 5"
                                    ))
                                    .size(11.5)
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

fn client_endpoint_path(client: Client) -> &'static str {
    match client {
        Client::Codex => "/v1/responses",
        Client::Claude | Client::ClaudeCode => "/v1/messages",
        Client::Cursor | Client::OpenCode => "/v1/chat/completions",
    }
}

fn default_model_for_client(client: Client) -> &'static str {
    match client {
        Client::Claude | Client::ClaudeCode => "korvexor/claude-auto",
        Client::Codex | Client::Cursor | Client::OpenCode => "korvexor/auto",
    }
}

fn actionable_hint_for_error(detail: &str) -> (&'static str, bool) {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("401")
        || lower.contains("unauthorized")
        || detail.contains("无效")
        || detail.contains("撤销")
        || detail.contains("过期")
    {
        (
            "建议：API Key 无效或已撤销，请回到「客户端」点击一键配置或重新填入 Key。",
            false,
        )
    } else if lower.contains("402")
        || detail.contains("额度")
        || detail.contains("余额")
        || detail.contains("配额")
        || detail.contains("套餐")
    {
        (
            "建议：账号额度不足或套餐已到期，请前往「套餐与 CDK」兑换激活码或升级套餐。",
            true,
        )
    } else if lower.contains("429") || detail.contains("频率") || detail.contains("限流") {
        (
            "建议：当前触发请求速率限制，请稍等片刻后重试，或升级更高并发套餐。",
            true,
        )
    } else if lower.contains("timeout")
        || lower.contains("dns")
        || lower.contains("tls")
        || detail.contains("超时")
        || detail.contains("连接")
        || detail.contains("网络")
    {
        (
            "建议：请检查本机网络或代理规则，确认可直连 https://api.korvexor.cn。",
            false,
        )
    } else {
        (
            "建议：请核对配置文件内容与 API Key 状态，必要时可在「客户端」页执行恢复并重新配置。",
            false,
        )
    }
}

fn render_diagnostic_client_row(
    ui: &mut Ui,
    model: &AppModel,
    client: Client,
    actions: &mut Vec<UiAction>,
) {
    let idx = client_index(client);
    let state = model.client_state(client);
    let card = model.client_card_view(client);
    let diag = model.diagnostics[idx].as_ref();

    let endpoint = format!("{GATEWAY_ROOT}{}", client_endpoint_path(client));
    let model_name = diag
        .and_then(|d| d.model.as_deref())
        .or(state.model.as_deref())
        .unwrap_or(default_model_for_client(client));
    let latency_ms = diag.and_then(|d| d.latency_ms).or(state.last_latency_ms);

    let (status_text, status_tone) = if let Some(entry) = diag {
        if entry.ok {
            (entry.status_label.as_str(), BadgeTone::Connected)
        } else {
            (entry.status_label.as_str(), BadgeTone::Attention)
        }
    } else {
        (card.badge_text, card.badge_tone)
    };

    card_frame()
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Row 1: Client Name, Version, Protocol/Endpoint/Model, Status & Latency, Single-test button
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(client_display_name(client))
                        .size(14.0)
                        .strong()
                        .color(Palette::INK),
                );
                let install_tag = if let Some(ver) = &state.version {
                    if ver.starts_with('v') {
                        ver.clone()
                    } else {
                        format!("v{ver}")
                    }
                } else if state.installed {
                    "已安装".to_owned()
                } else {
                    "未安装".to_owned()
                };
                ui.label(RichText::new(install_tag).size(11.5).color(Palette::MUTED));

                pill_chip(
                    ui,
                    client_protocol_label(client),
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::SLATE_600,
                );
                pill_chip(
                    ui,
                    model_name,
                    Palette::ACCENT_SOFT,
                    Palette::ACCENT_BORDER,
                    Palette::ACCENT_INK,
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add_enabled_ui(card.can_test_inference, |ui| {
                            secondary_button(ui, "单端检测", Some(vec2(72.0, 26.0)), 11.5)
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
                    status_badge(ui, status_text, status_tone);
                    if let Some(ms) = latency_ms {
                        pill_chip(
                            ui,
                            &format!("{ms} ms"),
                            Palette::OK_BG,
                            Palette::OK_BORDER,
                            Palette::OK_INK,
                        );
                    }
                });
            });

            ui.add_space(7.0);

            // Row 2: Endpoint + Config Path + OpenConfigDir
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(
                    RichText::new(format!("接口：{endpoint}"))
                        .monospace()
                        .size(11.5)
                        .color(Palette::SLATE_600),
                );
                if let Some(mask) = &state.key_mask {
                    ui.label(
                        RichText::new(format!("Key：{mask}"))
                            .monospace()
                            .size(11.5)
                            .color(Palette::MUTED),
                    );
                }
            });

            ui.add_space(4.0);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 24.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(path) = &state.config_path {
                        if ui
                            .add_enabled_ui(!model.busy, |ui| {
                                quiet_button_colored(ui, "打开目录", 11.5, Palette::ACCENT_INK)
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenConfigDir(client));
                        }
                        if quiet_button(ui, "复制路径", 11.5).clicked() {
                            actions.push(UiAction::CopyText {
                                text: path.clone(),
                                toast: Some(format!("已复制路径：{path}")),
                            });
                        }
                        let left_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("配置：{path}"))
                                            .monospace()
                                            .size(11.5)
                                            .color(Palette::MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(path);
                            },
                        );
                    } else {
                        let left_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new("配置：未生成（可在「客户端」页一键配置）")
                                        .size(11.5)
                                        .color(Palette::MUTED),
                                );
                            },
                        );
                    }
                },
            );

            // Row 3: Diagnostic Detail & Actionable Hint (if tested or errored)
            let err_detail = diag
                .filter(|d| !d.ok)
                .map(|d| d.detail.as_str())
                .or(state.error.as_deref())
                .or_else(|| {
                    (state.key_validation != "verified" && state.key_validation != "unchecked")
                        .then_some(state.validation_message.as_deref())
                        .flatten()
                });

            if let Some(err) = err_detail.filter(|s| !s.trim().is_empty()) {
                let (hint, show_plan_cta) = actionable_hint_for_error(err);
                ui.add_space(6.0);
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
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(hint).size(11.5).color(Palette::INK_SUB));
                            if show_plan_cta && link_button(ui, "前往套餐与 CDK →", 11.5).clicked()
                            {
                                actions.push(UiAction::Navigate(WorkspaceRoute::PlanCdk));
                            }
                        });
                    });
            } else if let Some(entry) = diag.filter(|d| d.ok) {
                ui.add_space(4.0);
                horizontal_divider(ui);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("✓ {}", entry.detail))
                        .size(11.5)
                        .color(Palette::OK_INK),
                );
            }
        });
}
