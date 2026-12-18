//! Widgets dessinés à la main : fader de console, vumètre stéréo, mini-fader
//! d'envoi, boutons-pastilles.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, Ui, Vec2, pos2,
    vec2,
};

use crate::meter::{FLOOR_DB, MeterState, fraction};
use crate::theme;

/// Courbe du fader : plus de précision autour de 0 dB, comme sur une console.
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

/// Fader vertical de console avec graduations. Glisser pour régler (Maj :
/// réglage fin), molette : ±0,5 dB, double-clic : 0 dB.
pub fn fader(ui: &mut Ui, db: &mut f32, height: f32, accent: Color32, max_db: f32) -> Response {
    let size = vec2(46.0, height);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let top = rect.top() + 9.0;
    let bottom = rect.bottom() - 9.0;
    let span = bottom - top;

    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -response.drag_delta().y / span * if fine { 0.2 } else { 1.0 };
        *db = taper::db(taper::position(*db) + delta).min(max_db);
        response.mark_changed();
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            *db = (*db + 0.5 * scroll.signum()).clamp(taper::MIN_DB, max_db);
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            response.mark_changed();
        }
    }
    if response.double_clicked() {
        *db = 0.0f32.min(max_db);
        response.mark_changed();
    }

    let painter = ui.painter_at(rect.expand(2.0));
    let y_of = |d: f32| bottom - taper::position(d) * span;
    let track_x = rect.right() - 12.0;

    // Graduations.
    for (d, label) in [
        (12.0, "+12"),
        (6.0, "+6"),
        (0.0, "0"),
        (-5.0, "-5"),
        (-10.0, "-10"),
        (-20.0, "-20"),
        (-30.0, "-30"),
        (-40.0, "-40"),
        (-60.0, "-∞"),
    ] {
        let y = y_of(d);
        let color = if d == 0.0 {
            theme::TEXT_DIM
        } else {
            theme::TEXT_FAINT
        };
        painter.hline(track_x - 9.0..=track_x - 5.0, y, Stroke::new(1.0, color));
        painter.text(
            pos2(track_x - 11.0, y),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(9.0),
            color,
        );
    }

    // Rail, et partie active sous le bouton.
    let rail = Rect::from_x_y_ranges(track_x - 2.0..=track_x + 2.0, top..=bottom);
    painter.rect_filled(rail, 2.0, theme::TRACK);
    let knob_y = y_of(*db);
    let active = Rect::from_x_y_ranges(track_x - 2.0..=track_x + 2.0, knob_y..=bottom);
    painter.rect_filled(active, 2.0, accent.gamma_multiply(0.55));

    // Bouton du fader.
    let knob = Rect::from_center_size(pos2(track_x, knob_y), vec2(22.0, 13.0));
    let fill = if response.dragged() || response.hovered() {
        Color32::from_rgb(0xd8, 0xdc, 0xe3)
    } else {
        Color32::from_rgb(0xb4, 0xba, 0xc4)
    };
    painter.rect_filled(
        knob.translate(vec2(0.0, 1.5)),
        3.0,
        Color32::from_black_alpha(120),
    );
    painter.rect_filled(knob, 3.0, fill);
    painter.hline(knob.x_range().shrink(3.0), knob_y, Stroke::new(1.5, accent));
    response.on_hover_text("Glisser (Maj : précis) · molette · double-clic : 0 dB")
}

