//! Visual language: colour palette, spacing and widget styling.
//!
//! One accent colour per theme, soft rounded corners, generous spacing and a
//! subtle elevation system (background -> panel -> card) gives the app its
//! modern, calm look in both dark and light mode.

use eframe::egui::{
    self, Color32, FontFamily, FontId, Rounding, Shadow, Stroke, TextStyle, Vec2, Visuals,
};

#[derive(Clone, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
}

pub const ACCENTS: [(&str, u8, u8, u8); 5] = [
    ("blue", 0x4F, 0x8C, 0xFF),
    ("violet", 0x8B, 0x5C, 0xF6),
    ("emerald", 0x2E, 0xC4, 0x8A),
    ("rose", 0xF4, 0x5B, 0x7A),
    ("amber", 0xF5, 0xA5, 0x24),
];

pub fn accent_color(key: &str) -> Color32 {
    let (_, r, g, b) = ACCENTS
        .iter()
        .find(|(name, _, _, _)| *name == key)
        .copied()
        .unwrap_or(ACCENTS[0]);
    Color32::from_rgb(r, g, b)
}

pub fn palette(dark: bool, accent_key: &str) -> Palette {
    let accent = accent_color(accent_key);
    if dark {
        Palette {
            bg: Color32::from_rgb(0x0B, 0x0E, 0x13),
            panel: Color32::from_rgb(0x12, 0x16, 0x1D),
            card: Color32::from_rgb(0x18, 0x1E, 0x27),
            card_hover: Color32::from_rgb(0x20, 0x27, 0x33),
            border: Color32::from_rgb(0x25, 0x2C, 0x38),
            text: Color32::from_rgb(0xE8, 0xEE, 0xF7),
            muted: Color32::from_rgb(0x93, 0xA0, 0xB4),
            accent,
            on_accent: Color32::from_rgb(0x0A, 0x0D, 0x12),
            success: Color32::from_rgb(0x3F, 0xD1, 0x8A),
            warning: Color32::from_rgb(0xF5, 0xB5, 0x3D),
            error: Color32::from_rgb(0xF8, 0x6A, 0x6A),
        }
    } else {
        Palette {
            bg: Color32::from_rgb(0xF2, 0xF5, 0xFA),
            panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_hover: Color32::from_rgb(0xF6, 0xF8, 0xFC),
            border: Color32::from_rgb(0xDF, 0xE5, 0xEE),
            text: Color32::from_rgb(0x10, 0x17, 0x22),
            muted: Color32::from_rgb(0x64, 0x70, 0x84),
            accent,
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            success: Color32::from_rgb(0x15, 0x9F, 0x63),
            warning: Color32::from_rgb(0xC0, 0x83, 0x00),
            error: Color32::from_rgb(0xD9, 0x2B, 0x2B),
        }
    }
}

/// Install fonts, sizes and widget rounding for the whole application.
pub fn apply(ctx: &egui::Context, dark: bool, accent_key: &str) {
    let p = palette(dark, accent_key);
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg;
    visuals.window_fill = p.panel;
    visuals.extreme_bg_color = if dark {
        Color32::from_rgb(0x08, 0x0A, 0x0E)
    } else {
        Color32::from_rgb(0xEA, 0xEF, 0xF6)
    };
    visuals.faint_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.slider_trailing_fill = true;
    visuals.window_rounding = Rounding::same(16.0);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_shadow = Shadow {
        offset: Vec2::new(0.0, 12.0),
        blur: 32.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if dark { 120 } else { 40 }),
    };
    visuals.popup_shadow = visuals.window_shadow;

    let rounding = Rounding::same(10.0);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.bg_fill = p.card;
    visuals.widgets.inactive.weak_bg_fill = p.card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.rounding = rounding;
    visuals.widgets.hovered.bg_fill = p.card_hover;
    visuals.widgets.hovered.weak_bg_fill = p.card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent.gamma_multiply(0.7));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    visuals.widgets.hovered.rounding = rounding;
    visuals.widgets.active.bg_fill = p.accent.gamma_multiply(0.28);
    visuals.widgets.active.weak_bg_fill = p.accent.gamma_multiply(0.28);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    visuals.widgets.active.rounding = rounding;
    visuals.widgets.open.bg_fill = p.card;
    visuals.widgets.open.weak_bg_fill = p.card;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.open.rounding = rounding;

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 150.0;
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(21.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();
    ctx.set_style(style);
}
