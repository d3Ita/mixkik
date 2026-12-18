//! Widgets dessinés à la main : fader de tranche avec vumètre à LED intégré,
//! curseur d'envoi, interrupteur, boutons, onglets.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, Vec2, pos2, vec2,
};

use crate::meter::MeterState;
use crate::theme;

/// Courbe du fader : plus de précision autour de 0 dB, comme sur une console.
/// Le vumètre intégré suit la même courbe : un signal à -10 dB allume les
/// LED jusqu'à la graduation « -10 ».
pub mod taper {
    /// Points (dB, position 0 → 1) de la courbe.
    const POINTS: [(f32, f32); 9] = [
        (-60.0, 0.0),
        (-40.0, 0.12),
        (-30.0, 0.22),
        (-20.0, 0.36),
        (-10.0, 0.55),
        (-5.0, 0.66),
        (0.0, 0.78),
        (6.0, 0.89),
        (12.0, 1.0),
    ];
    pub const MIN_DB: f32 = -60.0;
    pub const MAX_DB: f32 = 12.0;

    /// Position (0 → 1) d'une valeur en dB.
    #[must_use]
    pub fn position(db: f32) -> f32 {
        let db = db.clamp(MIN_DB, MAX_DB);
        for w in POINTS.windows(2) {
            let ((d0, p0), (d1, p1)) = (w[0], w[1]);
            if db <= d1 {
                return p0 + (db - d0) / (d1 - d0) * (p1 - p0);
            }
        }
        1.0
    }

    /// Valeur en dB d'une position (0 → 1).
    #[must_use]
    pub fn db(position: f32) -> f32 {
        let p = position.clamp(0.0, 1.0);
        for w in POINTS.windows(2) {
            let ((d0, p0), (d1, p1)) = (w[0], w[1]);
            if p <= p1 {
                return d0 + (p - p0) / (p1 - p0) * (d1 - d0);
            }
        }
        MAX_DB
    }
}

/// Largeur du fader de tranche, graduations comprises.
pub const FADER_WIDTH: f32 = 96.0;
const SCALE_WIDTH: f32 = 24.0;
const RAIL_WIDTH: f32 = 44.0;
const KNOB_SIZE: Vec2 = vec2(58.0, 28.0);
/// Pas vertical des LED du vumètre, et hauteur d'une LED.
const LED_PITCH: f32 = 4.0;
const LED_HEIGHT: f32 = 2.5;

/// Couleur d'une LED selon le niveau qu'elle représente.
fn led_color(db: f32) -> Color32 {
    if db >= -3.0 {
        theme::RED
    } else if db >= -12.0 {
        theme::YELLOW
    } else {
        theme::GREEN
    }
}