/// Vumètre stéréo (deux barres) avec repères de crête.
pub fn stereo_meter(ui: &mut Ui, meters: &[MeterState; 2], height: f32, muted: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(15.0, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let inner = Rect::from_x_y_ranges(rect.x_range(), rect.top() + 9.0..=rect.bottom() - 9.0);
    for (k, meter) in meters.iter().enumerate() {
        let x0 = inner.left() + k as f32 * 8.0;
        let bar = Rect::from_x_y_ranges(x0..=x0 + 6.0, inner.y_range());
        painter.rect_filled(bar, 1.5, theme::TRACK);
        let level = fraction(meter.level_db());
        for (lo, hi, color) in [
            (FLOOR_DB, -18.0, theme::GREEN),
            (-18.0, -6.0, theme::YELLOW),
            (-6.0, 0.0, theme::RED),
        ] {
            let (a, b) = (fraction(lo), fraction(hi).min(level));
            if b <= a {
                continue;
            }
            let color = if muted {
                color.gamma_multiply(0.3)
            } else {
                color
            };
            let segment = Rect::from_x_y_ranges(
                bar.x_range(),
                bar.bottom() - b * bar.height()..=bar.bottom() - a * bar.height(),
            );
            painter.rect_filled(segment, 1.0, color);
        }
        if meter.hold_db() > FLOOR_DB {
            let y = bar.bottom() - fraction(meter.hold_db()) * bar.height();
            painter.hline(bar.x_range(), y, Stroke::new(1.5, Color32::WHITE));
        }
    }
}

/// Mini-fader horizontal pour un envoi. Renvoie la réponse (modifiée si le
/// niveau a changé).
pub fn send_fader(
    ui: &mut Ui,
    db: &mut f32,
    width: f32,
    accent: Color32,
    enabled: bool,
    max_db: f32,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 16.0), Sense::click_and_drag());
    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = response.drag_delta().x / width * if fine { 0.2 } else { 1.0 };
        *db = taper::db(taper::position(*db) + delta).min(max_db);
        response.mark_changed();
    }
    if response.double_clicked() {
        *db = 0.0f32.min(max_db);
        response.mark_changed();
    }
    let painter = ui.painter_at(rect);
    let track = Rect::from_x_y_ranges(
        rect.x_range(),
        rect.center().y - 3.0..=rect.center().y + 3.0,
    );
    painter.rect_filled(track, 3.0, theme::TRACK);
    let x = rect.left() + taper::position(*db) * width;
    let color = if enabled { accent } else { theme::TEXT_FAINT };
    let filled = Rect::from_x_y_ranges(rect.left()..=x, track.y_range());
    painter.rect_filled(filled, 3.0, color.gamma_multiply(0.8));
    let zero = rect.left() + taper::position(0.0) * width;
    painter.vline(
        zero,
        track.y_range().expand(2.0),
        Stroke::new(1.0, theme::TEXT_FAINT),
    );
    painter.circle_filled(
        pos2(x, rect.center().y),
        5.0,
        Color32::from_rgb(0xc8, 0xcd, 0xd5),
    );
    response
}

/// Bouton-pastille à deux états.
pub fn pill(ui: &mut Ui, text: &str, on: bool, color: Color32, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    let painter = ui.painter_at(rect);
    let fill = if on {
        color
    } else if response.hovered() {
        Color32::from_rgb(0x34, 0x3a, 0x46)
    } else {
        Color32::from_rgb(0x2a, 0x2f, 0x39)
    };
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    let text_color = if on { Color32::BLACK } else { theme::TEXT_DIM };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.5),
        text_color,
    );
    response
}

/// Petit voyant rond.
pub fn led(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// Bandeau de couleur en haut d'une tranche.
pub fn color_band(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, color);
}

/// Barre horizontale de réduction de gain (compresseur), 0 à -20 dB.
pub fn reduction_bar(ui: &mut Ui, reduction_db: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, theme::TRACK);
    let amount = (-reduction_db / 20.0).clamp(0.0, 1.0);
    let filled =
        Rect::from_x_y_ranges(rect.right() - amount * width..=rect.right(), rect.y_range());
    painter.rect_filled(filled, 2.0, theme::ORANGE);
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

/// Encadré d'une tranche du mixeur.
pub fn strip_frame<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::STRIP)
        .stroke(Stroke::new(1.0, theme::STRIP_BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.set_width(width - 18.0);
            ui.vertical_centered(add).inner
        })
        .inner
}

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
}
