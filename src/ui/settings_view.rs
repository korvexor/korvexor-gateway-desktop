use crate::desktop::autostart::AutostartStatus;
use crate::desktop::updater::UpdateUiState;
use crate::desktop::worker::SupportDir;
use crate::gateway::GATEWAY_ROOT;
use crate::ui::components::{
    accent_soft_button, card_frame, copyable_value_box, danger_button, format_bytes,
    format_relative_check_time, horizontal_divider, inline_confirm_strip, pill_chip,
    primary_button, progress_bar, quiet_button, secondary_button, toggle_switch,
};
use crate::ui::model::{
    AppModel, InlineConfirm, PRIVACY_URL, REFUND_URL, TERMS_URL, WEBSITE_URL, clamped_percent,
};
use crate::ui::theme::Palette;
use crate::ui::view::UiAction;
use egui::{Align, CornerRadius, Frame, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui, vec2};

pub(super) fn render_settings_view(
    ui: &mut Ui,
    model: &AppModel,
    actions: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some((msg, is_warn)) = &model.settings_feedback {
                let (bg, border, fg) = if *is_warn {
                    (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
                } else {
                    (Palette::OK_BG, Palette::OK_BORDER, Palette::OK_INK)
                };
                Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(Label::new(RichText::new(msg).size(12.0).color(fg)).wrap());
                    });
                ui.add_space(10.0);
            }

            render_updates_section(ui, model, actions);
            ui.add_space(12.0);
            render_autostart_section(ui, model, actions);
            ui.add_space(12.0);
            render_display_section(ui, model, actions);
            ui.add_space(12.0);
            render_gateway_and_data_section(ui, model, actions);
            ui.add_space(12.0);
            render_about_section(ui, model, actions);
            ui.add_space(10.0);
        });
}

