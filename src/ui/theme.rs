use egui::{
    Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, IconData,
    Margin, Stroke, TextStyle, TextureHandle, TextureOptions, Visuals,
};
use std::path::PathBuf;
use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../../icons/gateway-logo.png");
const MAX_TTC_FONTS: usize = 256;
const MAX_SFNT_TABLES: usize = 512;

pub struct Palette;

impl Palette {
    // Layered surfaces (canvas -> sidebar -> elevated white card)
    pub const CANVAS: Color32 = Color32::from_rgb(0xf3, 0xf5, 0xf8);
    pub const SURFACE: Color32 = Self::CANVAS;
    pub const SIDEBAR: Color32 = Color32::from_rgb(0xfa, 0xfb, 0xfd);
    pub const CARD: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
    pub const SURFACE_2: Color32 = Color32::from_rgb(0xee, 0xf2, 0xf7);
    pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);

    // High-contrast WCAG AA+ typography ink ramp
    pub const INK: Color32 = Color32::from_rgb(0x0f, 0x17, 0x2a);
    pub const INK_SUB: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
    pub const SLATE_600: Color32 = Color32::from_rgb(0x47, 0x55, 0x69);
    pub const MUTED: Color32 = Color32::from_rgb(0x47, 0x55, 0x69);
    pub const PLACEHOLDER: Color32 = Color32::from_rgb(0x64, 0x74, 0x8b);

    // Refined borders, dividers & inputs
    pub const BORDER: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);
    pub const CARD_BORDER: Color32 = Color32::from_rgb(0xe5, 0xe9, 0xf0);
    pub const DIVIDER: Color32 = Color32::from_rgb(0xe9, 0xee, 0xf5);
    pub const BORDER_HOVER: Color32 = Color32::from_rgb(0xcb, 0xd5, 0xe1);
    pub const INPUT_BORDER: Color32 = Color32::from_rgb(0x94, 0xa3, 0xb8);
    pub const INPUT_FOCUS: Color32 = Color32::from_rgb(0x0e, 0x74, 0x90);
    pub const CARD_SHADOW: Color32 = Color32::from_rgba_premultiplied(15, 23, 42, 10);

    // Brand accent & interactive states
    pub const ACCENT: Color32 = Color32::from_rgb(0x0e, 0x74, 0x90);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x0b, 0x5d, 0x74);
    pub const ACCENT_ACTIVE: Color32 = Color32::from_rgb(0x08, 0x4c, 0x61);
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xec, 0xfe, 0xff);
    pub const ACCENT_SOFT_HOVER: Color32 = Color32::from_rgb(0xd7, 0xf9, 0xfd);
    pub const ACCENT_BORDER: Color32 = Color32::from_rgb(0xa5, 0xf3, 0xfc);
    pub const ACCENT_BORDER_STRONG: Color32 = Color32::from_rgb(0x38, 0xbd, 0xf8);
    pub const ACCENT_INK: Color32 = Color32::from_rgb(0x0e, 0x5a, 0x6f);

    // Dark slate gradient brand panel (Split Login/Register)
    pub const BRAND_DARK_TOP: Color32 = Color32::from_rgb(0x0f, 0x17, 0x2a);
    pub const BRAND_DARK_BOTTOM: Color32 = Color32::from_rgb(0x1e, 0x29, 0x3b);
    pub const BRAND_DARK_BORDER: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
    pub const BRAND_DARK_ACCENT: Color32 = Color32::from_rgb(0x22, 0xd3, 0xee);
    pub const BRAND_DARK_INK: Color32 = Color32::from_rgb(0xf8, 0xfa, 0xfc);
    pub const BRAND_DARK_MUTED: Color32 = Color32::from_rgb(0xcb, 0xd5, 0xe1);

    // Semantic states
    pub const OK_BG: Color32 = Color32::from_rgb(0xec, 0xfd, 0xf5);
    pub const OK_INK: Color32 = Color32::from_rgb(0x04, 0x6c, 0x4e);
    pub const OK_DOT: Color32 = Color32::from_rgb(0x10, 0xb9, 0x81);
    pub const OK_BORDER: Color32 = Color32::from_rgb(0xa7, 0xf3, 0xd0);
    pub const OK_SOLID: Color32 = Color32::from_rgb(0x05, 0x96, 0x69);
    pub const OK_SOLID_HOVER: Color32 = Color32::from_rgb(0x04, 0x78, 0x57);
    pub const OK_SOLID_ACTIVE: Color32 = Color32::from_rgb(0x06, 0x5f, 0x46);

    pub const WARN_BG: Color32 = Color32::from_rgb(0xff, 0xfb, 0xeb);
    pub const WARN_INK: Color32 = Color32::from_rgb(0x9a, 0x42, 0x07);
    pub const WARN_SUB: Color32 = Color32::from_rgb(0x7c, 0x35, 0x09);
    pub const WARN_DOT: Color32 = Color32::from_rgb(0xf5, 0x9e, 0x0b);
    pub const WARN_BORDER: Color32 = Color32::from_rgb(0xfd, 0xe6, 0x8a);

    pub const ERR_BG: Color32 = Color32::from_rgb(0xfe, 0xf2, 0xf2);
    pub const ERR_INK: Color32 = Color32::from_rgb(0xb9, 0x1c, 0x1c);
    pub const ERR_BORDER: Color32 = Color32::from_rgb(0xfe, 0xca, 0xca);
    pub const DANGER_BG_HOVER: Color32 = Color32::from_rgb(0xfe, 0xe2, 0xe2);

    pub const CODE_BG: Color32 = Color32::from_rgb(0xf3, 0xf6, 0xfa);
    pub const CODE_BORDER: Color32 = Color32::from_rgb(0xd5, 0xdd, 0xe8);
    pub const HERO_TINT: Color32 = Color32::from_rgb(0xf0, 0xfd, 0xfa);

    pub const CLOSE_HOVER: Color32 = Color32::from_rgb(0xdc, 0x26, 0x26);
}

