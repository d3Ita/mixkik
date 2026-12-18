//! Couleurs et style de l'interface.

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x0e, 0x10, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x15, 0x18, 0x1e);
pub const STRIP: Color32 = Color32::from_rgb(0x1a, 0x1e, 0x25);
pub const STRIP_BORDER: Color32 = Color32::from_rgb(0x27, 0x2c, 0x35);
pub const TRACK: Color32 = Color32::from_rgb(0x0a, 0x0b, 0x0e);
/// Fond des boutons, interrupteurs et onglets.
pub const CONTROL: Color32 = Color32::from_rgb(0x25, 0x2a, 0x33);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(0x31, 0x37, 0x42);
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xee);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8c, 0x93, 0xa0);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x59, 0x60, 0x6c);

pub const GREEN: Color32 = Color32::from_rgb(0x34, 0xd3, 0x79);
pub const YELLOW: Color32 = Color32::from_rgb(0xf5, 0xc5, 0x18);
pub const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x9a, 0x2a);
pub const RED: Color32 = Color32::from_rgb(0xef, 0x4b, 0x4b);
pub const BLUE: Color32 = Color32::from_rgb(0x3b, 0x9c, 0xf0);

/// Couleur d'accent de chaque tranche d'entrée, dans l'ordre.
const INPUT_ACCENTS: [Color32; 6] = [
    Color32::from_rgb(0xe6, 0x7e, 0x22),
    Color32::from_rgb(0x27, 0xae, 0x60),
    Color32::from_rgb(0x8e, 0x7c, 0xc3),
    Color32::from_rgb(0x16, 0xa0, 0x85),
    Color32::from_rgb(0xd9, 0x4f, 0x8a),
    Color32::from_rgb(0xc0, 0x9b, 0x3a),
];

#[must_use]
pub fn input_accent(index: usize) -> Color32 {
    INPUT_ACCENTS[index % INPUT_ACCENTS.len()]
}

/// Couleur d'une appli, toujours la même pour un même exécutable.
#[must_use]
pub fn app_accent(key: &str) -> Color32 {
    // FNV-1a : petit hachage stable d'une version à l'autre.
    let hash = key.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    // Mélange final (murmur3) : des noms proches donnent des couleurs éloignées.
    let mut h = hash ^ (hash >> 16);
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    APP_ACCENTS[h as usize % APP_ACCENTS.len()]
}

const APP_ACCENTS: [Color32; 12] = [
    Color32::from_rgb(0x27, 0xae, 0x60),
    Color32::from_rgb(0x8e, 0x7c, 0xc3),
    Color32::from_rgb(0x16, 0xa0, 0x85),
    Color32::from_rgb(0xd9, 0x4f, 0x8a),
    Color32::from_rgb(0xc0, 0x9b, 0x3a),
    Color32::from_rgb(0x5d, 0xad, 0xe2),
    Color32::from_rgb(0xe0, 0x6c, 0x4f),
    Color32::from_rgb(0x9b, 0xc5, 0x3d),
    Color32::from_rgb(0xe6, 0x7e, 0x22),
    Color32::from_rgb(0x3d, 0x8b, 0xc5),
    Color32::from_rgb(0xb0, 0x6a, 0xd0),
    Color32::from_rgb(0x2f, 0xc4, 0xb2),
];

#[must_use]
pub fn output_accent(monitor: bool) -> Color32 {
    if monitor {
        Color32::from_rgb(0x9a, 0xa7, 0xb8)
    } else {
        BLUE
    }
}

/// Applique le thème sombre de mixkik.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = TRACK;
        v.faint_bg_color = PANEL;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = BLUE.gamma_multiply(0.6);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        let radius = CornerRadius::same(7);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = radius;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STRIP_BORDER);
        v.widgets.inactive.weak_bg_fill = CONTROL;
        v.widgets.inactive.bg_fill = CONTROL;
        v.widgets.hovered.weak_bg_fill = CONTROL_HOVER;
        v.widgets.hovered.bg_fill = CONTROL_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, STRIP_BORDER);
        v.slider_trailing_fill = true;

        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.slider_width = 220.0;
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.5));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(13.5));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(18.0));
    });
}
