use crate::ui::i18n::Locale;
use crate::ui::model::BadgeTone;
use crate::ui::theme::{Metrics, Palette, semibold_font_id, text_semibold};
use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Pos2,
    Rect, Response, RichText, Sense, Shadow, Stroke, Ui, Vec2, pos2, vec2,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Check,
    Close,
    ChevronRight,
    ChevronDown,
    ExternalLink,
    ArrowUp,
    ArrowRight,
    Download,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
}

pub fn paint_ui_icon(
    painter: &egui::Painter,
    icon: UiIcon,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let half = size * 0.5;
    let cx = center.x;
    let cy = center.y;
    match icon {
        UiIcon::Check => {
            let stroke = Stroke::new((size * 0.16).clamp(1.35, 1.85), color);
            let p1 = pos2(cx - half * 0.72, cy + half * 0.04);
            let p2 = pos2(cx - half * 0.18, cy + half * 0.58);
            let p3 = pos2(cx + half * 0.76, cy - half * 0.54);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Close | UiIcon::WindowClose => {
            let sw = if matches!(icon, UiIcon::WindowClose) {
                1.35
            } else {
                (size * 0.15).clamp(1.35, 1.75)
            };
            let stroke = Stroke::new(sw, color);
            let r = half * 0.76;
            painter.line_segment([pos2(cx - r, cy - r), pos2(cx + r, cy + r)], stroke);
            painter.line_segment([pos2(cx + r, cy - r), pos2(cx - r, cy + r)], stroke);
        }
        UiIcon::ChevronRight => {
            let stroke = Stroke::new((size * 0.15).clamp(1.35, 1.75), color);
            let dx = half * 0.42;
            let dy = half * 0.68;
            let tip = pos2(cx + dx, cy);
            painter.line_segment([pos2(cx - dx, cy - dy), tip], stroke);
            painter.line_segment([tip, pos2(cx - dx, cy + dy)], stroke);
        }
        UiIcon::ChevronDown => {
            let stroke = Stroke::new((size * 0.15).clamp(1.35, 1.75), color);
            let dx = half * 0.68;
            let dy = half * 0.42;
            let tip = pos2(cx, cy + dy);
            painter.line_segment([pos2(cx - dx, cy - dy), tip], stroke);
            painter.line_segment([tip, pos2(cx + dx, cy - dy)], stroke);
        }
        UiIcon::ExternalLink => {
            let stroke = Stroke::new((size * 0.14).clamp(1.2, 1.5), color);
            let r = half * 0.78;
            let top_right = pos2(cx + r, cy - r);
            let bot_left = pos2(cx - r, cy + r);
            painter.line_segment([bot_left, top_right], stroke);
            painter.line_segment(
                [pos2(top_right.x - size * 0.48, top_right.y), top_right],
                stroke,
            );
            painter.line_segment(
                [top_right, pos2(top_right.x, top_right.y + size * 0.48)],
                stroke,
            );
        }
        UiIcon::ArrowUp => {
            let stroke = Stroke::new((size * 0.15).clamp(1.35, 1.7), color);
            let top = pos2(cx, cy - half * 0.76);
            let bot = pos2(cx, cy + half * 0.76);
            let wing = half * 0.54;
            painter.line_segment([bot, top], stroke);
            painter.line_segment([pos2(cx - wing, top.y + wing), top], stroke);
            painter.line_segment([pos2(cx + wing, top.y + wing), top], stroke);
        }
        UiIcon::ArrowRight => {
            let stroke = Stroke::new((size * 0.14).clamp(1.3, 1.65), color);
            let left = pos2(cx - half * 0.74, cy);
            let right = pos2(cx + half * 0.74, cy);
            let wing = half * 0.52;
            painter.line_segment([left, right], stroke);
            painter.line_segment([pos2(right.x - wing, cy - wing), right], stroke);
            painter.line_segment([pos2(right.x - wing, cy + wing), right], stroke);
        }
        UiIcon::Download => {
            let stroke = Stroke::new((size * 0.14).clamp(1.3, 1.6), color);
            let top = pos2(cx, cy - half * 0.82);
            let tip = pos2(cx, cy + half * 0.28);
            let wing = half * 0.48;
            painter.line_segment([top, tip], stroke);
            painter.line_segment([pos2(cx - wing, tip.y - wing), tip], stroke);
            painter.line_segment([pos2(cx + wing, tip.y - wing), tip], stroke);
            let tray_y = cy + half * 0.76;
            let tray_x = half * 0.78;
            painter.line_segment(
                [
                    pos2(cx - tray_x, tray_y - half * 0.34),
                    pos2(cx - tray_x, tray_y),
                ],
                stroke,
            );
            painter.line_segment(
                [pos2(cx - tray_x, tray_y), pos2(cx + tray_x, tray_y)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(cx + tray_x, tray_y - half * 0.34),
                    pos2(cx + tray_x, tray_y),
                ],
                stroke,
            );
        }
        UiIcon::WindowMinimize => {
            let stroke = Stroke::new(1.3_f32, color);
            let y = cy.round() + 0.5;
            let r = (half * 0.92).round();
            painter.line_segment([pos2(cx - r, y), pos2(cx + r, y)], stroke);
        }
        UiIcon::WindowMaximize => {
            let stroke = Stroke::new(1.25_f32, color);
            let side = (size * 0.86).round().max(8.0);
            let rect = Rect::from_center_size(pos2(cx.round(), cy.round()), vec2(side, side));
            painter.rect_stroke(
                rect,
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        UiIcon::WindowRestore => {
            let stroke = Stroke::new(1.2_f32, color);
            let side = (size * 0.7).round().max(7.0);
            let front = Rect::from_center_size(
                pos2((cx - 1.2).round(), (cy + 1.2).round()),
                vec2(side, side),
            );
            painter.rect_stroke(
                front,
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            // Top & right edges of back window frame
            let back_top = front.top() - 2.4;
            let back_right = front.right() + 2.4;
            painter.line_segment(
                [
                    pos2(front.left() + 2.2, back_top),
                    pos2(back_right, back_top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(back_right, back_top),
                    pos2(back_right, front.bottom() - 2.2),
                ],
                stroke,
            );
        }
    }
}

pub fn paint_progress_ring(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    ratio: f32,
    track_color: Color32,
    fill_color: Color32,
    stroke_width: f32,
) {
    let clamped = ratio.clamp(0.0, 1.0);
    painter.circle_stroke(center, radius, Stroke::new(stroke_width, track_color));
    if clamped <= 0.001 {
        return;
    }
    let segments = ((clamped * 24.0).ceil() as usize).clamp(4, 24);
    let sweep = clamped * TAU;
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let angle = -FRAC_PI_2 + sweep * (i as f32 / segments as f32);
        pts.push(pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(stroke_width, fill_color),
    ));
}

pub fn icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    box_size: Vec2,
    icon_size: f32,
    fg: Color32,
    hover_bg: Color32,
    hover_fg: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(box_size, Sense::click());
    let hovered = resp.hovered() && ui.is_enabled();
    let bg = if hovered {
        hover_bg
    } else {
        Color32::TRANSPARENT
    };
    let icon_color = if !ui.is_enabled() {
        Palette::BORDER_HOVER
    } else if hovered {
        hover_fg
    } else {
        fg
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    }
    paint_ui_icon(ui.painter(), icon, rect.center(), icon_size, icon_color);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

pub fn icon_label(
    ui: &mut Ui,
    icon: UiIcon,
    text: &str,
    font_size: f32,
    semibold: bool,
    color: Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let icon_sz = (font_size * 0.85).clamp(10.0, 14.0);
        let (icon_rect, _) = ui.allocate_exact_size(vec2(icon_sz, icon_sz), Sense::hover());
        paint_ui_icon(ui.painter(), icon, icon_rect.center(), icon_sz, color);
        let rich = if semibold {
            text_semibold(text, font_size, color)
        } else {
            RichText::new(text).size(font_size).color(color)
        };
        ui.add(Label::new(rich).wrap());
    });
}

pub fn external_link(ui: &mut Ui, label: &str, font_size: f32, subtle: bool) -> Response {
    let enabled = ui.is_enabled();
    let font = if subtle {
        FontId::proportional(font_size)
    } else {
        semibold_font_id(font_size)
    };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), Palette::ACCENT));
    let arrow_size = 9.0_f32;
    let gap = 4.0_f32;
    let total_w = galley.size().x + gap + arrow_size + 2.0;
    let total_h = galley.size().y.max(20.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, total_h), sense);
    let hovered = enabled && resp.hovered();

    let fg = if !enabled {
        Palette::PLACEHOLDER
    } else if hovered {
        Palette::ACCENT_HOVER
    } else if subtle {
        Palette::SLATE_600
    } else {
        Palette::ACCENT
    };

    let arrow_fg = if !enabled {
        Palette::PLACEHOLDER
    } else if hovered {
        Palette::ACCENT_HOVER
    } else if subtle {
        Color32::from_rgba_unmultiplied(
            Palette::SLATE_600.r(),
            Palette::SLATE_600.g(),
            Palette::SLATE_600.b(),
            185,
        )
    } else {
        Color32::from_rgba_unmultiplied(
            Palette::ACCENT.r(),
            Palette::ACCENT.g(),
            Palette::ACCENT.b(),
            210,
        )
    };

    let paint_galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, fg));
    let text_pos = pos2(rect.left(), rect.center().y - paint_galley.size().y * 0.5);
    ui.painter().galley(text_pos, paint_galley, fg);

    if hovered {
        let line_y = (text_pos.y + galley.size().y + 0.5).min(rect.bottom() - 0.5);
        ui.painter().line_segment(
            [
                pos2(rect.left(), line_y),
                pos2(rect.left() + galley.size().x, line_y),
            ],
            Stroke::new(1.0_f32, fg),
        );
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let lift = if hovered { vec2(0.8, -0.8) } else { Vec2::ZERO };
    let arrow_center = pos2(
        rect.left() + galley.size().x + gap + arrow_size * 0.5 + lift.x,
        rect.center().y + lift.y,
    );
    paint_ui_icon(
        ui.painter(),
        UiIcon::ExternalLink,
        arrow_center,
        arrow_size,
        arrow_fg,
    );
    resp
}