pub struct Metrics;

impl Metrics {
    pub const CARD_RADIUS: u8 = 12;
    pub const BUTTON_RADIUS: u8 = 8;
    pub const PILL_RADIUS: u8 = 12;
    pub const HEADER_HEIGHT: f32 = 46.0;
    pub const SIDEBAR_WIDTH: f32 = 188.0;
    pub const STATUS_BAR_HEIGHT: f32 = 28.0;
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("SemiBold".into())
}

pub fn semibold_font_id(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

pub fn text_semibold(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(semibold_font_id(size))
        .color(color)
}

pub fn configure_visuals(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.5));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Heading, semibold_font_id(16.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.5));

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(18);

    let mut visuals = Visuals::light();
    visuals.panel_fill = Palette::CANVAS;
    visuals.window_fill = Palette::CARD;
    visuals.extreme_bg_color = Palette::CARD;
    visuals.faint_bg_color = Palette::SURFACE_2;
    visuals.override_text_color = Some(Palette::INK);
    visuals.window_corner_radius = CornerRadius::same(Metrics::CARD_RADIUS);
    visuals.window_stroke = Stroke::new(1.0_f32, Palette::CARD_BORDER);
    visuals.selection.bg_fill = Palette::ACCENT_SOFT_HOVER;
    visuals.selection.stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
    visuals.hyperlink_color = Palette::ACCENT;
    visuals.warn_fg_color = Palette::WARN_INK;
    visuals.error_fg_color = Palette::ERR_INK;

    visuals.widgets.noninteractive.bg_fill = Palette::CANVAS;
    visuals.widgets.noninteractive.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Palette::DIVIDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(Metrics::BUTTON_RADIUS);

    visuals.widgets.inactive.bg_fill = Palette::CARD;
    visuals.widgets.inactive.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::INPUT_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(Metrics::BUTTON_RADIUS);

    visuals.widgets.hovered.bg_fill = Palette::SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = Palette::SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::SLATE_600);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(Metrics::BUTTON_RADIUS);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = Palette::CARD;
    visuals.widgets.active.weak_bg_fill = Palette::SURFACE_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(Metrics::BUTTON_RADIUS);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = Palette::CARD;
    visuals.widgets.open.weak_bg_fill = Palette::SURFACE_2;
    visuals.widgets.open.bg_stroke = Stroke::new(1.5_f32, Palette::INPUT_FOCUS);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Palette::INK);
    visuals.widgets.open.corner_radius = CornerRadius::same(Metrics::BUTTON_RADIUS);

    style.visuals = visuals;
    ctx.set_style(style);
}