fn render_updates_section(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let checking = matches!(model.update_state, UpdateUiState::Checking { .. });
    let installing = matches!(model.update_state, UpdateUiState::Installing { .. });
    let downloading = matches!(model.update_state, UpdateUiState::Downloading { .. });
    let can_check = !model.busy && !checking && !installing && !downloading;

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Header Row
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("软件更新")
                    .size(15.0)
                    .strong()
                    .color(Palette::INK),
            );
            pill_chip(
                ui,
                &format!("v{}", model.app_version),
                Palette::SURFACE_2,
                Palette::BORDER,
                Palette::SLATE_600,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let check_label = if checking { "检查中…" } else { "检查更新" };
                if ui
                    .add_enabled_ui(can_check, |ui| {
                        secondary_button(ui, check_label, Some(vec2(0.0, 28.0)), 12.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::CheckUpdateManual);
                }
            });
        });

        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "上次检查：{} · 更新包经 Ed25519 数字签名与 SHA-256 双重校验",
                format_relative_check_time(model.settings.last_update_check_unix)
            ))
            .size(11.5)
            .color(Palette::MUTED),
        );

        ui.add_space(10.0);

        // Live Update State Panel
        match &model.update_state {
            UpdateUiState::Unavailable { reason } => {
                Frame::new()
                    .fill(Palette::SURFACE)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(RichText::new(reason).size(12.0).color(Palette::MUTED))
                                .wrap(),
                        );
                    });
            }
            UpdateUiState::Idle { .. } => {
                if let Some(skipped) = &model.settings.skipped_version {
                    Frame::new()
                        .fill(Palette::SURFACE)
                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("已跳过版本 v{skipped}（点击「立即检查更新」可重新获取）"))
                                        .size(12.0)
                                        .color(Palette::MUTED),
                                );
                            });
                        });
                }
            }
            UpdateUiState::Checking { .. } => {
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
                                RichText::new("正在向官方发布通道检查新版本…")
                                    .size(12.5)
                                    .color(Palette::ACCENT_INK),
                            );
                        });
                    });
            }
            UpdateUiState::UpToDate { .. } => {
                Frame::new()
                    .fill(Palette::OK_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("✓ 当前 v{} 已是最新版本", model.app_version))
                                .size(12.5)
                                .strong()
                                .color(Palette::OK_INK),
                        );
                    });
            }
            UpdateUiState::Available { update } => {
                Frame::new()
                    .fill(Palette::ACCENT_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::ACCENT_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("发现新版本 v{}", update.version))
                                    .size(13.5)
                                    .strong()
                                    .color(Palette::ACCENT_INK),
                            );
                            if let Some(sz) = update.size {
                                pill_chip(
                                    ui,
                                    &format_bytes(sz),
                                    Palette::CARD,
                                    Palette::ACCENT_BORDER,
                                    Palette::ACCENT_INK,
                                );
                            }
                        });
                        if let Some(notes) = update.notes.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(RichText::new(notes).size(12.0).color(Palette::INK_SUB))
                                    .wrap(),
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            if primary_button(ui, "下载更新", Some(vec2(0.0, 30.0)), 12.5)
                                .clicked()
                            {
                                actions.push(UiAction::DownloadUpdate(update.clone()));
                            }
                            if quiet_button(ui, "跳过", 12.0).clicked() {
                                actions.push(UiAction::SkipUpdateVersion(update.version.clone()));
                            }
                        });
                    });
            }
            UpdateUiState::Downloading {
                version,
                downloaded,
                total,
                notes,
            } => {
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
                                RichText::new(format!("正在后台下载 v{version}（不影响当前操作）"))
                                    .size(12.5)
                                    .strong()
                                    .color(Palette::ACCENT_INK),
                            );
                            if let Some(total) = *total
                                && total > 0
                            {
                                let pct = clamped_percent(*downloaded, total);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} ({pct}%)",
                                            format_bytes(*downloaded),
                                            format_bytes(total)
                                        ))
                                        .monospace()
                                        .size(11.5)
                                        .color(Palette::ACCENT_INK),
                                    );
                                });
                            }
                        });
                        if let Some(total) = *total
                            && total > 0
                        {
                            ui.add_space(6.0);
                            progress_bar(ui, clamped_percent(*downloaded, total), false);
                        }
                        if let Some(notes) = notes.as_deref().filter(|s| !s.trim().is_empty()) {
                            ui.add_space(5.0);
                            ui.add(
                                Label::new(RichText::new(notes).size(11.5).color(Palette::SLATE_600))
                                    .wrap(),
                            );
                        }
                        ui.add_space(8.0);
                        if secondary_button(ui, "取消", Some(vec2(0.0, 28.0)), 12.0).clicked() {
                            actions.push(UiAction::CancelUpdateDownload);
                        }
                    });
            }
            UpdateUiState::ReadyToInstall { staged } => {
                Frame::new()
                    .fill(Palette::OK_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::OK_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "✓ v{} 已下载并完成安全签名校验",
                                    staged.version
                                ))
                                .size(13.5)
                                .strong()
                                .color(Palette::OK_INK),
                            );
                            pill_chip(
                                ui,
                                &format_bytes(staged.size_bytes),
                                Palette::CARD,
                                Palette::OK_BORDER,
                                Palette::OK_INK,
                            );
                        });
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "你可以随时继续当前工作，准备好后再手动点击安装重启。",
                                )
                                .size(12.0)
                                .color(Palette::INK_SUB),
                            )
                            .wrap(),
                        );
                        if let Some(notes) = staged.notes.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(RichText::new(notes).size(12.0).color(Palette::SLATE_600))
                                    .wrap(),
                            );
                        }

                        if matches!(
                            &model.pending_confirm,
                            Some(InlineConfirm::InstallUpdate(v)) if v == &staged.version
                        ) {
                            ui.add_space(8.0);
                            let detail = if cfg!(windows) {
                                "应用将退出并启动官方安装程序；安装完成（或取消 UAC）后会自动重新打开 Korvexor Gateway。"
                            } else {
                                "应用将替换程序包并在完成后自动重新打开 Korvexor Gateway。"
                            };
                            let (confirmed, cancelled) = inline_confirm_strip(
                                ui,
                                &format!("确认立即安装 v{} 并重启？", staged.version),
                                detail,
                                "安装重启",
                                !model.busy,
                            );
                            if confirmed {
                                actions.push(UiAction::ExecuteConfirm(
                                    InlineConfirm::InstallUpdate(staged.version.clone()),
                                ));
                            } else if cancelled {
                                actions.push(UiAction::CancelConfirm);
                            }
                        } else {
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                if ui
                                    .add_enabled_ui(!model.busy, |ui| {
                                        primary_button(
                                            ui,
                                            "安装重启",
                                            Some(vec2(0.0, 32.0)),
                                            12.5,
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    actions.push(UiAction::RequestConfirm(
                                        InlineConfirm::InstallUpdate(staged.version.clone()),
                                    ));
                                }
                                if ui
                                    .add_enabled_ui(!model.busy, |ui| quiet_button(ui, "跳过", 12.0))
                                    .inner
                                    .clicked()
                                {
                                    actions
                                        .push(UiAction::SkipUpdateVersion(staged.version.clone()));
                                }
                            });
                        }
                    });
            }
            UpdateUiState::Installing { version } => {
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
                                RichText::new(format!("正在复核签名并启动 v{version} 安装程序…"))
                                    .size(12.5)
                                    .color(Palette::ACCENT_INK),
                            );
                        });
                    });
            }
            UpdateUiState::Error { message, retryable } => {
                Frame::new()
                    .fill(Palette::ERR_BG)
                    .stroke(Stroke::new(1.0_f32, Palette::ERR_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(message).size(12.0).color(Palette::ERR_INK),
                            )
                            .wrap(),
                        );
                        if *retryable {
                            ui.add_space(6.0);
                            if ui
                                .add_enabled_ui(!model.busy, |ui| {
                                    secondary_button(ui, "重试", Some(vec2(0.0, 28.0)), 12.0)
                                })
                                .inner
                                .clicked()
                            {
                                actions.push(UiAction::CheckUpdateManual);
                            }
                        }
                    });
            }
        }

        ui.add_space(12.0);
        horizontal_divider(ui);
        ui.add_space(10.0);

        // Toggle: Auto Check Updates
        render_setting_toggle_row(
            ui,
            "自动检查更新",
            "应用启动时及每 4 小时在后台静默检查新版本。",
            model.settings.auto_check_updates,
            !model.busy,
            || {
                let mut next = model.settings.clone();
                next.auto_check_updates = !next.auto_check_updates;
                actions.push(UiAction::SaveSettings(next));
            },
        );

        ui.add_space(10.0);

        // Toggle: Auto Download Updates
        render_setting_toggle_row(
            ui,
            "发现新版本时自动在后台下载",
            "下载完成后通知你，由你决定何时安装重启，绝不打断正在进行的工作。",
            model.settings.auto_download_updates,
            !model.busy && model.settings.auto_check_updates,
            || {
                let mut next = model.settings.clone();
                next.auto_download_updates = !next.auto_download_updates;
                actions.push(UiAction::SaveSettings(next));
            },
        );
    });
}

