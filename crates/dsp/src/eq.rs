//! Égaliseur 3 bandes (graves, médiums, aigus) à base de filtres biquad.
//!
//! Formules : « Audio EQ Cookbook » de Robert Bristow-Johnson.

use crate::util::flush_denormal;
use std::f64::consts::PI;

/// Coefficients normalisés d'un filtre biquad (a0 = 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoeffs {
    /// Filtre neutre (sortie = entrée).
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn normalized(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    fn prepare(sample_rate: f64, freq: f64) -> (f64, f64) {
        let f = freq.clamp(10.0, sample_rate * 0.49);
        let w0 = 2.0 * PI * f / sample_rate;
        (w0.cos(), w0.sin())
    }

    /// Cloche (peaking) centrée sur `freq`.
    #[must_use]
    pub fn peaking(sample_rate: f64, freq: f64, q: f64, gain_db: f64) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let (cos, sin) = Self::prepare(sample_rate, freq);
        let alpha = sin / (2.0 * q.max(0.05));
        Self::normalized(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    /// Plateau grave (low shelf), pente S = 1.
    #[must_use]
    pub fn low_shelf(sample_rate: f64, freq: f64, gain_db: f64) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let (cos, sin) = Self::prepare(sample_rate, freq);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * sin / 2.0 * std::f64::consts::SQRT_2;
        Self::normalized(
            a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha),
            (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha,
        )
    }

    /// Plateau aigu (high shelf), pente S = 1.
    #[must_use]
    pub fn high_shelf(sample_rate: f64, freq: f64, gain_db: f64) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let (cos, sin) = Self::prepare(sample_rate, freq);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * sin / 2.0 * std::f64::consts::SQRT_2;
        Self::normalized(
            a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha),
            (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha,
        )
    }

    /// Gain (en dB) du filtre à la fréquence `freq` : sert aux tests et à
    /// dessiner la courbe dans l'interface.
    #[must_use]
    pub fn magnitude_db(&self, sample_rate: f64, freq: f64) -> f64 {
        let w = 2.0 * PI * freq / sample_rate;
        let (c1, s1) = (w.cos(), w.sin());
        let (c2, s2) = ((2.0 * w).cos(), (2.0 * w).sin());
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let num = num_re * num_re + num_im * num_im;
        let den = den_re * den_re + den_im * den_im;
        10.0 * (num / den).log10()
    }
}

/// Filtre biquad, forme directe transposée II (calcul en f64 pour la précision
/// dans les graves).
#[derive(Clone, Debug)]
pub struct Biquad {
    c: BiquadCoeffs,
    z1: f64,
    z2: f64,
}

impl Biquad {
    #[must_use]
    pub fn new(c: BiquadCoeffs) -> Self {
        Self {
            c,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Change les coefficients en gardant l'état (pas de clic).
    pub fn set_coeffs(&mut self, c: BiquadCoeffs) {
        self.c = c;
    }

    #[inline]
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.c == BiquadCoeffs::IDENTITY
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let c = &self.c;
        let y = c.b0 * x + self.z1;
        self.z1 = flush_denormal(c.b1 * x - c.a1 * y + self.z2);
        self.z2 = flush_denormal(c.b2 * x - c.a2 * y);
        y as f32
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for x in buf.iter_mut() {
            *x = self.process_sample(*x);
        }
    }
}

/// Réglages de l'égaliseur 3 bandes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Eq3Params {
    pub low_gain_db: f32,
    pub low_freq: f32,
    pub mid_gain_db: f32,
    pub mid_freq: f32,
    pub mid_q: f32,
    pub high_gain_db: f32,
    pub high_freq: f32,
}

impl Default for Eq3Params {
    fn default() -> Self {
        Self {
            low_gain_db: 0.0,
            low_freq: 120.0,
            mid_gain_db: 0.0,
            mid_freq: 1_000.0,
            mid_q: 0.8,
            high_gain_db: 0.0,
            high_freq: 8_000.0,
        }
    }
}

/// Égaliseur 3 bandes : plateau grave, cloche médium, plateau aigu.
#[derive(Clone, Debug)]
pub struct Eq3 {
    sample_rate: f64,
    params: Eq3Params,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
}

impl Eq3 {
    #[must_use]
    pub fn new(params: &Eq3Params, sample_rate: f32) -> Self {
        let mut eq = Self {
            sample_rate: f64::from(sample_rate),
            params: *params,
            low: Biquad::new(BiquadCoeffs::IDENTITY),
            mid: Biquad::new(BiquadCoeffs::IDENTITY),
            high: Biquad::new(BiquadCoeffs::IDENTITY),
        };
        eq.update_coeffs();
        eq
    }