/// Fader de tranche : rail large avec vumètre stéréo à LED intégré, et la
/// valeur en dB affichée sur le bouton.
///
/// Glisser pour régler (Maj : réglage fin), molette : ±0,5 dB, double-clic :
/// 0 dB.
pub fn channel_fader(
    ui: &mut Ui,
    db: &mut f32,
    height: f32,
    accent: Color32,
    meters: &[MeterState; 2],
    muted: bool,
) -> Response {
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(FADER_WIDTH, height), Sense::click_and_drag());
    let top = rect.top() + KNOB_SIZE.y / 2.0;
    let bottom = rect.bottom() - KNOB_SIZE.y / 2.0;
    let span = bottom - top;

    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -response.drag_delta().y / span * if fine { 0.2 } else { 1.0 };
        *db = taper::db(taper::position(*db) + delta);
        response.mark_changed();
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            *db = (*db + 0.5 * scroll.signum()).clamp(taper::MIN_DB, taper::MAX_DB);
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            response.mark_changed();
        }
    }
    if response.double_clicked() {
        *db = 0.0;
        response.mark_changed();
    }

    let painter = ui.painter_at(rect.expand(4.0));
    let y_of = |d: f32| bottom - taper::position(d) * span;
    let rail_left = rect.left() + SCALE_WIDTH + 6.0;
    let rail = Rect::from_x_y_ranges(
        rail_left..=rail_left + RAIL_WIDTH,
        rect.top() + 4.0..=rect.bottom() - 4.0,
    );

    // Graduations : une seule échelle pour le fader et le vumètre.
    for (d, label) in [
        (12.0, "+12"),
        (6.0, "+6"),
        (0.0, "0"),
        (-6.0, "-6"),
        (-12.0, "-12"),
        (-20.0, "-20"),
        (-30.0, "-30"),
        (-40.0, "-40"),
        (-60.0, "-∞"),
    ] {
        let y = y_of(d);
        let color = if d == 0.0 {
            theme::TEXT
        } else {
            theme::TEXT_FAINT
        };
        painter.hline(
            rail.left() - 5.0..=rail.left() - 2.0,
            y,
            Stroke::new(1.0, color),
        );
        painter.text(
            pos2(rail.left() - 7.0, y),
            Align2::RIGHT_CENTER,
            label,
            FontId::monospace(9.0),
            color,
        );
    }

    // Rail creusé.
    painter.rect_filled(rail, CornerRadius::same(8), theme::TRACK);
    painter.rect_stroke(
        rail,
        CornerRadius::same(8),
        Stroke::new(1.0, theme::STRIP_BORDER),
        StrokeKind::Inside,
    );

    // Vumètre stéréo : deux colonnes de LED dans le rail.
    let bar_width = 11.0;
    let gap = 4.0;
    let columns = [
        rail.center().x - gap / 2.0 - bar_width,
        rail.center().x + gap / 2.0,
    ];
    let count = (span / LED_PITCH).floor().max(1.0) as usize;
    for (meter, x) in meters.iter().zip(columns) {
        let silent = meter.level_db() <= taper::MIN_DB + 0.5;
        let level = taper::position(meter.level_db());
        for i in 0..count {
            let p = (i as f32 + 0.5) / count as f32;
            let lit = !silent && p <= level;
            let color = if muted {
                Color32::from_gray(130)
            } else {
                led_color(taper::db(p))
            };
            let color = if lit {
                color
            } else {
                color.gamma_multiply(0.08)
            };
            let y = bottom - i as f32 / count as f32 * span;
            let led = Rect::from_x_y_ranges(x..=x + bar_width, y - LED_HEIGHT..=y);
            painter.rect_filled(led, 1.0, color);
        }
        if meter.hold_db() > taper::MIN_DB + 0.5 {
            let y = bottom - taper::position(meter.hold_db()) * span;
            painter.hline(x..=x + bar_width, y, Stroke::new(2.0, Color32::WHITE));
        }
    }

    // Bouton, avec la valeur en dB dessus.
    let knob = Rect::from_center_size(pos2(rail.center().x, y_of(*db)), KNOB_SIZE);
    let lit = response.dragged() || response.hovered();
    painter.rect_filled(
        knob.translate(vec2(0.0, 3.0)).expand(1.0),
        CornerRadius::same(7),
        Color32::from_black_alpha(150),
    );
    let (upper, lower) = if lit {
        (
            Color32::from_rgb(0x4d, 0x55, 0x64),
            Color32::from_rgb(0x3b, 0x42, 0x4f),
        )
    } else {
        (
            Color32::from_rgb(0x40, 0x47, 0x54),
            Color32::from_rgb(0x30, 0x36, 0x41),
        )
    };
    painter.rect_filled(knob, CornerRadius::same(7), lower);
    let upper_half = Rect::from_min_max(knob.min, pos2(knob.max.x, knob.center().y));
    painter.rect_filled(
        upper_half,
        CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        },
        upper,
    );
    painter.rect_stroke(
        knob,
        CornerRadius::same(7),
        Stroke::new(1.0, Color32::from_white_alpha(30)),
        StrokeKind::Inside,
    );
    painter.hline(
        knob.x_range().shrink(12.0),
        knob.bottom() - 4.5,
        Stroke::new(2.0, accent),
    );
    painter.text(
        knob.center() - vec2(0.0, 2.5),
        Align2::CENTER_CENTER,
        short_db(*db),
        FontId::monospace(12.0),
        Color32::WHITE,
    );
    response.on_hover_text("Glisser (Maj : précis) · molette · double-clic : 0 dB")
}

/// Valeur courte en dB (bouton du fader, envois).
#[must_use]
pub fn short_db(db: f32) -> String {
    if db <= taper::MIN_DB + 0.05 {
        "-∞".into()
    } else if db.abs() < 0.05 {
        "0.0".into()
    } else {
        format!("{db:+.1}")
    }
}