fn read_u16_be(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Validates a single SFNT face starting at `face_offset` and returns its `name` table slice
/// if the face header, table directory, and required tables are structurally intact.
fn validate_sfnt_face(bytes: &[u8], face_offset: usize) -> Option<Option<&[u8]>> {
    let sfnt_tag = bytes.get(face_offset..face_offset.checked_add(4)?)?;
    let is_truetype = sfnt_tag == [0x00, 0x01, 0x00, 0x00] || sfnt_tag == b"true";
    let is_cff = sfnt_tag == b"OTTO";
    if !is_truetype && !is_cff {
        return None;
    }

    let num_tables = usize::from(read_u16_be(bytes, face_offset.checked_add(4)?)?);
    if num_tables == 0 || num_tables > MAX_SFNT_TABLES {
        return None;
    }

    let dir_start = face_offset.checked_add(12)?;
    let dir_end = dir_start.checked_add(num_tables.checked_mul(16)?)?;
    if dir_end > bytes.len() {
        return None;
    }

    let mut has_head = false;
    let mut has_hhea = false;
    let mut has_maxp = false;
    let mut has_cmap = false;
    let mut has_hmtx = false;
    let mut has_glyf = false;
    let mut has_loca = false;
    let mut has_cff = false;
    let mut name_table: Option<&[u8]> = None;

    for i in 0..num_tables {
        let entry = dir_start + i * 16;
        let tag = &bytes[entry..entry + 4];
        let table_offset = read_u32_be(bytes, entry + 8)? as usize;
        let table_len = read_u32_be(bytes, entry + 12)? as usize;
        let table_end = table_offset.checked_add(table_len)?;
        if table_end > bytes.len() {
            return None;
        }
        let table = &bytes[table_offset..table_end];
        match tag {
            b"head" if table_len >= 54 => has_head = true,
            b"hhea" if table_len >= 36 => has_hhea = true,
            b"maxp" if table_len >= 6 => has_maxp = true,
            b"cmap" if table_len >= 4 => has_cmap = true,
            b"hmtx" if table_len >= 4 => has_hmtx = true,
            b"glyf" => has_glyf = true,
            b"loca" => has_loca = true,
            b"CFF " | b"CFF2" if table_len > 0 => has_cff = true,
            b"name" if table_len >= 6 => name_table = Some(table),
            _ => {}
        }
    }

    let has_outlines = if is_cff {
        has_cff
    } else {
        has_glyf && has_loca
    };
    if !(has_head && has_hhea && has_maxp && has_cmap && has_hmtx && has_outlines) {
        return None;
    }
    Some(name_table)
}

fn extract_name_strings(name_table: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let Some(count) = read_u16_be(name_table, 2).map(usize::from) else {
        return out;
    };
    let Some(string_offset) = read_u16_be(name_table, 4).map(usize::from) else {
        return out;
    };
    if string_offset > name_table.len() {
        return out;
    }
    for i in 0..count.min(256) {
        let Some(rec) = 6usize.checked_add(i * 12) else {
            break;
        };
        let (Some(platform_id), Some(name_id), Some(length), Some(offset)) = (
            read_u16_be(name_table, rec),
            read_u16_be(name_table, rec + 6),
            read_u16_be(name_table, rec + 8).map(usize::from),
            read_u16_be(name_table, rec + 10).map(usize::from),
        ) else {
            break;
        };
        // Family (1), Subfamily (2), Full name (4), PostScript name (6), Typographic family (16)
        if !matches!(name_id, 1 | 2 | 4 | 6 | 16) || length == 0 {
            continue;
        }
        let Some(start) = string_offset.checked_add(offset) else {
            continue;
        };
        let Some(end) = start.checked_add(length) else {
            continue;
        };
        let Some(raw) = name_table.get(start..end) else {
            continue;
        };
        let decoded = match platform_id {
            0 | 3 if raw.len().is_multiple_of(2) => {
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| u16::from_be_bytes(pair))
                    .collect();
                String::from_utf16(&units).ok()
            }
            1 if raw.iter().all(|&b| b.is_ascii()) => {
                std::str::from_utf8(raw).ok().map(str::to_owned)
            }
            _ => None,
        };
        if let Some(text) = decoded {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
        }
    }
    out
}

