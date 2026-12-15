use egui::{Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, IconData, Margin, Stroke, TextStyle, TextureHandle, TextureOptions, Visuals};
use std::path::PathBuf;
use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../../icons/gateway-logo.png");

pub struct Palette;

impl Palette {
    pub const SURFACE: Color32 = Color32::from_rgb(0xf8, 0xfa, 0xfc);
    pub const CARD: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
    pub const SURFACE_2: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xf9);
    pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);
    pub const INK: Color32 = Color32::from_rgb(0x0f, 0x17, 0x2a);
    pub const INK_SUB: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
    pub const SLATE_600: Color32 = Color32::from_rgb(0x47, 0x55, 0x69);
    pub const MUTED: Color32 = Color32::from_rgb(0x64, 0x74, 0x8b);
    pub const BORDER: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);
    pub const BORDER_HOVER: Color32 = Color32::from_rgb(0xcb, 0xd5, 0xe1);

    pub const ACCENT: Color32 = Color32::from_rgb(0x0e, 0x74, 0x90);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x15, 0x5e, 0x75);
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xec, 0xfe, 0xff);
    pub const ACCENT_SOFT_HOVER: Color32 = Color32::from_rgb(0xcf, 0xfa, 0xfe);
    pub const ACCENT_BORDER: Color32 = Color32::from_rgb(0xa5, 0xf3, 0xfc);
    pub const ACCENT_INK: Color32 = Color32::from_rgb(0x15, 0x5e, 0x75);

    pub const OK_BG: Color32 = Color32::from_rgb(0xec, 0xfd, 0xf5);
    pub const OK_INK: Color32 = Color32::from_rgb(0x04, 0x78, 0x57);
    pub const OK_BORDER: Color32 = Color32::from_rgb(0xa7, 0xf3, 0xd0);

    pub const WARN_BG: Color32 = Color32::from_rgb(0xff, 0xfb, 0xeb);
    pub const WARN_INK: Color32 = Color32::from_rgb(0xb4, 0x53, 0x09);
    pub const WARN_SUB: Color32 = Color32::from_rgb(0x92, 0x40, 0x0e);
    pub const WARN_BORDER: Color32 = Color32::from_rgb(0xfd, 0xe6, 0x8a);

    pub const ERR_BG: Color32 = Color32::from_rgb(0xfe, 0xf2, 0xf2);
    pub const ERR_INK: Color32 = Color32::from_rgb(0xb9, 0x1c, 0x1c);
    pub const ERR_BORDER: Color32 = Color32::from_rgb(0xfe, 0xca, 0xca);

    pub const CLOSE_HOVER: Color32 = Color32::from_rgb(0xdc, 0x26, 0x26);
    pub const SCRIM: Color32 = Color32::from_rgba_premultiplied(6, 10, 18, 107);
}

pub fn configure_visuals(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(16.5));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(18);

    let mut visuals = Visuals::light();
    visuals.panel_fill = Palette::SURFACE;
    visuals.window_fill = Palette::CARD;
    visuals.extreme_bg_color = Palette::CARD;
    visuals.faint_bg_color = Palette::SURFACE_2;
    visuals.override_text_color = Some(Palette::INK);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.selection.bg_fill = Palette::ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Palette::ACCENT);
    visuals.hyperlink_color = Palette::ACCENT;
    visuals.warn_fg_color = Palette::WARN_INK;
    visuals.error_fg_color = Palette::ERR_INK;

    visuals.widgets.noninteractive.bg_fill = Palette::SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = Palette::SURFACE_2;
    visuals.widgets.inactive.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Palette::SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = Palette::SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_HOVER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = Palette::BORDER_HOVER;
    visuals.widgets.active.weak_bg_fill = Palette::BORDER_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = Palette::CARD;
    visuals.widgets.open.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, Palette::ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    style.visuals = visuals;
    ctx.set_style(style);
}

fn cjk_font_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let fonts_dir = PathBuf::from(windir).join("Fonts");
            for name in ["msyh.ttc", "simhei.ttf", "simsun.ttc"] {
                paths.push(fonts_dir.join(name));
            }
        }
        for fallback in [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
        ] {
            let candidate = PathBuf::from(fallback);
            if !paths.contains(&candidate) {
                paths.push(candidate);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for fallback in [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ] {
            paths.push(PathBuf::from(fallback));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        for fallback in [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        ] {
            paths.push(PathBuf::from(fallback));
        }
    }
    paths
}

pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for candidate in cjk_font_candidates() {
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let font_name = "system_cjk".to_owned();
        fonts
            .font_data
            .insert(font_name.clone(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push(font_name.clone());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(font_name);
        break;
    }
    ctx.set_fonts(fonts);
}

pub fn load_window_icon() -> Option<IconData> {
    let rgba = image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

pub fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let rgba = image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (width, height) = rgba.dimensions();
    let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    Some(ctx.load_texture("gateway-logo", image, TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_logo_decodes_as_non_empty_window_icon() {
        let icon = load_window_icon().expect("embedded logo PNG must decode");
        assert!(icon.width > 0);
        assert!(icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    #[test]
    fn palette_matches_korvexor_portal_light_colors() {
        assert_eq!(Palette::SURFACE, Color32::from_rgb(0xf8, 0xfa, 0xfc));
        assert_eq!(Palette::CARD, Color32::from_rgb(0xff, 0xff, 0xff));
        assert_eq!(Palette::INK, Color32::from_rgb(0x0f, 0x17, 0x2a));
        assert_eq!(Palette::ACCENT, Color32::from_rgb(0x0e, 0x74, 0x90));
        assert_eq!(Palette::CLOSE_HOVER, Color32::from_rgb(0xdc, 0x26, 0x26));
    }
}