/// Curseur horizontal du niveau d'un envoi.
pub fn send_slider(
    ui: &mut Ui,
    db: &mut f32,
    width: f32,
    accent: Color32,
    enabled: bool,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 14.0), Sense::click_and_drag());
    let track = Rect::from_x_y_ranges(
        rect.left() + 6.0..=rect.right() - 6.0,
        rect.center().y - 2.0..=rect.center().y + 2.0,
    );
    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = response.drag_delta().x / track.width() * if fine { 0.2 } else { 1.0 };
        *db = taper::db(taper::position(*db) + delta);
        response.mark_changed();
    }
    if response.double_clicked() {
        *db = 0.0;
        response.mark_changed();
    }
    let painter = ui.painter_at(rect.expand(2.0));
    painter.rect_filled(track, 2.0, theme::TRACK);
    let x = track.left() + taper::position(*db) * track.width();
    let color = if enabled {
        accent
    } else {
        theme::TEXT_FAINT.gamma_multiply(0.6)
    };
    painter.rect_filled(
        Rect::from_x_y_ranges(track.left()..=x, track.y_range()),
        2.0,
        color,
    );
    let zero = track.left() + taper::position(0.0) * track.width();
    painter.vline(
        zero,
        track.y_range().expand(3.0),
        Stroke::new(1.0, theme::TEXT_FAINT),
    );
    let radius = if response.hovered() || response.dragged() {
        6.0
    } else {
        5.0
    };
    painter.circle_filled(pos2(x, rect.center().y), radius, theme::TEXT);
    response
}

/// Petit interrupteur marche/arrêt.
pub fn switch(ui: &mut Ui, on: bool, accent: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::click());
    let t = ui.ctx().animate_bool(response.id, on);
    let painter = ui.painter_at(rect.expand(1.0));
    painter.rect_filled(
        rect,
        CornerRadius::same(8),
        lerp_color(theme::CONTROL, accent, t),
    );
    let x = egui::lerp(rect.left() + 8.0..=rect.right() - 8.0, t);
    painter.circle_filled(pos2(x, rect.center().y), 6.0, Color32::WHITE);
    response
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        v.round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Bouton à deux états (muet, effets…), coins arrondis.
pub fn toggle_button(ui: &mut Ui, text: &str, on: bool, color: Color32, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let painter = ui.painter_at(rect);
    let fill = if on {
        color
    } else if response.hovered() {
        theme::CONTROL_HOVER
    } else {
        theme::CONTROL
    };
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    let text_color = if on { Color32::WHITE } else { theme::TEXT_DIM };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        text_color,
    );
    response
}

