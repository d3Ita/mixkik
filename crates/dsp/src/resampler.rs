//! Rééchantillonnage adaptatif pour compenser la dérive d'horloge.
//!
//! Deux cartes son n'ont jamais exactement la même horloge : à « 48 kHz »,
//! l'une tourne par exemple à 48 002 Hz et l'autre à 47 999 Hz. Sans
//! correction, le tampon entre les deux se vide ou déborde au bout de
//! quelques minutes (craquements). Windows convertit déjà les fréquences
//! nominales (44,1 → 48 kHz) ; il ne reste donc qu'un écart minuscule
//! (< 0,5 %) à rattraper. Une interpolation cubique d'Hermite suffit pour
//! cela, sans allocation et avec un coût fixe et faible par échantillon.

/// Une trame stéréo (gauche, droite).
pub type Frame = [f32; 2];

/// Rééchantillonneur stéréo à rapport variable, interpolation cubique d'Hermite.
#[derive(Clone, Debug)]
pub struct AdaptiveResampler {
    history: [Frame; 4],
    /// Position fractionnaire entre `history[1]` et `history[2]`.
    frac: f64,
    /// Nombre de trames d'entrée consommées par trame de sortie.
    ratio: f64,
}

impl Default for AdaptiveResampler {
    fn default() -> Self {
        Self::new()
    }
}

impl AdaptiveResampler {
    #[must_use]
    pub fn new() -> Self {
        Self {
            history: [[0.0; 2]; 4],
            frac: 0.0,
            ratio: 1.0,
        }
    }

    /// Fixe le rapport entrée/sortie (1.0 = pas de changement ; > 1 consomme
    /// l'entrée plus vite).
    #[inline]
    pub fn set_ratio(&mut self, ratio: f64) {
        self.ratio = ratio;
    }

    #[inline]
    #[must_use]
    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    /// Remet l'historique à zéro (après une coupure).
    pub fn reset(&mut self) {
        *self = Self {
            ratio: self.ratio,
            ..Self::new()
        };
    }

    /// Produit une trame de sortie. `pull` fournit la trame d'entrée suivante
    /// chaque fois que l'interpolation en a besoin (0, 1 ou 2 fois par appel).
    #[inline]
    pub fn next_frame(&mut self, mut pull: impl FnMut() -> Frame) -> Frame {
        while self.frac >= 1.0 {
            self.history[0] = self.history[1];
            self.history[1] = self.history[2];
            self.history[2] = self.history[3];
            self.history[3] = pull();
            self.frac -= 1.0;
        }
        let t = self.frac as f32;
        let h = &self.history;
        let mut out = [0.0; 2];
        for (ch, o) in out.iter_mut().enumerate() {
            let (y0, y1, y2, y3) = (h[0][ch], h[1][ch], h[2][ch], h[3][ch]);
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            *o = ((c3 * t + c2) * t + c1) * t + y1;
        }
        self.frac += self.ratio;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_one_is_a_pure_delay() {
        let mut r = AdaptiveResampler::new();
        let input: Vec<f32> = (0..100).map(|n| n as f32).collect();
        let mut it = input.iter().copied();
        let out: Vec<f32> = (0..96)
            .map(|_| {
                r.next_frame(|| {
                    let v = it.next().unwrap_or(0.0);
                    [v, -v]
                })[0]
            })
            .collect();
        // Délai fixe de 2 trames, valeurs exactes.
        for (n, v) in out.iter().enumerate().skip(3) {
            assert_eq!(*v, (n - 3) as f32);
        }
    }

    #[test]
    fn tracks_a_sine_with_small_ratio_change() {
        let sr = 48_000.0f64;
        let freq = 1_000.0f64;
        let ratio = 1.002;
        let mut r = AdaptiveResampler::new();
        r.set_ratio(ratio);
        let mut n_in = 0u64;
        let mut max_err = 0.0f64;
        for n_out in 0..20_000u64 {
            let y = r.next_frame(|| {
                let v = (std::f64::consts::TAU * freq * n_in as f64 / sr).sin() as f32;
                n_in += 1;
                [v, v]
            })[0];
            if n_out > 10 {
                // Position d'entrée correspondante, avec le délai de 3 trames.
                let pos = n_out as f64 * ratio - 3.0;
                let expected = (std::f64::consts::TAU * freq * pos / sr).sin();
                max_err = max_err.max((f64::from(y) - expected).abs());
            }
        }
        assert!(max_err < 1e-3, "erreur max {max_err}");
    }

    #[test]
    fn consumes_input_at_the_requested_ratio() {
        let mut r = AdaptiveResampler::new();
        r.set_ratio(0.995);
        let mut pulled = 0u64;
        for _ in 0..100_000 {
            r.next_frame(|| {
                pulled += 1;
                [0.0; 2]
            });
        }
        let measured = pulled as f64 / 100_000.0;
        assert!((measured - 0.995).abs() < 1e-4, "{measured}");
    }
}