fn score_cjk_face_names(names: &[String], want_bold: bool) -> i32 {
    if names.is_empty() {
        return 0;
    }
    let joined = names.join(" ").to_ascii_lowercase();
    let mut score = 0;

    if joined.contains("pingfang sc") || joined.contains("pingfangsc") {
        score += 100;
    } else if joined.contains("microsoft yahei ui") {
        // Microsoft YaHei UI matches Segoe UI vertical metrics on Windows.
        score += 100;
    } else if joined.contains("microsoft yahei") {
        score += 90;
    } else if joined.contains("hiragino sans gb")
        || joined.contains("noto sans cjk sc")
        || joined.contains("source han sans sc")
        || joined.contains("songti sc")
        || joined.contains("heiti sc")
        || joined.contains("stheiti")
        || joined.contains("simsun")
        || joined.contains("simhei")
    {
        score += 80;
    } else if joined.contains(" sc") || joined.contains("-sc") || joined.ends_with("sc") {
        score += 40;
    }

    if want_bold {
        if joined.contains("semibold") {
            score += 28;
        } else if joined.contains("bold") {
            score += 24;
        } else if joined.contains("medium") {
            score += 12;
        }
        if joined.contains("regular") {
            score -= 10;
        }
        if joined.contains("light") || joined.contains("ultralight") || joined.contains("thin") {
            score -= 24;
        }
        if joined.contains("heavy") {
            score -= 6;
        }
    } else {
        if joined.contains("regular") {
            score += 20;
        }
        if joined.contains("bold")
            || joined.contains("semibold")
            || joined.contains("ultralight")
            || joined.contains("thin")
            || joined.contains("heavy")
        {
            score -= 18;
        }
        if joined.contains("light") {
            score -= 8;
        }
        if joined.contains("medium") {
            score -= 4;
        }
    }

    if joined.contains(" hk")
        || joined.contains("pingfanghk")
        || joined.contains(" tc")
        || joined.contains("pingfangtc")
        || joined.contains(" jp")
        || joined.contains(" kr")
    {
        score -= 50;
    }

    score
}

/// Validates SFNT/TTC font bytes so `epaint` never panics on corrupt/truncated system font files,
/// and selects the preferred Simplified Chinese Regular or SemiBold/Bold face index for `.ttc` collections.
pub fn validate_and_select_font_face_weighted(bytes: &[u8], want_bold: bool) -> Option<u32> {
    if bytes.len() < 12 {
        return None;
    }
    if &bytes[0..4] == b"ttcf" {
        let version = read_u32_be(bytes, 4)?;
        if version != 0x0001_0000 && version != 0x0002_0000 {
            return None;
        }
        let num_fonts = read_u32_be(bytes, 8)? as usize;
        if num_fonts == 0 || num_fonts > MAX_TTC_FONTS {
            return None;
        }
        let table_end = 12usize.checked_add(num_fonts.checked_mul(4)?)?;
        if table_end > bytes.len() {
            return None;
        }

        let mut best: Option<(u32, i32)> = None;
        for idx in 0..num_fonts {
            let offset = read_u32_be(bytes, 12 + idx * 4)? as usize;
            let name_table = validate_sfnt_face(bytes, offset)?;
            let names = name_table.map(extract_name_strings).unwrap_or_default();
            let score = score_cjk_face_names(&names, want_bold);
            let idx_u32 = u32::try_from(idx).ok()?;
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((idx_u32, score));
            }
        }
        return best.map(|(idx, _)| idx);
    }

    validate_sfnt_face(bytes, 0)?;
    Some(0)
}

/// Validates SFNT/TTC font bytes and selects the preferred Simplified Chinese Regular face index.
pub fn validate_and_select_font_face(bytes: &[u8]) -> Option<u32> {
    validate_and_select_font_face_weighted(bytes, false)
}

#[cfg(windows)]
fn windows_font_paths(names: &[&str]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        let fonts_dir = PathBuf::from(windir).join("Fonts");
        for name in names {
            paths.push(fonts_dir.join(name));
        }
    }
    for name in names {
        let fallback = PathBuf::from(r"C:\Windows\Fonts").join(name);
        if !paths.contains(&fallback) {
            paths.push(fallback);
        }
    }
    paths
}

fn load_first_valid_font(candidates: &[PathBuf], want_bold: bool) -> Option<FontData> {
    for candidate in candidates {
        let Ok(bytes) = std::fs::read(candidate) else {
            continue;
        };
        let Some(face_index) = validate_and_select_font_face_weighted(&bytes, want_bold) else {
            continue;
        };
        let mut data = FontData::from_owned(bytes);
        data.index = face_index;
        return Some(data);
    }
    None
}

