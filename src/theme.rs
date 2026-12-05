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
    pub accent2: Color32,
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

/// Primary + secondary accent used for gradients and glows.
pub fn accent_pair(key: &str) -> (Color32, Color32) {
    match key {
        "violet" => (
            Color32::from_rgb(0x8B, 0x5C, 0xF6),
            Color32::from_rgb(0x4F, 0x8C, 0xFF),
        ),
        "emerald" => (
            Color32::from_rgb(0x2E, 0xC4, 0x8A),
            Color32::from_rgb(0x14, 0xB8, 0xA6),
        ),
        "rose" => (
            Color32::from_rgb(0xF4, 0x5B, 0x7A),
            Color32::from_rgb(0xFB, 0x92, 0x3C),
        ),
        "amber" => (
            Color32::from_rgb(0xF5, 0xA5, 0x24),
            Color32::from_rgb(0xF4, 0x5B, 0x7A),
        ),
        _ => (
            Color32::from_rgb(0x4F, 0x8C, 0xFF),
            Color32::from_rgb(0x8B, 0x5C, 0xF6),
        ),
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
        channel(a.a(), b.a()),
    )
}

pub fn palette(dark: bool, accent_key: &str) -> Palette {
    let (accent, accent2) = accent_pair(accent_key);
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
            accent2,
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
            accent2,
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            success: Color32::from_rgb(0x15, 0x9F, 0x63),
            warning: Color32::from_rgb(0xC0, 0x83, 0x00),
            error: Color32::from_rgb(0xD9, 0x2B, 0x2B),
        }
    }
}

/// Soft ambient glows painted behind the UI (GPU friendly, few draw calls).
pub fn paint_glows(ctx: &egui::Context, p: &Palette) {
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("qconv-glows"),
    ));
    let spots = [
        (
            p.accent,
            0.085,
            egui::pos2(screen.right() - 90.0, screen.top() + 40.0),
            360.0,
        ),
        (
            p.accent2,
            0.070,
            egui::pos2(screen.left() + 60.0, screen.bottom() - 30.0),
            320.0,
        ),
    ];
    for (color, alpha, center, radius) in spots {
        let mut current = radius;
        let mut fade = alpha;
        for _ in 0..6 {
            painter.circle_filled(center, current, color.gamma_multiply(fade));
            current *= 0.78;
            fade *= 0.62;
        }
    }
}

fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

/// Primary call-to-action with a soft gradient, lift and glow animation.
pub fn gradient_button(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    p: &Palette,
    enabled: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 40.0), egui::Sense::click());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::new(("qconv-primary", id)), hovered, 0.14);
    let body = rect.translate(egui::vec2(0.0, -1.5 * t));
    let alpha = if enabled { 1.0 } else { 0.35 };

    if enabled {
        ui.painter().rect_filled(
            body.expand(1.0 + 2.0 * t),
            Rounding::same(14.0),
            with_alpha(p.accent, 0.10 + 0.14 * t),
        );
    }
    ui.painter()
        .rect_filled(body, Rounding::same(12.0), with_alpha(p.accent, alpha));
    let top = egui::Rect::from_min_size(body.min, egui::vec2(body.width(), body.height() * 0.55));
    ui.painter().rect_filled(
        top,
        Rounding::same(12.0),
        with_alpha(p.accent2, 0.32 * alpha),
    );
    let highlight = egui::Rect::from_min_max(
        body.min + egui::vec2(2.0, 2.0),
        egui::pos2(body.right() - 2.0, body.top() + body.height() * 0.42),
    );
    ui.painter().rect_filled(
        highlight,
        Rounding::same(10.0),
        Color32::from_white_alpha((16.0 * alpha) as u8),
    );
    ui.painter().text(
        body.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::new(13.5, crate::fonts::bold_family()),
        with_alpha(p.on_accent, alpha),
    );
    response
}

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