pub fn quiet_link_with_arrow(ui: &mut Ui, label: &str, font_size: f32, color: Color32) -> Response {
    let enabled = ui.is_enabled();
    let font = semibold_font_id(font_size);
    let measure = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), color));
    let arrow_size = 10.0_f32;
    let gap = 4.0_f32;
    let pad_x = 6.0_f32;
    let total_w = measure.size().x + gap + arrow_size + pad_x * 2.0;
    let total_h = (measure.size().y + 8.0).max(26.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, total_h), sense);
    let hovered = enabled && resp.hovered();

    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), Palette::ACCENT_SOFT);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let fg = if !enabled {
        Palette::PLACEHOLDER
    } else if hovered {
        Palette::ACCENT_HOVER
    } else {
        color
    };

    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, fg));
    let text_x = rect.left() + pad_x;
    let text_y = rect.center().y - galley.size().y * 0.5;
    ui.painter().galley(pos2(text_x, text_y), galley, fg);

    let shift = if hovered { 1.4 } else { 0.0 };
    let arrow_center = pos2(
        text_x + measure.size().x + gap + arrow_size * 0.5 + shift,
        rect.center().y + 0.5,
    );
    paint_ui_icon(
        ui.painter(),
        UiIcon::ArrowRight,
        arrow_center,
        arrow_size,
        fg,
    );
    resp
}