fn cjk_font_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_paths(&["msyh.ttc", "simhei.ttf", "simsun.ttc"])
    }
    #[cfg(target_os = "macos")]
    {
        let mut paths = vec![
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
            PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
        ];
        // macOS 15+ may place PingFang.ttc inside MobileAsset_Font7 asset bundles.
        if let Ok(entries) =
            std::fs::read_dir("/System/Library/AssetsV2/com_apple_MobileAsset_Font7")
        {
            for entry in entries.flatten() {
                let candidate = entry.path().join("AssetData").join("PingFang.ttc");
                if candidate.is_file() {
                    paths.push(candidate);
                }
            }
        }
        for fallback in [
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/System/Library/Fonts/Supplemental/Songti.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ] {
            paths.push(PathBuf::from(fallback));
        }
        paths
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        vec![
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc"),
        ]
    }
}

fn cjk_bold_font_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_paths(&["msyhbd.ttc", "msyh.ttc"])
    }
    #[cfg(target_os = "macos")]
    {
        cjk_font_candidates()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        vec![
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
            PathBuf::from("/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc"),
        ]
    }
}

fn latin_regular_font_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_paths(&["segoeui.ttf"])
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn latin_semibold_font_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_paths(&["seguisb.ttf", "segoeuib.ttf"])
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn mono_font_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_paths(&["CascadiaMono.ttf", "CascadiaCode.ttf", "consola.ttf"])
    }
    #[cfg(target_os = "macos")]
    {
        vec![
            PathBuf::from("/System/Library/Fonts/SFNSMono.ttf"),
            PathBuf::from("/System/Library/Fonts/Menlo.ttc"),
        ]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        vec![PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        )]
    }
}

pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();

    let mut prop_front: Vec<String> = Vec::new();
    let mut sb_front: Vec<String> = Vec::new();
    let mut mono_front: Vec<String> = Vec::new();

    if let Some(latin_reg) = load_first_valid_font(&latin_regular_font_candidates(), false) {
        let name = "system_latin_regular".to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(latin_reg));
        prop_front.push(name);
    }

    if let Some(latin_sb) = load_first_valid_font(&latin_semibold_font_candidates(), true) {
        let name = "system_latin_semibold".to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(latin_sb));
        sb_front.push(name);
    }

    let mut cjk_reg_name: Option<String> = None;
    if let Some(cjk_reg) = load_first_valid_font(&cjk_font_candidates(), false) {
        let name = "system_cjk_regular".to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(cjk_reg));
        prop_front.push(name.clone());
        cjk_reg_name = Some(name);
    }

    if let Some(cjk_sb) = load_first_valid_font(&cjk_bold_font_candidates(), true) {
        let name = "system_cjk_semibold".to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(cjk_sb));
        sb_front.push(name);
    } else if let Some(ref reg_name) = cjk_reg_name {
        sb_front.push(reg_name.clone());
    }

    if let Some(mono) = load_first_valid_font(&mono_font_candidates(), false) {
        let name = "system_mono".to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(mono));
        mono_front.push(name);
    }

    // Prepend native crisp fonts ahead of egui's Ubuntu-Light default in Proportional.
    let prop_family = fonts.families.entry(FontFamily::Proportional).or_default();
    for name in prop_front.iter().rev() {
        prop_family.insert(0, name.clone());
    }
    let prop_snapshot = prop_family.clone();

    // Register true SemiBold family with full Proportional fallback chain.
    let mut sb_chain = sb_front;
    for fallback in &prop_snapshot {
        if !sb_chain.contains(fallback) {
            sb_chain.push(fallback.clone());
        }
    }
    fonts.families.insert(semibold_family(), sb_chain);

    // Prepend native crisp monospace fonts ahead of Hack, with CJK fallback at tail.
    let mono_family = fonts.families.entry(FontFamily::Monospace).or_default();
    for name in mono_front.iter().rev() {
        mono_family.insert(0, name.clone());
    }
    if let Some(reg_name) = cjk_reg_name {
        mono_family.push(reg_name);
    }

    fonts
}

