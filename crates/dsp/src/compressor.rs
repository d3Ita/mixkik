//! Compresseur : rapproche les passages forts et faibles de la voix.

use crate::util::{db_to_gain, gain_to_db, time_coeff};

/// Réglages du compresseur.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct CompressorParams {
    /// Seuil en dBFS au-delà duquel le compresseur agit.
    pub threshold_db: f32,
    /// Taux de compression (4 = 4 dB au-dessus du seuil n'en donnent plus qu'un).
    pub ratio: f32,
    /// Largeur du coude en dB (transition douce autour du seuil).
    pub knee_db: f32,
    /// Temps d'attaque en ms.
    pub attack_ms: f32,
    /// Temps de relâchement en ms.
    pub release_ms: f32,
    /// Gain de rattrapage en dB, ajouté après compression.
    pub makeup_db: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            threshold_db: -20.0,
            ratio: 3.0,
            knee_db: 6.0,
            attack_ms: 5.0,
            release_ms: 100.0,
            makeup_db: 4.0,
        }
    }
}

/// Compresseur feed-forward, détection par crête, calcul dans le domaine log.
#[derive(Clone, Debug)]
pub struct Compressor {
    sample_rate: f32,
    threshold_db: f32,
    slope: f32,
    knee_db: f32,
    makeup_db: f32,
    attack_coeff: f32,
    release_coeff: f32,
    /// Réduction de gain lissée, en dB (≤ 0).
    reduction_db: f32,
}

impl Compressor {
    #[must_use]
    pub fn new(params: &CompressorParams, sample_rate: f32) -> Self {
        let mut c = Self {
            sample_rate,
            threshold_db: 0.0,
            slope: 0.0,
            knee_db: 0.0,
            makeup_db: 0.0,
            attack_coeff: 0.0,
            release_coeff: 0.0,
            reduction_db: 0.0,
        };
        c.set_params(params);
        c
    }

    pub fn set_params(&mut self, p: &CompressorParams) {
        self.threshold_db = p.threshold_db;
        self.slope = 1.0 / p.ratio.max(1.0) - 1.0;
        self.knee_db = p.knee_db.max(0.0);
        self.makeup_db = p.makeup_db;
        self.attack_coeff = time_coeff(p.attack_ms, self.sample_rate);
        self.release_coeff = time_coeff(p.release_ms, self.sample_rate);
    }

    /// Réduction de gain actuelle en dB (≤ 0), pour l'afficher dans l'interface.
    #[inline]
    #[must_use]
    pub fn reduction_db(&self) -> f32 {
        self.reduction_db
    }

    /// Courbe statique : réduction de gain (dB, ≤ 0) pour un niveau d'entrée donné.
    #[inline]
    #[must_use]
    pub fn static_reduction_db(&self, input_db: f32) -> f32 {
        let over = input_db - self.threshold_db;
        if 2.0 * over <= -self.knee_db {
            0.0
        } else if 2.0 * over.abs() < self.knee_db {
            let x = over + self.knee_db * 0.5;
            self.slope * x * x / (2.0 * self.knee_db)
        } else {
            self.slope * over
        }
    }

    /// Traite un bloc mono sur place.
    pub fn process(&mut self, buf: &mut [f32]) {
        for x in buf.iter_mut() {
            let target = self.static_reduction_db(gain_to_db(x.abs()));
            // Plus de réduction → attaque ; moins de réduction → relâchement.
            let coeff = if target < self.reduction_db {
                self.attack_coeff
            } else {
                self.release_coeff
            };
            self.reduction_db = target + (self.reduction_db - target) * coeff;
            *x *= db_to_gain(self.reduction_db + self.makeup_db);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{peak, sine};

    const SR: f32 = 48_000.0;

    fn hard_knee(ratio: f32) -> CompressorParams {
        CompressorParams {
            threshold_db: -18.0,
            ratio,
            knee_db: 0.0,
            attack_ms: 1.0,
            release_ms: 50.0,
            makeup_db: 0.0,
        }
    }

    #[test]
    fn static_curve() {
        let c = Compressor::new(&hard_knee(4.0), SR);
        assert_eq!(c.static_reduction_db(-30.0), 0.0);
        assert_eq!(c.static_reduction_db(-18.0), 0.0);
        // 12 dB au-dessus du seuil à 4:1 → 3 dB restants, donc -9 dB de réduction.
        assert!((c.static_reduction_db(-6.0) + 9.0).abs() < 1e-4);
    }

    #[test]
    fn soft_knee_is_continuous() {
        let c = Compressor::new(&CompressorParams::default(), SR);
        let mut prev = c.static_reduction_db(-40.0);
        let mut db = -40.0;
        while db < 0.0 {
            db += 0.01;
            let r = c.static_reduction_db(db);
            assert!(r <= prev + 1e-6, "la courbe doit être monotone");
            assert!((r - prev).abs() < 0.02, "saut dans la courbe à {db} dB");
            prev = r;
        }
    }

    #[test]
    fn loud_signal_is_reduced() {
        let mut c = Compressor::new(&hard_knee(4.0), SR);
        let mut buf = sine(1_000.0, SR, db_to_gain(-6.0), 48_000);
        c.process(&mut buf);
        let out_db = gain_to_db(peak(&buf[24_000..]));
        // Attendu ≈ -15 dB (−6 − 9) ; la détection crête/sinus laisse une petite marge.
        assert!((out_db + 15.0).abs() < 1.0, "sortie {out_db} dB");
    }

    #[test]
    fn quiet_signal_untouched_and_makeup_applied() {
        let p = CompressorParams {
            makeup_db: 6.0,
            ..hard_knee(4.0)
        };
        let mut c = Compressor::new(&p, SR);
        let mut buf = sine(1_000.0, SR, db_to_gain(-40.0), 4_800);
        c.process(&mut buf);
        let out_db = gain_to_db(peak(&buf));
        assert!((out_db + 34.0).abs() < 0.1, "sortie {out_db} dB");
        assert_eq!(c.reduction_db(), 0.0);
    }
}