    pub fn set_params(&mut self, params: &Eq3Params) {
        if *params != self.params {
            self.params = *params;
            self.update_coeffs();
        }
    }

    fn update_coeffs(&mut self) {
        let p = &self.params;
        let sr = self.sample_rate;
        self.low.set_coeffs(BiquadCoeffs::low_shelf(
            sr,
            f64::from(p.low_freq),
            f64::from(p.low_gain_db),
        ));
        self.mid.set_coeffs(BiquadCoeffs::peaking(
            sr,
            f64::from(p.mid_freq),
            f64::from(p.mid_q),
            f64::from(p.mid_gain_db),
        ));
        self.high.set_coeffs(BiquadCoeffs::high_shelf(
            sr,
            f64::from(p.high_freq),
            f64::from(p.high_gain_db),
        ));
    }

    /// Réponse totale (dB) à une fréquence, pour la courbe de l'interface.
    #[must_use]
    pub fn magnitude_db(&self, freq: f64) -> f64 {
        [&self.low, &self.mid, &self.high]
            .iter()
            .map(|b| b.c.magnitude_db(self.sample_rate, freq))
            .sum()
    }

    /// Traite un bloc mono sur place. Les bandes à 0 dB sont sautées.
    pub fn process(&mut self, buf: &mut [f32]) {
        for band in [&mut self.low, &mut self.mid, &mut self.high] {
            if !band.is_identity() {
                band.process(buf);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{peak, sine};
    use crate::util::gain_to_db;

    const SR: f64 = 48_000.0;

    #[test]
    fn flat_eq_is_transparent() {
        let mut eq = Eq3::new(&Eq3Params::default(), SR as f32);
        let input = sine(440.0, SR as f32, 0.5, 4_800);
        let mut buf = input.clone();
        eq.process(&mut buf);
        assert_eq!(buf, input);
    }

    #[test]
    fn peaking_hits_gain_at_center() {
        let c = BiquadCoeffs::peaking(SR, 1_000.0, 1.0, 6.0);
        assert!((c.magnitude_db(SR, 1_000.0) - 6.0).abs() < 0.01);
        assert!(c.magnitude_db(SR, 50.0).abs() < 0.2);
        assert!(c.magnitude_db(SR, 15_000.0).abs() < 0.3);
    }

    #[test]
    fn shelves_affect_the_right_end() {
        let low = BiquadCoeffs::low_shelf(SR, 120.0, -6.0);
        assert!((low.magnitude_db(SR, 20.0) + 6.0).abs() < 0.2);
        assert!(
            (low.magnitude_db(SR, 120.0) + 3.0).abs() < 0.2,
            "mi-gain à la fréquence de coupure"
        );
        assert!(low.magnitude_db(SR, 5_000.0).abs() < 0.05);

        let high = BiquadCoeffs::high_shelf(SR, 8_000.0, 4.0);
        assert!((high.magnitude_db(SR, 20_000.0) - 4.0).abs() < 0.3);
        assert!(high.magnitude_db(SR, 200.0).abs() < 0.05);
    }

    #[test]
    fn measured_sine_matches_theory() {
        let params = Eq3Params {
            mid_gain_db: -9.0,
            ..Eq3Params::default()
        };
        let mut eq = Eq3::new(&params, SR as f32);
        let mut buf = sine(1_000.0, SR as f32, 0.5, 48_000);
        eq.process(&mut buf);
        let measured = gain_to_db(peak(&buf[24_000..]) / 0.5);
        let expected = eq.magnitude_db(1_000.0) as f32;
        assert!(
            (measured - expected).abs() < 0.05,
            "{measured} ≠ {expected}"
        );
        assert!((expected + 9.0).abs() < 0.01);
    }

    #[test]
    fn stays_stable_with_extreme_settings() {
        let params = Eq3Params {
            low_gain_db: 15.0,
            low_freq: 20.0,
            mid_gain_db: -15.0,
            mid_q: 10.0,
            high_gain_db: 15.0,
            high_freq: 20_000.0,
            ..Eq3Params::default()
        };
        let mut eq = Eq3::new(&params, SR as f32);
        let mut buf = sine(50.0, SR as f32, 0.5, 96_000);
        eq.process(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite()));
        assert!(peak(&buf) < 4.0);
    }
}