pub fn disclosure_button(
    ui: &mut Ui,
    expanded: bool,
    label: &str,
    font_size: f32,
    color: Color32,
) -> Response {
    let font = semibold_font_id(font_size);
    let measure = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), color));
    let icon_size = 10.0_f32;
    let gap = 5.0_f32;
    let pad_x = 6.0_f32;
    let total_w = icon_size + gap + measure.size().x + pad_x * 2.0;
    let total_h = (measure.size().y + 8.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::click());
    let hovered = resp.hovered();

    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), Palette::SURFACE_2);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let fg = if hovered { Palette::INK } else { color };
    let icon = if expanded {
        UiIcon::ChevronDown
    } else {
        UiIcon::ChevronRight
    };
    let icon_center = pos2(rect.left() + pad_x + icon_size * 0.5, rect.center().y);
    paint_ui_icon(ui.painter(), icon, icon_center, icon_size, fg);

    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, fg));
    ui.painter().galley(
        pos2(
            rect.left() + pad_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    resp
}

pub fn primary_button(ui: &mut Ui, text: &str, min_size: Option<Vec2>, font_size: f32) -> Response {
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
        let mut btn = Button::new(text_semibold(text, font_size, Color32::WHITE))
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
        let mut btn = Button::new(text_semibold(text, font_size, Palette::ACCENT_INK))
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

pub fn danger_button(ui: &mut Ui, text: &str, min_size: Option<Vec2>, font_size: f32) -> Response {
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
        let mut btn = Button::new(text_semibold(text, font_size, Palette::ERR_INK))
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

pub fn quiet_button_colored(ui: &mut Ui, text: &str, font_size: f32, color: Color32) -> Response {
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
            Button::new(text_semibold(text, font_size, Palette::ACCENT))
                .corner_radius(CornerRadius::same(6)),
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
        let rich = if selected {
            text_semibold(text, 12.5, fg)
        } else {
            RichText::new(text).size(12.5).color(fg)
        };
        ui.add_sized(
            vec2(width, 28.0),
            Button::new(rich).corner_radius(CornerRadius::same(6)),
        )
    })
    .inner
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavIcon {
    Clients,
    Downloads,
    Diagnostics,
    Settings,
}

#[derive(Clone, Copy, Debug)]
pub enum NavBadge<'a> {
    Text(&'a str, bool),
    Progress { configured: usize, total: usize },
}

fn paint_nav_icon(painter: &egui::Painter, icon: NavIcon, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    match icon {
        NavIcon::Clients => {
            let s = 4.5_f32;
            let gap = 2.0_f32;
            let left = center.x - s - gap * 0.5;
            let top = center.y - s - gap * 0.5;
            for dx in [0.0, s + gap] {
                for dy in [0.0, s + gap] {
                    let r = Rect::from_min_size(pos2(left + dx, top + dy), vec2(s, s));
                    painter.rect_stroke(r, CornerRadius::same(1), stroke, egui::StrokeKind::Inside);
                }
            }
        }
        NavIcon::Downloads => {
            let cx = center.x;
            let cy = center.y;
            painter.line_segment([pos2(cx, cy - 5.5), pos2(cx, cy + 2.0)], stroke);
            painter.line_segment([pos2(cx - 3.2, cy - 1.0), pos2(cx, cy + 2.3)], stroke);
            painter.line_segment([pos2(cx + 3.2, cy - 1.0), pos2(cx, cy + 2.3)], stroke);
            painter.line_segment([pos2(cx - 5.5, cy + 2.5), pos2(cx - 5.5, cy + 5.2)], stroke);
            painter.line_segment([pos2(cx - 5.5, cy + 5.2), pos2(cx + 5.5, cy + 5.2)], stroke);
            painter.line_segment([pos2(cx + 5.5, cy + 2.5), pos2(cx + 5.5, cy + 5.2)], stroke);
        }
        NavIcon::Diagnostics => {
            let cx = center.x;
            let cy = center.y;
            let pts = [
                pos2(cx - 6.0, cy + 0.5),
                pos2(cx - 3.2, cy + 0.5),
                pos2(cx - 1.4, cy - 4.5),
                pos2(cx + 1.4, cy + 4.8),
                pos2(cx + 3.4, cy + 0.5),
                pos2(cx + 6.0, cy + 0.5),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        NavIcon::Settings => {
            let cx = center.x;
            let cy = center.y;
            let y1 = cy - 3.0;
            let y2 = cy + 3.0;
            painter.line_segment([pos2(cx - 5.5, y1), pos2(cx + 5.5, y1)], stroke);
            painter.circle_filled(pos2(cx - 1.8, y1), 2.3, color);
            painter.line_segment([pos2(cx - 5.5, y2), pos2(cx + 5.5, y2)], stroke);
            painter.circle_filled(pos2(cx + 2.2, y2), 2.3, color);
        }
    }
}

pub fn sidebar_nav_item(
    ui: &mut Ui,
    icon: NavIcon,
    label: &str,
    selected: bool,
    badge: Option<NavBadge<'_>>,
) -> Response {
    let width = ui.available_width();
    let height = 36.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());

    let (bg, border, fg, icon_fg) = if selected {
        (
            Palette::ACCENT_SOFT,
            Stroke::new(1.0_f32, Palette::ACCENT_BORDER),
            Palette::INK,
            Palette::ACCENT,
        )
    } else if resp.hovered() {
        (Palette::SURFACE_2, Stroke::NONE, Palette::INK, Palette::INK)
    } else {
        (
            Color32::TRANSPARENT,
            Stroke::NONE,
            Palette::INK_SUB,
            Palette::SLATE_600,
        )
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(Metrics::BUTTON_RADIUS),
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

    let icon_center = pos2(rect.left() + 20.0, rect.center().y);
    paint_nav_icon(ui.painter(), icon, icon_center, icon_fg);

    let text_x = rect.left() + 34.0;
    let font = if selected {
        semibold_font_id(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, fg));
    let text_y = rect.center().y - galley.size().y * 0.5;
    ui.painter().galley(pos2(text_x, text_y), galley, fg);

    if let Some(badge_kind) = badge {
        match badge_kind {
            NavBadge::Text(badge_text, warn) => {
                let (b_bg, b_border, b_fg) = if warn {
                    (Palette::WARN_BG, Palette::WARN_BORDER, Palette::WARN_INK)
                } else {
                    (
                        Palette::ACCENT_SOFT_HOVER,
                        Palette::ACCENT_BORDER,
                        Palette::ACCENT_INK,
                    )
                };
                let b_font = semibold_font_id(12.0);
                let b_galley = ui.fonts(|f| f.layout_no_wrap(badge_text.to_owned(), b_font, b_fg));
                let b_w = b_galley.size().x + 12.0;
                let b_h = 20.0;
                let b_rect = Rect::from_min_size(
                    pos2(rect.right() - b_w - 7.0, rect.center().y - b_h * 0.5),
                    vec2(b_w, b_h),
                );
                ui.painter().rect(
                    b_rect,
                    CornerRadius::same(10),
                    b_bg,
                    Stroke::new(1.0_f32, b_border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().galley(
                    pos2(
                        b_rect.center().x - b_galley.size().x * 0.5,
                        b_rect.center().y - b_galley.size().y * 0.5,
                    ),
                    b_galley,
                    b_fg,
                );
            }
            NavBadge::Progress { configured, total } => {
                let complete = total > 0 && configured >= total;
                let partial = configured > 0 && !complete;
                let (b_bg, b_border, b_fg) = if complete {
                    (Palette::OK_BG, Palette::OK_BORDER, Palette::OK_INK)
                } else if partial {
                    (
                        Palette::ACCENT_SOFT,
                        Palette::ACCENT_BORDER,
                        Palette::ACCENT_INK,
                    )
                } else {
                    (Palette::SURFACE_2, Palette::BORDER, Palette::SLATE_600)
                };
                let text = format!("{configured}/{total}");
                let b_font = semibold_font_id(11.5);
                let b_galley = ui.fonts(|f| f.layout_no_wrap(text, b_font, b_fg));
                let indicator_w = 10.0_f32;
                let gap = 4.0_f32;
                let pad_x = 6.5_f32;
                let b_w = pad_x + indicator_w + gap + b_galley.size().x + pad_x;
                let b_h = 20.0;
                let b_rect = Rect::from_min_size(
                    pos2(rect.right() - b_w - 7.0, rect.center().y - b_h * 0.5),
                    vec2(b_w, b_h),
                );
                ui.painter().rect(
                    b_rect,
                    CornerRadius::same(10),
                    b_bg,
                    Stroke::new(1.0_f32, b_border),
                    egui::StrokeKind::Inside,
                );
                let ind_center = pos2(b_rect.left() + pad_x + indicator_w * 0.5, b_rect.center().y);
                if complete {
                    ui.painter()
                        .circle_filled(ind_center, 5.0, Palette::OK_SOLID);
                    paint_ui_icon(ui.painter(), UiIcon::Check, ind_center, 6.5, Color32::WHITE);
                } else {
                    let ratio = if total > 0 {
                        configured as f32 / total as f32
                    } else {
                        0.0
                    };
                    let track = if partial {
                        Palette::ACCENT_BORDER
                    } else {
                        Palette::BORDER_HOVER
                    };
                    paint_progress_ring(
                        ui.painter(),
                        ind_center,
                        4.2,
                        ratio,
                        track,
                        Palette::ACCENT,
                        1.6,
                    );
                }
                ui.painter().galley(
                    pos2(
                        b_rect.left() + pad_x + indicator_w + gap,
                        b_rect.center().y - b_galley.size().y * 0.5,
                    ),
                    b_galley,
                    b_fg,
                );
            }
        }
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    resp
}

#[allow(clippy::too_many_arguments)]
pub fn sidebar_account_card(
    ui: &mut Ui,
    signed_in: bool,
    selected: bool,
    title: &str,
    subtitle: &str,
    avatar_initial: &str,
    warn_subtitle: bool,
) -> Response {
    let width = ui.available_width();
    let height = if signed_in { 58.0 } else { 62.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = resp.hovered();

    let (bg, border) = if !signed_in {
        if selected {
            (
                Palette::ACCENT_SOFT_HOVER,
                Stroke::new(1.5_f32, Palette::ACCENT),
            )
        } else if hovered {
            (
                Palette::ACCENT_SOFT_HOVER,
                Stroke::new(1.2_f32, Palette::ACCENT),
            )
        } else {
            (
                Palette::ACCENT_SOFT,
                Stroke::new(1.0_f32, Palette::ACCENT_BORDER_STRONG),
            )
        }
    } else if selected {
        (
            Palette::ACCENT_SOFT,
            Stroke::new(1.5_f32, Palette::ACCENT_BORDER_STRONG),
        )
    } else if hovered {
        (
            Palette::SURFACE_2,
            Stroke::new(1.0_f32, Palette::BORDER_HOVER),
        )
    } else {
        (Palette::CARD, Stroke::new(1.0_f32, Palette::CARD_BORDER))
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        bg,
        border,
        egui::StrokeKind::Inside,
    );

    // Left circular avatar (28x28)
    let avatar_r = 14.0;
    let avatar_center = pos2(rect.left() + 8.0 + avatar_r, rect.center().y);
    let avatar_fill = if signed_in {
        Palette::ACCENT
    } else if hovered {
        Palette::ACCENT_HOVER
    } else {
        Palette::ACCENT
    };
    ui.painter()
        .circle_filled(avatar_center, avatar_r, avatar_fill);

    if signed_in {
        let g = ui.fonts(|f| {
            f.layout_no_wrap(
                avatar_initial.to_owned(),
                semibold_font_id(13.0),
                Color32::WHITE,
            )
        });
        ui.painter().galley(
            pos2(
                avatar_center.x - g.size().x * 0.5,
                avatar_center.y - g.size().y * 0.5,
            ),
            g,
            Color32::WHITE,
        );
        let dot_center = pos2(avatar_center.x + 9.5, avatar_center.y + 9.5);
        ui.painter().circle_filled(dot_center, 4.5, bg);
        ui.painter().circle_filled(dot_center, 3.2, Palette::OK_DOT);
    } else {
        ui.painter().circle_filled(
            pos2(avatar_center.x, avatar_center.y - 3.2),
            3.6,
            Color32::WHITE,
        );
        let shoulders = Rect::from_center_size(
            pos2(avatar_center.x, avatar_center.y + 5.2),
            vec2(12.0, 6.2),
        );
        ui.painter().rect_filled(
            shoulders,
            CornerRadius {
                nw: 6,
                ne: 6,
                sw: 2,
                se: 2,
            },
            Color32::WHITE,
        );
    }

    // Right vector chevron
    let chevron_fg = if !signed_in {
        Palette::ACCENT
    } else if hovered || selected {
        Palette::INK
    } else {
        Palette::MUTED
    };
    let chev_center = pos2(rect.right() - 12.0, rect.center().y);
    paint_ui_icon(
        ui.painter(),
        UiIcon::ChevronRight,
        chev_center,
        10.0,
        chevron_fg,
    );

    // Middle 2-line text block (zero sub-12px CJK, real SemiBold title)
    let text_x = avatar_center.x + avatar_r + 7.0;
    let max_text_w = (rect.right() - 20.0 - text_x).max(40.0);

    let title_font = semibold_font_id(12.5);
    let title_fg = if signed_in {
        Palette::INK
    } else {
        Palette::ACCENT_INK
    };
    let display_title = ellipsize_to_width(ui, title, title_font.clone(), max_text_w);
    let title_galley = ui.fonts(|f| f.layout_no_wrap(display_title, title_font, title_fg));
    let title_y = rect.center().y - title_galley.size().y - 1.0;
    ui.painter()
        .galley(pos2(text_x, title_y), title_galley, title_fg);

    let sub_font = FontId::proportional(12.0);
    let sub_fg = if warn_subtitle {
        Palette::WARN_INK
    } else if !signed_in {
        Palette::SLATE_600
    } else {
        Palette::MUTED
    };
    let display_sub = ellipsize_to_width(ui, subtitle, sub_font.clone(), max_text_w);
    let sub_galley = ui.fonts(|f| f.layout_no_wrap(display_sub, sub_font, sub_fg));
    let sub_y = rect.center().y + 2.0;
    ui.painter().galley(pos2(text_x, sub_y), sub_galley, sub_fg);

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    resp
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |c0: u8, c1: u8| -> u8 {
        ((f32::from(c0)) + (f32::from(c1) - f32::from(c0)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

pub fn toggle_switch(ui: &mut Ui, id_source: impl Hash, checked: bool, enabled: bool) -> Response {
    let desired = vec2(40.0, 22.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let radius = rect.height() * 0.5;
    let anim_id = ui.make_persistent_id(id_source);
    let t = ui.ctx().animate_bool_with_time(anim_id, checked, 0.14);

    let bg = if !enabled {
        Palette::BORDER
    } else {
        let off_col = if resp.hovered() {
            Palette::INPUT_BORDER
        } else {
            Palette::BORDER_HOVER
        };
        let on_col = if resp.hovered() {
            Palette::ACCENT_HOVER
        } else {
            Palette::ACCENT
        };
        lerp_color(off_col, on_col, t)
    };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius.round() as u8), bg);

    let knob_r = radius - 2.5;
    let left_x = rect.left() + radius;
    let right_x = rect.right() - radius;
    let knob_x = left_x + (right_x - left_x) * t;
    let knob_center = pos2(knob_x, rect.center().y);

    if enabled {
        // Subtle 1px drop shadow under knob
        ui.painter().circle_filled(
            pos2(knob_center.x, knob_center.y + 1.0),
            knob_r,
            Color32::from_rgba_unmultiplied(15, 23, 42, 34),
        );
    }

    let knob_color = if enabled {
        Color32::WHITE
    } else {
        Palette::SURFACE
    };
    ui.painter().circle_filled(knob_center, knob_r, knob_color);

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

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
        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(text_semibold(title, 13.0, Palette::WARN_INK));
                if !detail.is_empty() {
                    ui.add(
                        Label::new(RichText::new(detail).size(12.0).color(Palette::WARN_SUB))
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
        ui.label(text_semibold(title, 13.0, Palette::INK));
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
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(Metrics::PILL_RADIUS))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                status_dot(ui, dot, 3.0);
                ui.label(text_semibold(text, 12.0, fg));
            });
        });
}

pub fn status_dot(ui: &mut Ui, color: Color32, radius: f32) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(radius * 2.0 + 1.0, radius * 2.0 + 1.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, color);
}

pub fn pill_chip(ui: &mut Ui, text: &str, bg: Color32, border: Color32, fg: Color32) -> Response {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| ui.label(text_semibold(text, 12.0, fg)))
        .inner
}

pub fn pill_chip_with_icon(
    ui: &mut Ui,
    icon: UiIcon,
    text: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) -> Response {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (icon_rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                paint_ui_icon(ui.painter(), icon, icon_rect.center(), 10.0, fg);
                ui.label(text_semibold(text, 12.0, fg));
            });
        })
        .response
}

pub fn progress_bar(ui: &mut Ui, percent: u8, warn: bool) {
    progress_bar_colored(
        ui,
        percent,
        7.0,
        if warn {
            Palette::WARN_INK
        } else {
            Palette::ACCENT
        },
    );
}

pub fn progress_bar_colored(ui: &mut Ui, percent: u8, height: f32, fill_color: Color32) {
    let radius = (height * 0.5).ceil() as u8;
    let (bar_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(radius), Palette::BORDER);
    let fill_w = bar_rect.width() * (f32::from(percent.min(100)) / 100.0);
    if fill_w > 0.0 {
        let fill_rect = Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height()));
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(radius), fill_color);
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
    let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let font = FontId::proportional(12.0);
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
        pos2(rect.center().x - text_w * 0.5, cy - galley.size().y * 0.5),
        galley,
        Palette::MUTED,
    );
}