fn render_autostart_section(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    let available = model.autostart_status.is_available();
    let enabled_on_os = model.autostart_status.is_enabled();

    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("启动与系统集成")
                    .size(15.0)
                    .strong()
                    .color(Palette::INK),
            );
            let (badge_text, bg, border, fg) = match &model.autostart_status {
                AutostartStatus::Enabled => (
                    "已启用",
                    Palette::OK_BG,
                    Palette::OK_BORDER,
                    Palette::OK_INK,
                ),
                AutostartStatus::Disabled => (
                    "未启用",
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::MUTED,
                ),
                AutostartStatus::DisabledBySystem => (
                    "被系统禁用",
                    Palette::WARN_BG,
                    Palette::WARN_BORDER,
                    Palette::WARN_INK,
                ),
                AutostartStatus::Unavailable(_) => (
                    "仅安装版可用",
                    Palette::SURFACE_2,
                    Palette::BORDER,
                    Palette::MUTED,
                ),
            };
            pill_chip(ui, badge_text, bg, border, fg);
        });

        ui.add_space(10.0);

        let desc = match &model.autostart_status {
            AutostartStatus::Unavailable(reason) => reason.as_str(),
            _ => "登录系统时自动启动 Korvexor Gateway，无需手动打开。",
        };
        render_setting_toggle_row(
            ui,
            "开机自动启动",
            desc,
            enabled_on_os,
            available && !model.busy,
            || {
                actions.push(UiAction::SetLaunchOnStartup(!enabled_on_os));
            },
        );

        if matches!(model.autostart_status, AutostartStatus::DisabledBySystem) {
            ui.add_space(8.0);
            Frame::new()
                .fill(Palette::WARN_BG)
                .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(
                            RichText::new(
                                "提示：此启动项当前在 Windows 任务管理器「启动应用」中被禁用。重新开启上方开关可尝试恢复启用。",
                            )
                            .size(11.5)
                            .color(Palette::WARN_INK),
                        )
                        .wrap(),
                    );
                });
        }

        ui.add_space(10.0);
        render_setting_toggle_row(
            ui,
            "关闭窗口时最小化到系统托盘",
            "点击右上角关闭按钮时隐藏至托盘后台保活，点击托盘图标随时唤起。",
            model.settings.close_to_tray,
            !model.busy,
            || {
                let mut next = model.settings.clone();
                next.close_to_tray = !next.close_to_tray;
                actions.push(UiAction::SaveSettings(next));
            },
        );

        ui.add_space(10.0);
        render_setting_toggle_row(
            ui,
            "开机自启时最小化窗口",
            "开机自动拉起时不抢占前台焦点，直接隐藏至系统托盘。",
            model.settings.start_minimized_on_autostart,
            available && !model.busy,
            || {
                let mut next = model.settings.clone();
                next.start_minimized_on_autostart = !next.start_minimized_on_autostart;
                actions.push(UiAction::SaveSettings(next));
            },
        );

        ui.add_space(12.0);
        horizontal_divider(ui);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if ui
                .add_enabled_ui(!model.busy, |ui| {
                    danger_button(ui, "退出应用", Some(vec2(0.0, 30.0)), 12.5)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::QuitApp);
            }
            ui.label(
                RichText::new("完全退出主程序与系统托盘驻留")
                    .size(12.0)
                    .color(Palette::MUTED),
            );
        });
    });
}

