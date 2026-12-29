use crate::ui::i18n::Locale;
use crate::ui::model::BadgeTone;
use crate::ui::theme::{Metrics, Palette};
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, Rect, Response,
    RichText, Sense, Shadow, Stroke, Ui, Vec2, pos2, vec2,
};

pub fn primary_button(
    ui: &mut Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Palette::ACCENT;
        w.inactive.bg_fill = Palette::ACCENT;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        w.hovered.weak_bg_fill = Palette::ACCENT_HOVER;
        w.hovered.bg_fill = Palette::ACCENT_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        w.active.weak_bg_fill = Palette::ACCENT_ACTIVE;
        w.active.bg_fill = Palette::ACCENT_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_ACTIVE);
        w.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        let mut btn = Button::new(
            RichText::new(text)
                .size(font_size)
                .strong()
                .color(Color32::WHITE),
        )
        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS));
        if let Some(size) = min_size {
            if size.x > 0.0 {
                ui.add_sized(size, btn)
            } else {
                btn = btn.min_size(size);
                ui.add(btn)
            }
        } else {
            ui.add(btn)
        }
    })
    .inner
}

pub fn secondary_button(
    ui: &mut Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Palette::CARD;
        w.inactive.bg_fill = Palette::CARD;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_HOVER);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
        w.hovered.weak_bg_fill = Palette::SURFACE_2;
        w.hovered.bg_fill = Palette::SURFACE_2;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
        w.active.weak_bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
        w.active.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
        let mut btn = Button::new(RichText::new(text).size(font_size).color(Palette::INK))
            .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS));
        if let Some(size) = min_size {
            if size.x > 0.0 {
                ui.add_sized(size, btn)
            } else {
                btn = btn.min_size(size);
                ui.add(btn)
            }
        } else {
            ui.add(btn)
        }
    })
    .inner
}

pub fn accent_soft_button(
    ui: &mut Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Palette::ACCENT_SOFT;
        w.inactive.bg_fill = Palette::ACCENT_SOFT;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_INK);
        w.hovered.weak_bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.hovered.bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_BORDER_STRONG);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_INK);
        w.active.weak_bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
        w.active.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_INK);
        let mut btn = Button::new(
            RichText::new(text)
                .size(font_size)
                .strong()
                .color(Palette::ACCENT_INK),
        )
        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS));
        if let Some(size) = min_size {
            if size.x > 0.0 {
                ui.add_sized(size, btn)
            } else {
                btn = btn.min_size(size);
                ui.add(btn)
            }
        } else {
            ui.add(btn)
        }
    })
    .inner
}

pub fn danger_button(
    ui: &mut Ui,
    text: &str,
    min_size: Option<Vec2>,
    font_size: f32,
) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Palette::ERR_BG;
        w.inactive.bg_fill = Palette::ERR_BG;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::ERR_BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::ERR_INK);
        w.hovered.weak_bg_fill = Palette::DANGER_BG_HOVER;
        w.hovered.bg_fill = Palette::DANGER_BG_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::ERR_INK);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::ERR_INK);
        w.active.weak_bg_fill = Palette::ERR_BORDER;
        w.active.bg_fill = Palette::ERR_BORDER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::ERR_INK);
        w.active.fg_stroke = Stroke::new(1.0_f32, Palette::ERR_INK);
        let mut btn = Button::new(
            RichText::new(text)
                .size(font_size)
                .strong()
                .color(Palette::ERR_INK),
        )
        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS));
        if let Some(size) = min_size {
            if size.x > 0.0 {
                ui.add_sized(size, btn)
            } else {
                btn = btn.min_size(size);
                ui.add(btn)
            }
        } else {
            ui.add(btn)
        }
    })
    .inner
}

pub fn quiet_button(ui: &mut Ui, text: &str, font_size: f32) -> Response {
    quiet_button_colored(ui, text, font_size, Palette::INK_SUB)
}

