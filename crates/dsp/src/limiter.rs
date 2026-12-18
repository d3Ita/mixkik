//! Limiteur : garantit que le signal ne dépasse jamais un plafond (pas de saturation).

use crate::util::{db_to_gain, time_coeff};

/// Réglages du limiteur.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct LimiterParams {
    /// Plafond en dBFS (ex. -1 dB).
    pub ceiling_db: f32,
    /// Temps de relâchement en ms.
    pub release_ms: f32,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self {
            ceiling_db: -1.0,
            release_ms: 60.0,
        }
    }
}

/// Limiteur crête à attaque instantanée : la sortie ne dépasse jamais le plafond.
#[derive(Clone, Debug)]
pub struct Limiter {
    sample_rate: f32,
    ceiling: f32,
    release_coeff: f32,
    envelope: f32,
}

impl Limiter {
    #[must_use]
    pub fn new(params: &LimiterParams, sample_rate: f32) -> Self {
        let mut l = Self {
            sample_rate,
            ceiling: 1.0,
            release_coeff: 0.0,
            envelope: 0.0,
        };
        l.set_params(params);
        l
    }

    pub fn set_params(&mut self, p: &LimiterParams) {
        self.ceiling = db_to_gain(p.ceiling_db.min(0.0));
        self.release_coeff = time_coeff(p.release_ms, self.sample_rate);
    }

    /// Gain actuellement appliqué (1.0 = pas de limitation).
    #[inline]
    #[must_use]
    pub fn gain(&self) -> f32 {
        if self.envelope > self.ceiling {
            self.ceiling / self.envelope
        } else {
            1.0
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for x in buf.iter_mut() {
            let level = x.abs();
            // L'enveloppe est toujours ≥ |x| : la sortie ne peut donc pas dépasser le plafond.
            self.envelope = level.max(self.envelope * self.release_coeff);
            if self.envelope > self.ceiling {
                *x *= self.ceiling / self.envelope;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{peak, sine};

    const SR: f32 = 48_000.0;

    #[test]
    fn never_exceeds_ceiling() {
        let mut l = Limiter::new(&LimiterParams::default(), SR);
        let ceiling = db_to_gain(-1.0);
        let mut buf = sine(100.0, SR, 4.0, 48_000);
        // Ajoute quelques pics isolés.
        buf[1_000] = 10.0;
        buf[30_000] = -25.0;
        l.process(&mut buf);
        assert!(peak(&buf) <= ceiling + 1e-6, "{} > {ceiling}", peak(&buf));
    }

    #[test]
    fn quiet_signal_untouched() {
        let mut l = Limiter::new(&LimiterParams::default(), SR);
        let input = sine(1_000.0, SR, 0.5, 4_800);
        let mut buf = input.clone();
        l.process(&mut buf);
        assert_eq!(buf, input);
        assert_eq!(l.gain(), 1.0);
    }

    #[test]
    fn recovers_after_peak() {
        let mut l = Limiter::new(&LimiterParams::default(), SR);
        let mut spike = vec![2.0; 10];
        l.process(&mut spike);
        assert!(l.gain() < 1.0);
        let mut quiet = sine(1_000.0, SR, 0.3, 48_000);
        l.process(&mut quiet);
        assert_eq!(l.gain(), 1.0);
    }
}