fn render_display_section(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("界面与客户端显示")
                .size(15.0)
                .strong()
                .color(Palette::INK),
        );
        ui.add_space(10.0);
        render_setting_toggle_row(
            ui,
            "始终在客户端列表显示 Claude Desktop",
            "默认仅在本机检测到 Claude Desktop 或已配置时展示；开启后将始终显示在列表中。",
            model.settings.show_claude_desktop,
            !model.busy,
            || {
                actions.push(UiAction::ToggleShowClaudeDesktop(
                    !model.settings.show_claude_desktop,
                ));
            },
        );
    });
}

fn render_gateway_and_data_section(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("网关、安全与本地数据")
                .size(15.0)
                .strong()
                .color(Palette::INK),
        );
        ui.add_space(10.0);

        let vault_name = if cfg!(windows) {
            "Windows 系统凭据管理器"
        } else if cfg!(target_os = "macos") {
            "macOS 系统钥匙串"
        } else {
            "系统安全凭据库"
        };
        let run_mode = if model.sandbox {
            "隔离开发模式（不修改真实客户端配置）"
        } else {
            "正式安装模式"
        };

        for (k, v) in [
            ("默认网关节点", GATEWAY_ROOT),
            ("密钥存储方式", vault_name),
            ("剪贴板保护", "复制 API Key 后 60 秒自动清空"),
            ("当前运行模式", run_mode),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                ui.label(
                    RichText::new(format!("{k}："))
                        .size(12.5)
                        .color(Palette::MUTED),
                );
                ui.label(RichText::new(v).size(12.5).color(Palette::INK));
            });
            ui.add_space(4.0);
        }

        if !model.data_dir_display.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new("统一数据目录（设置、日志、下载、更新缓存）")
                    .size(12.0)
                    .color(Palette::INK_SUB),
            );
            ui.add_space(4.0);
            if copyable_value_box(ui, &model.data_dir_display, "复制", false, true) {
                actions.push(UiAction::CopyText {
                    text: model.data_dir_display.clone(),
                    toast: Some(format!("已复制数据目录：{}", model.data_dir_display)),
                });
            }
        }

        ui.add_space(10.0);
        horizontal_divider(ui);
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if ui
                .add_enabled_ui(!model.busy, |ui| {
                    secondary_button(ui, "打开数据目录", Some(vec2(0.0, 30.0)), 12.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OpenSupportDir(SupportDir::AppData));
            }
            if ui
                .add_enabled_ui(!model.busy, |ui| {
                    secondary_button(ui, "打开日志", Some(vec2(0.0, 30.0)), 12.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OpenSupportDir(SupportDir::Logs));
            }
            if ui
                .add_enabled_ui(!model.busy, |ui| {
                    secondary_button(ui, "打开下载", Some(vec2(0.0, 30.0)), 12.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::OpenSupportDir(SupportDir::Downloads));
            }
        });
    });
}