pub fn quiet_button_colored(
    ui: &mut Ui,
    text: &str,
    font_size: f32,
    color: Color32,
) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0_f32, color);
        w.hovered.weak_bg_fill = Palette::SURFACE_2;
        w.hovered.bg_fill = Palette::SURFACE_2;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0_f32, color);
        w.active.weak_bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0_f32, color);
        ui.add(
            Button::new(RichText::new(text).size(font_size).color(color))
                .corner_radius(CornerRadius::same(6))
                .min_size(vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn link_button(ui: &mut Ui, text: &str, font_size: f32) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
        w.hovered.weak_bg_fill = Palette::ACCENT_SOFT;
        w.hovered.bg_fill = Palette::ACCENT_SOFT;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        w.active.weak_bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_fill = Palette::ACCENT_SOFT_HOVER;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
        ui.add(
            Button::new(
                RichText::new(text)
                    .size(font_size)
                    .strong()
                    .color(Palette::ACCENT),
            )
            .corner_radius(CornerRadius::same(5)),
        )
    })
    .inner
}

pub fn tab_button(ui: &mut Ui, text: &str, selected: bool, width: f32) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        let fg = if selected {
            Palette::ACCENT_INK
        } else {
            Palette::SLATE_600
        };
        if selected {
            w.inactive.weak_bg_fill = Palette::CARD;
            w.inactive.bg_fill = Palette::CARD;
            w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
            w.hovered.weak_bg_fill = Palette::CARD;
            w.hovered.bg_fill = Palette::CARD;
            w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
        } else {
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 175);
            w.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 175);
            w.hovered.bg_stroke = Stroke::NONE;
        }
        let mut rich = RichText::new(text).size(12.5).color(fg);
        if selected {
            rich = rich.strong();
        }
        ui.add_sized(
            vec2(width, 28.0),
            Button::new(rich).corner_radius(CornerRadius::same(6)),
        )
    })
    .inner
}

pub fn sidebar_nav_item(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    badge: Option<(&str, bool)>,
) -> Response {
    let width = ui.available_width();
    let height = 35.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());

    let (bg, border, fg) = if selected {
        (
            Palette::ACCENT_SOFT,
            Stroke::new(1.0_f32, Palette::ACCENT_BORDER),
            Palette::INK,
        )
    } else if resp.hovered() {
        (Palette::SURFACE_2, Stroke::NONE, Palette::INK)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, Palette::INK_SUB)
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        border,
        egui::StrokeKind::Inside,
    );

    if selected {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 4.0, rect.top() + 8.0),
            vec2(3.0, rect.height() - 16.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), Palette::ACCENT);
    }

    let text_x = rect.left() + 14.0;
    let font = FontId::proportional(13.5);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, fg));
    let text_y = rect.center().y - galley.size().y * 0.5;
    ui.painter().galley(pos2(text_x, text_y), galley, fg);
    if selected {
        // Subtle faux-bold reinforcement for crisp active legibility across CJK & Latin
        let bold_galley = ui.fonts(|f| {
            f.layout_no_wrap(label.to_owned(), FontId::proportional(13.5), fg)
        });
        ui.painter()
            .galley(pos2(text_x + 0.35, text_y), bold_galley, fg);
    }

    if let Some((badge_text, warn)) = badge {
        let (b_bg, b_fg) = if warn {
            (Palette::WARN_BG, Palette::WARN_INK)
        } else {
            (Palette::ACCENT_SOFT_HOVER, Palette::ACCENT_INK)
        };
        let b_font = FontId::proportional(10.5);
        let b_galley = ui.fonts(|f| f.layout_no_wrap(badge_text.to_owned(), b_font, b_fg));
        let b_w = b_galley.size().x + 10.0;
        let b_h = 18.0;
        let b_rect = Rect::from_min_size(
            pos2(rect.right() - b_w - 8.0, rect.center().y - b_h * 0.5),
            vec2(b_w, b_h),
        );
        ui.painter()
            .rect_filled(b_rect, CornerRadius::same(9), b_bg);
        ui.painter().galley(
            pos2(
                b_rect.center().x - b_galley.size().x * 0.5,
                b_rect.center().y - b_galley.size().y * 0.5,
            ),
            b_galley,
            b_fg,
        );
    }

    resp
}

pub fn toggle_switch(ui: &mut Ui, checked: bool, enabled: bool) -> Response {
    let desired = vec2(38.0, 21.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let radius = rect.height() * 0.5;

    let bg = if !enabled {
        Palette::BORDER
    } else if checked {
        if resp.hovered() {
            Palette::ACCENT_HOVER
        } else {
            Palette::ACCENT
        }
    } else if resp.hovered() {
        Palette::BORDER_HOVER
    } else {
        Palette::CODE_BORDER
    };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius.round() as u8), bg);

    let knob_r = radius - 2.5;
    let knob_x = if checked {
        rect.right() - radius
    } else {
        rect.left() + radius
    };
    let knob_color = if enabled {
        Color32::WHITE
    } else {
        Palette::SURFACE
    };
    ui.painter()
        .circle_filled(pos2(knob_x, rect.center().y), knob_r, knob_color);

    resp
}