pub fn kpi_stat_card(
    ui: &mut Ui,
    label: &str,
    value: &str,
    sub: &str,
    value_color: Color32,
    width: f32,
) {
    let inner_w = (width - 24.0).max(80.0);
    Frame::new()
        .fill(Palette::CANVAS)
        .stroke(Stroke::new(1.0_f32, Palette::CARD_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 11))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(
                    Label::new(RichText::new(label).size(12.0).color(Palette::MUTED)).truncate(),
                );
                ui.add(Label::new(text_semibold(value, 16.5, value_color)).truncate())
                    .on_hover_text(value);
                ui.add(
                    Label::new(RichText::new(sub).size(12.0).color(Palette::SLATE_600)).truncate(),
                )
                .on_hover_text(sub);
            });
        });
}

pub fn read_clipboard_text() -> Option<String> {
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
        .inner_margin(Margin::symmetric(18, 15))
}

fn copied_check_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let font = semibold_font_id(12.0);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), Palette::OK_INK));
    let icon_sz = 10.0_f32;
    let gap = 4.0_f32;
    let w = (galley.size().x + icon_sz + gap + 16.0).max(74.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), sense);
    let hovered = enabled && resp.hovered();
    let bg = if hovered {
        Palette::ACCENT_SOFT_HOVER
    } else {
        Palette::OK_BG
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        bg,
        Stroke::new(1.0_f32, Palette::OK_BORDER),
        egui::StrokeKind::Inside,
    );
    let content_w = icon_sz + gap + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    paint_ui_icon(
        ui.painter(),
        UiIcon::Check,
        pos2(start_x + icon_sz * 0.5, rect.center().y),
        icon_sz,
        Palette::OK_INK,
    );
    let paint_galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, Palette::OK_INK));
    ui.painter().galley(
        pos2(
            start_x + icon_sz + gap,
            rect.center().y - paint_galley.size().y * 0.5,
        ),
        paint_galley,
        Palette::OK_INK,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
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
        .corner_radius(CornerRadius::same(Metrics::BUTTON_RADIUS))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 26.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let resp = if copied {
                        copied_check_button(ui, locale.t("已复制", "Copied"), enabled)
                    } else {
                        ui.add_enabled_ui(enabled, |ui| {
                            secondary_button(ui, copy_label, Some(vec2(62.0, 26.0)), 12.0)
                        })
                        .inner
                    };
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    const FORBIDDEN_ICON_CHARS: &[(char, &str)] = &[
        ('\u{2713}', "CHECK MARK"),
        ('\u{2715}', "MULTIPLICATION X"),
        ('\u{25B8}', "BLACK RIGHT-POINTING SMALL TRIANGLE"),
        ('\u{25BE}', "BLACK DOWN-POINTING SMALL TRIANGLE"),
        ('\u{25A1}', "WHITE SQUARE"),
        ('\u{2197}', "NORTH EAST ARROW"),
        ('\u{2191}', "UPWARDS ARROW"),
        ('\u{25CF}', "BLACK CIRCLE"),
    ];

    fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn ui_sources_contain_zero_forbidden_icon_codepoints() {
        let ui_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui");
        let mut files = Vec::new();
        collect_rs_files(&ui_dir, &mut files);
        assert!(!files.is_empty(), "expected Rust UI sources under src/ui");

        let mut violations = Vec::new();
        for file in files {
            let content = fs::read_to_string(&file).expect("read ui source");
            for (line_idx, line) in content.lines().enumerate() {
                for &(ch, name) in FORBIDDEN_ICON_CHARS {
                    if line.contains(ch) {
                        violations.push(format!(
                            "{}:{} contains forbidden U+{:04X} ({name})",
                            file.display(),
                            line_idx + 1,
                            ch as u32
                        ));
                    }
                }
            }
        }
        assert!(
            violations.is_empty(),
            "Found forbidden Unicode icon glyphs in src/ui (replace with vector UiIcon):\n{}",
            violations.join("\n")
        );
    }
}
