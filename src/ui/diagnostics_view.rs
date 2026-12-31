use crate::desktop::Client;
use crate::ui::components::{
    UiIcon, accent_soft_button, card_frame, external_link, horizontal_divider, icon_button,
    icon_label, pill_chip, primary_button, quiet_button, quiet_button_colored,
    quiet_link_with_arrow, secondary_button, status_badge,
};
use crate::ui::i18n::Locale;
use crate::ui::model::{
    AccountPanel, AppModel, BadgeTone, ClientOperation, PRIVACY_URL, client_display_name,
    client_index, client_protocol_label,
};
use crate::ui::theme::{Palette, text_semibold};
use crate::ui::view::UiAction;
use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Order,
    RichText, ScrollArea, Sense, Shadow, Stroke, Ui, vec2,
};

pub(super) fn render_diagnostics_tab(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    render_diagnostics_toolbar(ui, model, actions);
    ui.add_space(12.0);

    let visible = model.visible_clients();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for client in visible {
                render_diagnostic_client_row(ui, model, client, actions);
                ui.add_space(8.0);
            }
        });
}

fn render_diagnostics_toolbar(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let loc = model.locale;
    let visible = model.visible_clients();
    let total_count = visible.len();
    let testable_count = visible
        .iter()
        .filter(|&&c| model.client_state(c).key_mask.is_some())
        .count();
    let can_run_all = !model.busy && !model.diagnostics_running && testable_count > 0;
    let run_label = if model.diagnostics_running {
        loc.t("检测中…", "Testing…")
    } else {
        loc.t("全部检测", "Run All")
    };

    card_frame()
        .inner_margin(Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 40.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let run_btn = ui
                        .add_enabled_ui(can_run_all, |ui| {
                            primary_button(ui, run_label, Some(vec2(96.0, 32.0)), 13.0)
                        })
                        .inner;
                    let run_btn = if testable_count == 0 {
                        run_btn.on_disabled_hover_text(loc.t(
                            "请先在「客户端」页至少配置一个客户端",
                            "Configure at least one client in Clients first",
                        ))
                    } else {
                        let tip = if loc.is_en() {
                            format!(
                                "Test connectivity & latency for {testable_count} configured client(s)"
                            )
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
                        vec2(left_w, 40.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(text_semibold(
                                    loc.t("连接与环境诊断", "Connection & Environment Diagnostics"),
                                    16.5,
                                    Palette::INK,
                                ));
                                if model.diagnostics_running {
                                    ui.spinner();
                                }
                            });
                            let sub = if loc.is_en() {
                                format!("Testable {testable_count} / {total_count}")
                            } else {
                                format!("已配置可检测 {testable_count} / {total_count}")
                            };
                            ui.add(
                                Label::new(RichText::new(sub).size(12.5).color(Palette::MUTED))
                                    .truncate(),
                            );
                        },
                    );
                },
            );
        });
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
                "建议：API Key 无效或已撤销，请在「客户端」重新配置。",
                "Tip: API key is invalid or revoked. Reconfigure in Clients.",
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
                "建议：额度不足或套餐已到期，请前往「账号」激活或绑定自有 Key。",
                "Tip: Quota exhausted or plan expired. Activate or bind a key in Account.",
            ),
            true,
        )
    } else if lower.contains("429") || detail.contains("频率") || detail.contains("限流") {
        (
            loc.t(
                "建议：触发请求速率限制，请稍后重试或升级更高并发套餐。",
                "Tip: Rate limit reached. Retry shortly or upgrade your plan.",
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
                "建议：请检查本机网络或代理设置后重试。",
                "Tip: Check your network or proxy settings and retry.",
            ),
            false,
        )
    } else {
        (
            loc.t(
                "建议：请检查配置文件与 Key 状态，必要时在「客户端」恢复后重配。",
                "Tip: Check config and API key, or restore & reconfigure in Clients.",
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
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Row 1: Client Name, Version, Protocol/Model/Key chips, Status & Latency, Single-test button
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(text_semibold(
                    client_display_name(client),
                    14.5,
                    Palette::INK,
                ));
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
                ui.label(RichText::new(install_tag).size(12.0).color(Palette::MUTED));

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
                if let Some(mask) = &state.key_mask {
                    pill_chip(
                        ui,
                        &format!("Key: {mask}"),
                        Palette::SURFACE,
                        Palette::BORDER,
                        Palette::SLATE_600,
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add_enabled_ui(card.can_test_inference, |ui| {
                            secondary_button(
                                ui,
                                loc.t("测试", "Test"),
                                Some(vec2(60.0, 28.0)),
                                12.0,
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

            // Row 2: Config Path + Copy + Open Folder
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
                                    12.0,
                                    Palette::ACCENT_INK,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            actions.push(UiAction::OpenConfigDir(client));
                        }
                        if quiet_button(ui, loc.t("复制", "Copy"), 12.0).clicked() {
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
                                            .size(12.0)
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
                                    .size(12.0)
                                    .color(Palette::MUTED),
                                );
                            },
                        );
                    }
                },
            );

            // Row 3: Diagnostic Detail & Actionable Hint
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
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(err).size(12.0).color(Palette::ERR_INK))
                                .wrap(),
                        );
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(hint).size(12.0).color(Palette::INK_SUB));
                            if show_plan_cta
                                && quiet_link_with_arrow(
                                    ui,
                                    loc.t("前往账号激活", "Activate in Account"),
                                    12.0,
                                    Palette::ACCENT,
                                )
                                .clicked()
                            {
                                actions.push(UiAction::OpenAccountView {
                                    panel: AccountPanel::Profile,
                                    from_welcome: false,
                                    post_login_route: None,
                                });
                            }
                        });
                    });
            } else if let Some(entry) = diag.filter(|d| d.ok) {
                ui.add_space(5.0);
                horizontal_divider(ui);
                ui.add_space(5.0);
                icon_label(
                    ui,
                    UiIcon::Check,
                    &entry.detail,
                    12.0,
                    false,
                    Palette::OK_INK,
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
                        ui.label(text_semibold(
                            loc.t("上传诊断报告", "Upload Diagnostic Report"),
                            15.5,
                            Palette::INK,
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled_ui(can_close, |ui| {
                                    icon_button(
                                        ui,
                                        UiIcon::Close,
                                        vec2(26.0, 26.0),
                                        11.0,
                                        Palette::SLATE_600,
                                        Palette::SURFACE_2,
                                        Palette::INK,
                                    )
                                })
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
                                    "正在生成诊断预览…",
                                    "Generating diagnostic preview…",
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
                                12.5,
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
                                icon_label(
                                    ui,
                                    UiIcon::Check,
                                    loc.t("诊断报告已上传", "Diagnostic Report Uploaded"),
                                    13.5,
                                    true,
                                    Palette::OK_INK,
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(loc.t(
                                            "请将下方报告编号提供给技术支持以便快速排查，报告 30 天后自动清理。",
                                            "Share the report ID below with support (auto-deleted after 30 days).",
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
                            ui.label(RichText::new(exp_label).size(12.0).color(Palette::MUTED));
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
                                format!("Recent issues: {}", preview.event_count)
                            } else {
                                format!("近期异常记录：{} 条", preview.event_count)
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
                                "预览诊断信息（已隐藏密钥与路径）：",
                                "Diagnostic info preview (keys & local paths hidden):",
                            ))
                            .size(12.0)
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
                                                    .size(12.0)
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
                                            "仅上传上方脱敏摘要（不含密钥与本地路径），服务器最多保留 30 天后自动删除。",
                                            "Only the anonymized summary above (no keys or paths) is uploaded and auto-deleted after 30 days.",
                                        ))
                                        .size(12.0)
                                        .color(Palette::INK_SUB),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                if external_link(
                                    ui,
                                    loc.t("查看隐私政策", "Privacy Policy"),
                                    12.0,
                                    false,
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
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(err).size(12.0).color(Palette::ERR_INK),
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
                                12.5,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::OpenDiagnosticUploadModal);
                            }
                            if secondary_button(
                                ui,
                                loc.t("取消", "Cancel"),
                                Some(vec2(0.0, 30.0)),
                                12.5,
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
