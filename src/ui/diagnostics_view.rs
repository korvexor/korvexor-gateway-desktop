use crate::desktop::Client;
use crate::gateway::GATEWAY_ROOT;
use crate::ui::components::{
    accent_soft_button, card_frame, horizontal_divider, link_button, pill_chip, primary_button,
    quiet_button, quiet_button_colored, secondary_button, status_badge,
};
use crate::ui::i18n::Locale;
use crate::ui::model::{
    AppModel, BadgeTone, ClientOperation, PRIVACY_URL, WorkspaceRoute, client_display_name,
    client_index, client_protocol_label,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Order,
    RichText, ScrollArea, Sense, Shadow, Stroke, Ui, vec2,
};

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
    let loc = model.locale;
    let testable_count = model
        .clients
        .iter()
        .filter(|c| c.key_mask.is_some())
        .count();
    let can_run_all = !model.busy && !model.diagnostics_running && testable_count > 0;
    let run_label = if model.diagnostics_running {
        loc.t("检测中…", "Testing…")
    } else {
        loc.t("全部检测", "Run All")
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
                            secondary_button(
                                ui,
                                loc.t("扫描", "Scan"),
                                Some(vec2(0.0, 32.0)),
                                12.5,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        actions.push(UiAction::RefreshStatus);
                    }

                    if ui
                        .add_enabled_ui(
                            !model.busy
                                && !model.diagnostics_running
                                && !model.diagnostic_upload.loading_preview
                                && !model.diagnostic_upload.uploading,
                            |ui| {
                                accent_soft_button(
                                    ui,
                                    loc.t("上传诊断报告", "Upload Diagnostic Report"),
                                    Some(vec2(0.0, 32.0)),
                                    12.5,
                                )
                            },
                        )
                        .inner
                        .on_hover_text(loc.t(
                            "预览脱敏诊断 JSON 并确认后上传给技术支持",
                            "Preview redacted diagnostic JSON before uploading to support",
                        ))
                        .clicked()
                    {
                        actions.push(UiAction::OpenDiagnosticUploadModal);
                    }

                    let run_btn = ui
                        .add_enabled_ui(can_run_all, |ui| {
                            primary_button(ui, run_label, Some(vec2(96.0, 32.0)), 12.5)
                        })
                        .inner;
                    let run_btn = if testable_count == 0 {
                        run_btn.on_disabled_hover_text(loc.t(
                            "请先在「客户端」页至少配置一个客户端",
                            "Configure at least one client in Clients first",
                        ))
                    } else {
                        let tip = if loc.is_en() {
                            format!("Test connectivity & latency for {testable_count} configured client(s)")
                        } else {
                            format!("探测全部 {testable_count} 个已配置客户端的连接与延迟")
                        };
                        run_btn.on_hover_text(tip)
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
                                    RichText::new(loc.t(
                                        "连接与环境诊断",
                                        "Connection & Environment Diagnostics",
                                    ))
                                    .size(15.0)
                                    .strong()
                                    .color(Palette::INK),
                                );
                                if model.diagnostics_running {
                                    ui.spinner();
                                }
                            });
                            let sub = if loc.is_en() {
                                format!("Gateway: {GATEWAY_ROOT} · Testable {testable_count} / 5")
                            } else {
                                format!("Gateway: {GATEWAY_ROOT} · 已配置可检测 {testable_count} / 5")
                            };
                            ui.add(
                                Label::new(RichText::new(sub).size(11.5).color(Palette::MUTED))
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

fn actionable_hint_for_error(detail: &str, loc: Locale) -> (&'static str, bool) {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("401")
        || lower.contains("unauthorized")
        || detail.contains("无效")
        || detail.contains("撤销")
        || detail.contains("过期")
    {
        (
            loc.t(
                "建议：API Key 无效或已撤销，请回到「客户端」点击一键配置或重新填入 Key。",
                "Tip: API key is invalid or revoked. Return to Clients to auto-configure or enter a new key.",
            ),
            false,
        )
    } else if lower.contains("402")
        || detail.contains("额度")
        || detail.contains("余额")
        || detail.contains("配额")
        || detail.contains("套餐")
    {
        (
            loc.t(
                "建议：平台额度不足或套餐已到期，请前往「套餐」兑换体验卡 / 月卡激活码或绑定自有模型 Key。",
                "Tip: Platform quota exhausted or plan expired. Go to Plan & CDK to redeem a code or bind your own model key.",
            ),
            true,
        )
    } else if lower.contains("429") || detail.contains("频率") || detail.contains("限流") {
        (
            loc.t(
                "建议：当前触发请求速率限制，请稍等片刻后重试，或升级更高并发套餐。",
                "Tip: Rate limit reached. Wait a moment and retry, or upgrade to a higher tier.",
            ),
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
            loc.t(
                "建议：请检查本机网络或代理规则，确认可直连 https://api.korvexor.cn。",
                "Tip: Check your network or proxy settings and ensure https://api.korvexor.cn is reachable.",
            ),
            false,
        )
    } else {
        (
            loc.t(
                "建议：请核对配置文件内容与 API Key 状态，必要时可在「客户端」页执行恢复并重新配置。",
                "Tip: Verify your config file and API key, or restore & reconfigure from Clients.",
            ),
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
    let loc = model.locale;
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
                    loc.t("已安装", "Installed").to_owned()
                } else {
                    loc.t("未安装", "Not Installed").to_owned()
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
                            secondary_button(
                                ui,
                                loc.t("测试", "Test"),
                                Some(vec2(58.0, 26.0)),
                                11.5,
                            )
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
                let ep_label = if loc.is_en() {
                    format!("Endpoint: {endpoint}")
                } else {
                    format!("接口：{endpoint}")
                };
                ui.label(
                    RichText::new(ep_label)
                        .monospace()
                        .size(11.5)
                        .color(Palette::SLATE_600),
                );
                if let Some(mask) = &state.key_mask {
                    let key_label = if loc.is_en() {
                        format!("Key: {mask}")
                    } else {
                        format!("Key：{mask}")
                    };
                    ui.label(
                        RichText::new(key_label)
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
                                quiet_button_colored(
                                    ui,
                                    loc.t("打开目录", "Open Folder"),
                                    11.5,
                                    Palette::ACCENT_INK,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenConfigDir(client));
                        }
                        if quiet_button(ui, loc.t("复制", "Copy"), 11.5).clicked() {
                            let toast = if loc.is_en() {
                                format!("Copied path: {path}")
                            } else {
                                format!("已复制路径：{path}")
                            };
                            actions.push(UiAction::CopyText {
                                text: path.clone(),
                                toast: Some(toast),
                            });
                        }
                        let left_w = ui.available_width().max(80.0);
                        let cfg_label = if loc.is_en() {
                            format!("Config: {path}")
                        } else {
                            format!("配置：{path}")
                        };
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(cfg_label)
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
                                    RichText::new(loc.t(
                                        "配置：未生成（可在「客户端」页一键配置）",
                                        "Config: Not generated (configure from Clients)",
                                    ))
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
                let (hint, show_plan_cta) = actionable_hint_for_error(err, loc);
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
                            if show_plan_cta
                                && link_button(ui, loc.t("前往套餐 →", "Plan & CDK →"), 11.5)
                                    .clicked()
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

pub(super) fn render_diagnostic_upload_modal(
    ctx: &egui::Context,
    model: &mut AppModel,
    actions: &mut Vec<UiAction>,
) {
    if !model.diagnostic_upload.open {
        return;
    }

    let loc = model.locale;
    let can_close = !model.diagnostic_upload.uploading;
    if can_close && ctx.input(|i| i.key_pressed(Key::Escape)) {
        actions.push(UiAction::CloseDiagnosticUploadModal);
        return;
    }

    let screen = ctx.screen_rect();
    Area::new(Id::new("diag_upload_backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(110));
            if can_close && resp.clicked() {
                actions.push(UiAction::CloseDiagnosticUploadModal);
            }
        });

    let modal_w = 560.0_f32.min((screen.width() - 48.0).max(360.0));
    Area::new(Id::new("diag_upload_modal"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(Palette::CARD)
                .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(18))
                .shadow(Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(48),
                })
                .show(ui, |ui| {
                    ui.set_width(modal_w);

                    // Modal Header
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(loc.t("上传诊断报告", "Upload Diagnostic Report"))
                                .size(15.5)
                                .strong()
                                .color(Palette::INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled_ui(can_close, |ui| quiet_button(ui, "✕", 13.0))
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::CloseDiagnosticUploadModal);
                            }
                        });
                    });

                    ui.add_space(10.0);
                    horizontal_divider(ui);
                    ui.add_space(10.0);

                    if model.diagnostic_upload.loading_preview {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(loc.t(
                                    "正在生成脱敏诊断预览…",
                                    "Generating redacted diagnostic preview…",
                                ))
                                .size(12.5)
                                .color(Palette::INK_SUB),
                            );
                        });
                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary_button(
                                ui,
                                loc.t("取消", "Cancel"),
                                Some(vec2(0.0, 30.0)),
                                12.0,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::CloseDiagnosticUploadModal);
                            }
                        });
                        return;
                    }

                    if let Some(uploaded) = model.diagnostic_upload.uploaded.clone() {
                        Frame::new()
                            .fill(Palette::OK_BG)
                            .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(loc.t(
                                        "✓ 诊断报告已上传",
                                        "✓ Diagnostic Report Uploaded",
                                    ))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::OK_INK),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(loc.t(
                                            "请将下方报告编号提供给技术支持团队以便快速排查（报告将于 30 天后自动清理）。",
                                            "Share the report ID below with support for faster troubleshooting (automatically deleted after 30 days).",
                                        ))
                                        .size(12.0)
                                        .color(Palette::INK_SUB),
                                    )
                                    .wrap(),
                                );
                            });

                        ui.add_space(10.0);
                        Frame::new()
                            .fill(Palette::SURFACE)
                            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(loc.t("报告编号：", "Report ID:"))
                                            .size(12.0)
                                            .color(Palette::MUTED),
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new(&uploaded.report_id)
                                                .monospace()
                                                .size(13.0)
                                                .strong()
                                                .color(Palette::INK),
                                        )
                                        .selectable(true),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let copy_label = if model.diagnostic_upload.copied_id {
                                            loc.t("已复制", "Copied")
                                        } else {
                                            loc.t("复制编号", "Copy ID")
                                        };
                                        if accent_soft_button(
                                            ui,
                                            copy_label,
                                            Some(vec2(0.0, 28.0)),
                                            12.0,
                                        )
                                        .clicked()
                                        {
                                            model.diagnostic_upload.copied_id = true;
                                            let toast = if loc.is_en() {
                                                format!("Copied report ID: {}", uploaded.report_id)
                                            } else {
                                                format!("已复制报告编号：{}", uploaded.report_id)
                                            };
                                            actions.push(UiAction::CopyText {
                                                text: uploaded.report_id.clone(),
                                                toast: Some(toast),
                                            });
                                        }
                                    });
                                });
                            });

                        if let Some(exp) = uploaded
                            .expires_at
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                        {
                            ui.add_space(6.0);
                            let exp_label = if loc.is_en() {
                                format!("Expires at: {exp}")
                            } else {
                                format!("自动过期时间：{exp}")
                            };
                            ui.label(RichText::new(exp_label).size(11.5).color(Palette::MUTED));
                        }

                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(
                                ui,
                                loc.t("完成", "Done"),
                                Some(vec2(0.0, 30.0)),
                                12.5,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::CloseDiagnosticUploadModal);
                            }
                        });
                        return;
                    }

                    if let Some(preview) = model.diagnostic_upload.preview.clone() {
                        let size_kb = (preview.payload_bytes as f64 / 1024.0).max(0.1);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            let size_badge = if loc.is_en() {
                                format!("Payload: {size_kb:.1} KB")
                            } else {
                                format!("大小：{size_kb:.1} KB")
                            };
                            pill_chip(
                                ui,
                                &size_badge,
                                Palette::SURFACE_2,
                                Palette::BORDER,
                                Palette::SLATE_600,
                            );
                            let events_badge = if loc.is_en() {
                                format!("Events: {}", preview.event_count)
                            } else {
                                format!("异常事件：{} 条", preview.event_count)
                            };
                            pill_chip(
                                ui,
                                &events_badge,
                                Palette::SURFACE_2,
                                Palette::BORDER,
                                Palette::SLATE_600,
                            );
                        });

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(loc.t(
                                "以下为即将上传的完整脱敏 JSON 内容（不含 API Key、密码或个人路径）：",
                                "Exact redacted JSON payload to be uploaded (no API keys, passwords, or local paths):",
                            ))
                            .size(11.5)
                            .color(Palette::INK_SUB),
                        );

                        ui.add_space(5.0);
                        Frame::new()
                            .fill(Palette::SURFACE)
                            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ScrollArea::vertical()
                                    .id_salt("diag_report_preview_scroll")
                                    .max_height(210.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(&preview.payload_json)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(Palette::SLATE_600),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                    });
                            });

                        ui.add_space(9.0);
                        Frame::new()
                            .fill(Palette::ACCENT_SOFT)
                            .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(11, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    Label::new(
                                        RichText::new(loc.t(
                                            "隐私与保留说明：仅上传上方展示的脱敏诊断 JSON，用于排查连接与配置问题；服务器最多保留 30 天后自动删除。",
                                            "Privacy & 30-day retention: Only the redacted JSON above is uploaded for troubleshooting and is automatically deleted after 30 days.",
                                        ))
                                        .size(11.5)
                                        .color(Palette::INK_SUB),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(3.0);
                                if link_button(
                                    ui,
                                    loc.t("查看隐私政策 ↗", "Privacy Policy ↗"),
                                    11.5,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::OpenExternal(PRIVACY_URL.to_owned()));
                                }
                            });

                        if let Some(err) = &model.diagnostic_upload.error {
                            ui.add_space(8.0);
                            Frame::new()
                                .fill(Palette::ERR_BG)
                                .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(err).size(11.5).color(Palette::ERR_INK),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let confirm_label = if model.diagnostic_upload.uploading {
                                loc.t("上传中…", "Uploading…")
                            } else {
                                loc.t("确认上传", "Confirm Upload")
                            };
                            if ui
                                .add_enabled_ui(!model.diagnostic_upload.uploading, |ui| {
                                    primary_button(
                                        ui,
                                        confirm_label,
                                        Some(vec2(0.0, 31.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::ConfirmDiagnosticReportUpload(
                                    preview.payload_json,
                                ));
                            }
                            if ui
                                .add_enabled_ui(!model.diagnostic_upload.uploading, |ui| {
                                    secondary_button(
                                        ui,
                                        loc.t("取消", "Cancel"),
                                        Some(vec2(0.0, 31.0)),
                                        12.5,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::CloseDiagnosticUploadModal);
                            }
                            if model.diagnostic_upload.uploading {
                                ui.spinner();
                            }
                        });
                    } else if let Some(err) = &model.diagnostic_upload.error {
                        Frame::new()
                            .fill(Palette::ERR_BG)
                            .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(11, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    Label::new(
                                        RichText::new(err).size(12.0).color(Palette::ERR_INK),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(12.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if primary_button(
                                ui,
                                loc.t("重试", "Retry"),
                                Some(vec2(0.0, 30.0)),
                                12.0,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::OpenDiagnosticUploadModal);
                            }
                            if secondary_button(
                                ui,
                                loc.t("取消", "Cancel"),
                                Some(vec2(0.0, 30.0)),
                                12.0,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::CloseDiagnosticUploadModal);
                            }
                        });
                    }
                });
        });
}
