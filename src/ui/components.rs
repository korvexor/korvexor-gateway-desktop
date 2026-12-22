use crate::ui::model::BadgeTone;
use crate::ui::theme::{Metrics, Palette};
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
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
        w.active.weak_bg_fill = Palette::ACCENT_HOVER;
        w.active.bg_fill = Palette::ACCENT_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT_HOVER);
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
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
        w.hovered.weak_bg_fill = Palette::SURFACE_2;
        w.hovered.bg_fill = Palette::SURFACE_2;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_HOVER);
        w.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
        w.active.weak_bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_fill = Palette::SURFACE_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_HOVER);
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

pub fn nav_tab_button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        let fg = if selected {
            Palette::INK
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
            w.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 180);
            w.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 180);
            w.hovered.bg_stroke = Stroke::NONE;
        }
        let mut rich = RichText::new(text).size(12.5).color(fg);
        if selected {
            rich = rich.strong();
        }
        ui.add(
            Button::new(rich)
                .corner_radius(CornerRadius::same(6))
                .min_size(vec2(54.0, 26.0)),
        )
    })
    .inner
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
    ui.painter().line_segment(
        [pos2(sep.left(), sep.top()), pos2(sep.right(), sep.top())],
        Stroke::new(1.0_f32, Palette::BORDER),
    );
    ui.add_space(1.0);
}

pub fn profile_stat_card(ui: &mut Ui, label: &str, value: &str, width: f32) {
    let inner_w = (width - 22.0).max(80.0);
    Frame::new()
        .fill(Palette::SURFACE)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(11, 9))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    Label::new(RichText::new(label).size(11.5).color(Palette::MUTED)).truncate(),
                );
                ui.add(
                    Label::new(RichText::new(value).size(13.0).strong().color(Palette::INK))
                        .truncate(),
                )
                .on_hover_text(value);
            });
        });
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(Palette::CARD)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(Metrics::CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 14))
}

pub fn copyable_value_box(
    ui: &mut Ui,
    display_text: &str,
    copy_label: &str,
    copied: bool,
    enabled: bool,
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(Palette::CODE_BG)
        .stroke(Stroke::new(1.0_f32, Palette::CODE_BORDER))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 28.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let btn_text = if copied { "✓ 已复制" } else { copy_label };
                    let resp = ui
                        .add_enabled_ui(enabled, |ui| {
                            if copied {
                                accent_soft_button(ui, btn_text, Some(vec2(72.0, 26.0)), 12.0)
                            } else {
                                secondary_button(ui, btn_text, Some(vec2(72.0, 26.0)), 12.0)
                            }
                        })
                        .inner;
                    if resp.clicked() {
                        clicked = true;
                    }
                    ui.add_space(6.0);
                    let left_w = ui.available_width().max(40.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 24.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(display_text)
                                        .monospace()
                                        .size(12.5)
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

pub fn extract_url_host(raw: &str) -> String {
    url::Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| raw.to_owned())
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