/// Renders an inline non-modal 2-step confirmation bar.
/// Returns `(confirmed, cancelled)`.
pub fn inline_confirm_strip(
    ui: &mut Ui,
    title: &str,
    detail: &str,
    confirm_label: &str,
    enabled: bool,
    locale: Locale,
) -> (bool, bool) {
    let mut confirmed = false;
    let mut cancelled = false;
    Frame::new()
        .fill(Palette::WARN_BG)
        .stroke(Stroke::new(1.0_f32, Palette::WARN_BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    RichText::new(title)
                        .size(13.0)
                        .strong()
                        .color(Palette::WARN_INK),
                );
                if !detail.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(detail)
                                .size(12.0)
                                .color(Palette::WARN_SUB),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            primary_button(ui, confirm_label, Some(vec2(0.0, 28.0)), 12.5)
                        })
                        .inner
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            secondary_button(
                                ui,
                                locale.t("取消", "Cancel"),
                                Some(vec2(0.0, 28.0)),
                                12.5,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        cancelled = true;
                    }
                });
            });
        });
    (confirmed, cancelled)
}

pub fn step_header(ui: &mut Ui, num: &str, title: &str, badge: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        pill_chip(ui, num, Palette::ACCENT, Palette::ACCENT, Color32::WHITE);
        ui.label(RichText::new(title).size(13.0).strong().color(Palette::INK));
        if let Some(b) = badge {
            pill_chip(
                ui,
                b,
                Palette::WARN_BG,
                Palette::WARN_BORDER,
                Palette::WARN_INK,
            );
        }
    });
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_relative_check_time(checked_at_unix: u64, locale: Locale) -> String {
    if checked_at_unix == 0 {
        return locale.t("尚未检查", "Never").into();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let diff = now.saturating_sub(checked_at_unix);
    if diff < 60 {
        locale.t("刚刚", "Just now").into()
    } else if diff < 3600 {
        let mins = diff / 60;
        if locale.is_en() {
            format!("{mins}m ago")
        } else {
            format!("{mins} 分钟前")
        }
    } else if diff < 86400 {
        let hrs = diff / 3600;
        if locale.is_en() {
            format!("{hrs}h ago")
        } else {
            format!("{hrs} 小时前")
        }
    } else {
        let days = diff / 86400;
        if locale.is_en() {
            format!("{days}d ago")
        } else {
            format!("{days} 天前")
        }
    }
}

pub fn status_badge(ui: &mut Ui, text: &str, tone: BadgeTone) {
    let (bg, border, fg, dot) = match tone {
        BadgeTone::Connected => (
            Palette::OK_BG,
            Palette::OK_BORDER,
            Palette::OK_INK,
            Palette::OK_DOT,
        ),
        BadgeTone::Attention => (
            Palette::WARN_BG,
            Palette::WARN_BORDER,
            Palette::WARN_INK,
            Palette::WARN_DOT,
        ),
        BadgeTone::Neutral => (
            Palette::SURFACE_2,
            Palette::BORDER,
            Palette::SLATE_600,
            Palette::MUTED,
        ),
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "● ",
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(9.5),
            color: dot,
            valign: Align::Center,
            ..Default::default()
        },
    );
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(11.5),
            color: fg,
            valign: Align::Center,
            ..Default::default()
        },
    );
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(Metrics::PILL_RADIUS))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(job);
        });
}

pub fn status_dot(ui: &mut Ui, color: Color32, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(radius * 2.0 + 1.0, radius * 2.0 + 1.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, color);
}

pub fn pill_chip(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) -> Response {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg))
        })
        .inner
}

pub fn progress_bar(ui: &mut Ui, percent: u8, warn: bool) {
    let (bar_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(4), Palette::BORDER);
    let fill_w = bar_rect.width() * (f32::from(percent.min(100)) / 100.0);
    if fill_w > 0.0 {
        let fill_rect = Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height()));
        let fill_color = if warn {
            Palette::WARN_INK
        } else {
            Palette::ACCENT
        };
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(4), fill_color);
    }
}