fn render_about_section(ui: &mut Ui, model: &AppModel, actions: &mut Vec<UiAction>) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.label(
                RichText::new(format!("Korvexor Gateway v{}", model.app_version))
                    .size(14.0)
                    .strong()
                    .color(Palette::INK),
            );
            ui.label(
                RichText::new("· 统一管理 AI 编程工具的网关接入与省量体验")
                    .size(12.0)
                    .color(Palette::INK_SUB),
            );
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if accent_soft_button(ui, "控制台 ↗", Some(vec2(0.0, 30.0)), 12.0).clicked() {
                actions.push(UiAction::OpenExternal(model.console_url()));
            }
            if secondary_button(ui, "官网 ↗", Some(vec2(0.0, 30.0)), 12.0).clicked() {
                actions.push(UiAction::OpenExternal(WEBSITE_URL.to_owned()));
            }
            if secondary_button(ui, "服务条款 ↗", Some(vec2(0.0, 30.0)), 12.0).clicked() {
                actions.push(UiAction::OpenExternal(TERMS_URL.to_owned()));
            }
            if secondary_button(ui, "隐私政策 ↗", Some(vec2(0.0, 30.0)), 12.0).clicked() {
                actions.push(UiAction::OpenExternal(PRIVACY_URL.to_owned()));
            }
            if secondary_button(ui, "退款政策 ↗", Some(vec2(0.0, 30.0)), 12.0).clicked() {
                actions.push(UiAction::OpenExternal(REFUND_URL.to_owned()));
            }
        });
    });
}

fn render_setting_toggle_row(
    ui: &mut Ui,
    title: &str,
    description: &str,
    checked: bool,
    enabled: bool,
    on_toggle: impl FnOnce(),
) {
    ui.horizontal(|ui| {
        let toggle_space = 50.0;
        let text_w = (ui.available_width() - toggle_space).max(160.0);
        ui.allocate_ui_with_layout(
            vec2(text_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(text_w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(title)
                        .size(13.0)
                        .strong()
                        .color(if enabled { Palette::INK } else { Palette::MUTED }),
                );
                ui.add(
                    Label::new(
                        RichText::new(description)
                            .size(12.0)
                            .color(Palette::INK_SUB),
                    )
                    .wrap(),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if toggle_switch(ui, checked, enabled).clicked() {
                on_toggle();
            }
        });
    });
}