/// Onglets façon « segmented control ». Renvoie l'onglet cliqué.
pub fn tabs(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    let item = vec2(112.0, 30.0);
    let total = vec2(item.x * labels.len() as f32 + 8.0, item.y + 8.0);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(10), theme::BG);
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(4.0 + i as f32 * item.x, 4.0), item);
        let response = ui.interact(r, ui.scope_id().with(("onglet", i)), Sense::click());
        let on = i == selected;
        if on {
            ui.painter()
                .rect_filled(r, CornerRadius::same(7), theme::CONTROL_HOVER);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(7), theme::CONTROL);
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(13.0),
            if on { theme::TEXT } else { theme::TEXT_DIM },
        );
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Ce qu'affiche la pastille d'une tranche.
pub enum Badge<'a> {
    /// Icône de l'appli, lue dans son exécutable.
    Icon(&'a TextureHandle),
    /// Initiale du nom, si l'appli n'a pas d'icône.
    Letter(&'a str),
    Headphones,
    Mic,
    Broadcast,
}

/// Pastille d'une tranche : icône de l'appli, ou pictogramme dessiné.
pub fn badge(ui: &mut Ui, badge: &Badge<'_>, accent: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect.expand(1.0));
    if let Badge::Icon(texture) = badge {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    painter.rect_filled(rect, CornerRadius::same(9), accent.gamma_multiply(0.22));
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, accent.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let u = size / 34.0;
    let stroke = Stroke::new(2.0 * u, accent);
    match badge {
        Badge::Icon(_) => {}
        Badge::Letter(name) => {
            let initial: String = name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map_or_else(|| "?".into(), |c| c.to_uppercase().collect());
            painter.text(
                c,
                Align2::CENTER_CENTER,
                initial,
                FontId::proportional(size * 0.48),
                accent,
            );
        }
        Badge::Headphones => {
            // Arceau, puis les deux écouteurs.
            painter.add(arc(c + vec2(0.0, 1.0 * u), 9.0 * u, 180.0, 360.0, stroke));
            for side in [-1.0, 1.0] {
                let cup = Rect::from_center_size(
                    c + vec2(side * 8.0 * u, 4.5 * u),
                    vec2(5.0 * u, 9.0 * u),
                );
                painter.rect_filled(cup, CornerRadius::same((2.0 * u) as u8), accent);
            }
        }
        Badge::Mic => {
            let capsule = Rect::from_center_size(c - vec2(0.0, 3.5 * u), vec2(7.0 * u, 12.0 * u));
            painter.rect_filled(capsule, CornerRadius::same((3.5 * u) as u8), accent);
            painter.add(arc(c - vec2(0.0, 2.0 * u), 7.0 * u, 0.0, 180.0, stroke));
            painter.vline(c.x, c.y + 5.0 * u..=c.y + 9.0 * u, stroke);
            painter.hline(c.x - 4.0 * u..=c.x + 4.0 * u, c.y + 9.0 * u, stroke);
        }
        Badge::Broadcast => {
            painter.circle_filled(c, 2.8 * u, accent);
            for (radius, alpha) in [(6.5, 1.0), (11.0, 0.6)] {
                let s = Stroke::new(stroke.width, accent.gamma_multiply(alpha));
                painter.add(arc(c, radius * u, -45.0, 45.0, s));
                painter.add(arc(c, radius * u, 135.0, 225.0, s));
            }
        }
    }
}

/// Arc de cercle, angles en degrés (0 = droite, 90 = bas).
fn arc(center: egui::Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) -> egui::Shape {
    let steps = 24;
    let points = (0..=steps)
        .map(|k| {
            let a = (from + (to - from) * k as f32 / steps as f32).to_radians();
            center + radius * vec2(a.cos(), a.sin())
        })
        .collect();
    egui::Shape::line(points, stroke)
}

/// Petit voyant rond.
pub fn led(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// Barre horizontale de réduction de gain (compresseur), 0 à -20 dB.
pub fn reduction_bar(ui: &mut Ui, reduction_db: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, theme::TRACK);
    let amount = (-reduction_db / 20.0).clamp(0.0, 1.0);
    let filled =
        Rect::from_x_y_ranges(rect.right() - amount * width..=rect.right(), rect.y_range());
    painter.rect_filled(filled, 3.0, theme::ORANGE);
}

/// Texte d'une valeur en dB, « -∞ » tout en bas.
#[must_use]
pub fn db_text(db: f32) -> String {
    if db <= taper::MIN_DB + 0.05 {
        "-∞ dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

/// Carte d'une tranche, de taille fixe : toutes les tranches ont la même
/// hauteur, et leurs faders sont alignés.
pub fn strip_frame<R>(
    ui: &mut Ui,
    size: Vec2,
    accent: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let inner = egui::Frame::new()
        .fill(theme::STRIP)
        .stroke(Stroke::new(1.0, theme::STRIP_BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(
            STRIP_MARGIN as i8,
            STRIP_MARGIN as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(size.x - 2.0 * STRIP_MARGIN);
            ui.set_height(size.y - 2.0 * STRIP_MARGIN);
            ui.vertical(add).inner
        });
    // Liseré de couleur en haut de la carte.
    let rect = inner.response.rect;
    let band = Rect::from_x_y_ranges(rect.x_range().shrink(16.0), rect.top()..=rect.top() + 3.0);
    ui.painter().rect_filled(
        band,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 3,
            se: 3,
        },
        accent,
    );
    inner.inner
}

/// Marge intérieure d'une tranche.
pub const STRIP_MARGIN: f32 = 10.0;

#[cfg(test)]
mod tests {
    use super::taper;

    #[test]
    fn taper_roundtrip_and_monotonic() {
        let mut last = -1.0;
        let mut db = taper::MIN_DB;
        while db <= taper::MAX_DB {
            let p = taper::position(db);
            assert!(p > last, "la courbe doit monter");
            assert!((taper::db(p) - db).abs() < 1e-3);
            last = p;
            db += 0.25;
        }
        assert_eq!(taper::position(-100.0), 0.0);
        assert_eq!(taper::position(100.0), 1.0);
    }

    #[test]
    fn zero_db_sits_high_on_the_fader() {
        let p = taper::position(0.0);
        assert!(p > 0.7 && p < 0.85);
    }

    #[test]
    fn knob_text_is_short() {
        assert_eq!(super::short_db(-60.0), "-∞");
        assert_eq!(super::short_db(0.01), "0.0");
        assert_eq!(super::short_db(-6.04), "-6.0");
        assert_eq!(super::short_db(3.0), "+3.0");
    }
}