pub fn configure_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());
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

    fn build_name_table(family: &str, subfamily: &str) -> Vec<u8> {
        let entries = [(1u16, family), (2u16, subfamily)];
        let mut storage = Vec::new();
        let mut records = Vec::new();
        for (name_id, text) in entries {
            let offset = storage.len() as u16;
            let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            let len = utf16.len() as u16;
            storage.extend_from_slice(&utf16);
            records.extend_from_slice(&3u16.to_be_bytes()); // platform_id = Windows
            records.extend_from_slice(&1u16.to_be_bytes()); // encoding_id = Unicode BMP
            records.extend_from_slice(&0x0409u16.to_be_bytes()); // lang
            records.extend_from_slice(&name_id.to_be_bytes());
            records.extend_from_slice(&len.to_be_bytes());
            records.extend_from_slice(&offset.to_be_bytes());
        }
        let count = entries.len() as u16;
        let string_offset = (6 + records.len()) as u16;
        let mut table = Vec::new();
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&count.to_be_bytes());
        table.extend_from_slice(&string_offset.to_be_bytes());
        table.extend_from_slice(&records);
        table.extend_from_slice(&storage);
        table
    }

    fn build_minimal_sfnt(base_offset: usize, family: &str, subfamily: &str) -> Vec<u8> {
        let name = build_name_table(family, subfamily);
        let tables: [([u8; 4], Vec<u8>); 8] = [
            (*b"cmap", vec![0; 4]),
            (*b"glyf", vec![0; 4]),
            (*b"head", vec![0; 54]),
            (*b"hhea", vec![0; 36]),
            (*b"hmtx", vec![0; 4]),
            (*b"loca", vec![0; 4]),
            (*b"maxp", vec![0; 6]),
            (*b"name", name),
        ];
        let mut out = Vec::new();
        out.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]);
        out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let mut data_offset = base_offset + 12 + tables.len() * 16;
        for (tag, body) in &tables {
            out.extend_from_slice(tag);
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&(data_offset as u32).to_be_bytes());
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            data_offset += body.len();
        }
        for (_, body) in &tables {
            out.extend_from_slice(body);
        }
        out
    }

    #[test]
    fn embedded_logo_decodes_as_non_empty_window_icon() {
        let icon = load_window_icon().expect("embedded logo PNG must decode");
        assert!(icon.width > 0);
        assert!(icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    fn relative_luminance(c: Color32) -> f64 {
        fn channel(v: u8) -> f64 {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast_ratio(fg: Color32, bg: Color32) -> f64 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (bright + 0.05) / (dark + 0.05)
    }

    #[test]
    fn palette_matches_korvexor_v05_high_contrast_light_colors() {
        assert_eq!(Palette::CANVAS, Color32::from_rgb(0xf3, 0xf5, 0xf8));
        assert_eq!(Palette::SIDEBAR, Color32::from_rgb(0xfa, 0xfb, 0xfd));
        assert_eq!(Palette::CARD, Color32::from_rgb(0xff, 0xff, 0xff));
        assert_eq!(Palette::INK, Color32::from_rgb(0x0f, 0x17, 0x2a));
        assert_eq!(Palette::INK_SUB, Color32::from_rgb(0x33, 0x41, 0x55));
        assert_eq!(Palette::ACCENT, Color32::from_rgb(0x0e, 0x74, 0x90));
        assert_eq!(Palette::OK_SOLID, Color32::from_rgb(0x05, 0x96, 0x69));
        assert_eq!(Palette::OK_SOLID_HOVER, Color32::from_rgb(0x04, 0x78, 0x57));
        assert_eq!(
            Palette::OK_SOLID_ACTIVE,
            Color32::from_rgb(0x06, 0x5f, 0x46)
        );
        assert_eq!(Palette::CLOSE_HOVER, Color32::from_rgb(0xdc, 0x26, 0x26));

        // Verify WCAG AA (>= 4.5:1) contrast on both white cards and canvas surface
        assert!(contrast_ratio(Palette::INK, Palette::CARD) >= 15.0);
        assert!(contrast_ratio(Palette::INK_SUB, Palette::CARD) >= 9.0);
        assert!(contrast_ratio(Palette::MUTED, Palette::CARD) >= 5.5);
        assert!(contrast_ratio(Palette::MUTED, Palette::CANVAS) >= 4.5);
        assert!(contrast_ratio(Palette::ACCENT_INK, Palette::ACCENT_SOFT) >= 6.5);
        assert!(contrast_ratio(Palette::OK_INK, Palette::OK_BG) >= 5.5);
        assert!(contrast_ratio(Palette::WARN_INK, Palette::WARN_BG) >= 5.5);
        assert!(contrast_ratio(Palette::ERR_INK, Palette::ERR_BG) >= 5.5);
    }

    #[test]
    fn font_validator_rejects_corrupt_or_truncated_bytes() {
        assert_eq!(validate_and_select_font_face(&[]), None);
        assert_eq!(validate_and_select_font_face(b"not a font file"), None);
        assert_eq!(
            validate_and_select_font_face(&[0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]),
            None
        );

        let mut valid = build_minimal_sfnt(0, "Microsoft YaHei", "Regular");
        assert_eq!(validate_and_select_font_face(&valid), Some(0));

        // Truncating any byte off the end must be rejected.
        valid.pop();
        assert_eq!(validate_and_select_font_face(&valid), None);

        // Truncated TTC header must be rejected.
        let bad_ttc = b"ttcf\x00\x01\x00\x00\x00\x00\x00\x02\x00\x00";
        assert_eq!(validate_and_select_font_face(bad_ttc), None);
    }

    #[test]
    fn ttc_validator_selects_simplified_chinese_regular_face_over_hk_or_bold() {
        let header_len = 12 + 3 * 4;
        let face0 = build_minimal_sfnt(header_len, "PingFang HK", "Regular");
        let face1_offset = header_len + face0.len();
        let face1 = build_minimal_sfnt(face1_offset, "PingFang SC", "Semibold");
        let face2_offset = face1_offset + face1.len();
        let face2 = build_minimal_sfnt(face2_offset, "PingFang SC", "Regular");

        let mut ttc = Vec::new();
        ttc.extend_from_slice(b"ttcf");
        ttc.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        ttc.extend_from_slice(&3u32.to_be_bytes());
        ttc.extend_from_slice(&(header_len as u32).to_be_bytes());
        ttc.extend_from_slice(&(face1_offset as u32).to_be_bytes());
        ttc.extend_from_slice(&(face2_offset as u32).to_be_bytes());
        ttc.extend_from_slice(&face0);
        ttc.extend_from_slice(&face1);
        ttc.extend_from_slice(&face2);

        assert_eq!(validate_and_select_font_face(&ttc), Some(2));
        assert_eq!(validate_and_select_font_face_weighted(&ttc, true), Some(1));

        // Truncating the TTC must reject the whole file safely.
        ttc.truncate(face2_offset + 8);
        assert_eq!(validate_and_select_font_face(&ttc), None);
    }

    #[test]
    fn ttc_validator_prefers_microsoft_yahei_ui_over_plain_yahei() {
        let header_len = 12 + 2 * 4;
        let face0 = build_minimal_sfnt(header_len, "Microsoft YaHei", "Regular");
        let face1_offset = header_len + face0.len();
        let face1 = build_minimal_sfnt(face1_offset, "Microsoft YaHei UI", "Regular");

        let mut ttc = Vec::new();
        ttc.extend_from_slice(b"ttcf");
        ttc.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        ttc.extend_from_slice(&2u32.to_be_bytes());
        ttc.extend_from_slice(&(header_len as u32).to_be_bytes());
        ttc.extend_from_slice(&(face1_offset as u32).to_be_bytes());
        ttc.extend_from_slice(&face0);
        ttc.extend_from_slice(&face1);

        assert_eq!(validate_and_select_font_face_weighted(&ttc, false), Some(1));
    }

    #[test]
    fn font_definitions_register_semibold_and_prioritize_native_fonts() {
        let defs = build_font_definitions();
        let sb = defs
            .families
            .get(&semibold_family())
            .expect("SemiBold family must be registered");
        assert!(!sb.is_empty());

        let prop = defs
            .families
            .get(&FontFamily::Proportional)
            .expect("Proportional family must exist");
        #[cfg(windows)]
        {
            assert_eq!(
                prop.first().map(String::as_str),
                Some("system_latin_regular")
            );
            assert_eq!(
                sb.first().map(String::as_str),
                Some("system_latin_semibold")
            );
        }
        let _ = prop;
    }

    #[test]
    fn installed_system_cjk_font_candidate_validates_cleanly_when_present() {
        for candidate in cjk_font_candidates() {
            if let Ok(bytes) = std::fs::read(&candidate) {
                assert!(
                    validate_and_select_font_face(&bytes).is_some(),
                    "expected readable system CJK font {} to validate cleanly",
                    candidate.display()
                );
                break;
            }
        }
    }
}
