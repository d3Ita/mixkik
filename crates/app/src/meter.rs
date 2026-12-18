//! Comportement visuel des vumètres (côté interface uniquement).

use std::time::Instant;

use mixkik_dsp::gain_to_db;

/// Bas de l'échelle des vumètres.
pub const FLOOR_DB: f32 = -60.0;
/// Vitesse de descente de la barre.
const FALL_DB_PER_SEC: f32 = 24.0;
/// Durée d'affichage du repère de crête.
const HOLD_SECS: f32 = 1.5;

/// Un vumètre : barre qui retombe doucement + repère de crête.
#[derive(Clone, Debug)]
pub struct MeterState {
    level_db: f32,
    hold_db: f32,
    hold_since: Instant,
    last: Instant,
}

impl Default for MeterState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            level_db: FLOOR_DB,
            hold_db: FLOOR_DB,
            hold_since: now,
            last: now,
        }
    }
}

impl MeterState {
    /// Intègre une nouvelle crête linéaire mesurée par le moteur.
    pub fn update(&mut self, peak: f32, now: Instant) {
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        let db = gain_to_db(peak).max(FLOOR_DB);
        self.level_db = db.max(self.level_db - FALL_DB_PER_SEC * dt).max(FLOOR_DB);
        if db >= self.hold_db || now.duration_since(self.hold_since).as_secs_f32() > HOLD_SECS {
            self.hold_db = db;
            self.hold_since = now;
        }
    }

    #[must_use]
    pub fn level_db(&self) -> f32 {
        self.level_db
    }

    #[must_use]
    pub fn hold_db(&self) -> f32 {
        self.hold_db
    }
}

/// Position (0 → 1) d'un niveau en dB sur l'échelle du vumètre.
#[must_use]
pub fn fraction(db: f32) -> f32 {
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rises_instantly_and_falls_slowly() {
        let t0 = Instant::now();
        let mut m = MeterState::default();
        m.update(1.0, t0);
        assert!(m.level_db().abs() < 1e-3);
        m.update(0.0, t0 + Duration::from_millis(500));
        assert!((m.level_db() + 12.0).abs() < 0.1);
        assert!(m.hold_db().abs() < 1e-3, "le repère de crête reste affiché");
        m.update(0.0, t0 + Duration::from_secs(5));
        assert_eq!(m.level_db(), FLOOR_DB);
        assert_eq!(m.hold_db(), FLOOR_DB);
    }

    #[test]
    fn fraction_scale() {
        assert_eq!(fraction(0.0), 1.0);
        assert_eq!(fraction(-60.0), 0.0);
        assert_eq!(fraction(-90.0), 0.0);
        assert!((fraction(-30.0) - 0.5).abs() < 1e-6);
    }
}