pub fn horizontal_divider(ui: &mut Ui) {
    let sep = ui.available_rect_before_wrap();
    let inset = 2.0_f32.min((sep.width() * 0.05).max(0.0));
    ui.painter().line_segment(
        [
            pos2(sep.left() + inset, sep.top()),
            pos2(sep.right() - inset, sep.top()),
        ],
        Stroke::new(1.0_f32, Palette::DIVIDER),
    );
    ui.add_space(1.0);
}

pub fn labeled_divider(ui: &mut Ui, label: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let font = FontId::proportional(11.5);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, Palette::MUTED));
    let text_w = galley.size().x;
    let gap = 12.0;
    let cy = rect.center().y;
    let left_end = (rect.center().x - text_w * 0.5 - gap).max(rect.left());
    let right_start = (rect.center().x + text_w * 0.5 + gap).min(rect.right());
    if left_end > rect.left() + 4.0 {
        ui.painter().line_segment(
            [pos2(rect.left(), cy), pos2(left_end, cy)],
            Stroke::new(1.0_f32, Palette::DIVIDER),
        );
    }
    if right_start < rect.right() - 4.0 {
        ui.painter().line_segment(
            [pos2(right_start, cy), pos2(rect.right(), cy)],
            Stroke::new(1.0_f32, Palette::DIVIDER),
        );
    }
    ui.painter().galley(
        pos2(
            rect.center().x - text_w * 0.5,
            cy - galley.size().y * 0.5,
        ),
        galley,
        Palette::MUTED,
    );
}

pub fn profile_stat_card(ui: &mut Ui, label: &str, value: &str, width: f32) {
    let inner_w = (width - 24.0).max(80.0);
    Frame::new()
        .fill(Palette::CANVAS)
        .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(
                    Label::new(RichText::new(label).size(11.5).color(Palette::MUTED)).truncate(),
                );
                ui.add(
                    Label::new(RichText::new(value).size(13.5).strong().color(Palette::INK))
                        .truncate(),
                )
                .on_hover_text(value);
            });
        });
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(Palette::CARD)
        .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
        .shadow(Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Palette::CARD_SHADOW,
        })
        .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 14))
}

pub fn copyable_value_box(
    ui: &mut Ui,
    display_text: &str,
    copy_label: &str,
    copied: bool,
    enabled: bool,
    locale: Locale,
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(Palette::CODE_BG)
        .stroke(Stroke::new(1.0_f32, Palette::CODE_BORDER))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 26.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let btn_text = if copied {
                        locale.t("✓ 已复制", "✓ Copied")
                    } else {
                        copy_label
                    };
                    let resp = ui
                        .add_enabled_ui(enabled, |ui| {
                            if copied {
                                accent_soft_button(ui, btn_text, Some(vec2(72.0, 24.0)), 11.5)
                            } else {
                                secondary_button(ui, btn_text, Some(vec2(64.0, 24.0)), 11.5)
                            }
                        })
                        .inner;
                    if resp.clicked() {
                        clicked = true;
                    }
                    ui.add_space(6.0);
                    let left_w = ui.available_width().max(40.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 22.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(display_text)
                                        .monospace()
                                        .size(12.0)
                                        .color(Palette::INK),
                                )
                                .truncate(),
                            )
                            .on_hover_text(display_text);
                        },
                    );
                },
            );
        });
    clicked
}

pub fn ellipsize_to_width(ui: &Ui, text: &str, font_id: FontId, max_width: f32) -> String {
    ui.fonts(|fonts| {
        let total = fonts
            .layout_no_wrap(text.to_owned(), font_id.clone(), Palette::INK)
            .size()
            .x;
        if total <= max_width {
            return text.to_owned();
        }
        let ellipsis_w = fonts.glyph_width(&font_id, '…');
        let budget = (max_width - ellipsis_w).max(0.0);
        let mut used = 0.0_f32;
        let mut out = String::new();
        for ch in text.chars() {
            let w = fonts.glyph_width(&font_id, ch);
            if used + w > budget && !out.is_empty() {
                break;
            }
            used += w;
            out.push(ch);
        }
        out.push('…');
        out
    })
}

pub fn format_date_short(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 10
        && trimmed.as_bytes().get(4) == Some(&b'-')
        && trimmed.as_bytes().get(7) == Some(&b'-')
    {
        return trimmed[..10].to_owned();
    }
    trimmed.to_owned()
}
