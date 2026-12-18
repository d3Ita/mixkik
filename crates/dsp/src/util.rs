//! Petits outils partagés : conversions dB, lissage de paramètres, crête.

/// Niveau plancher, utilisé pour représenter le silence en dB.
pub const MIN_DB: f32 = -120.0;

/// Convertit des décibels en gain linéaire (0 dB → 1.0, -6 dB → ~0.5).
#[inline]
#[must_use]
pub fn db_to_gain(db: f32) -> f32 {
    if db <= MIN_DB {
        0.0
    } else {
        10f32.powf(db * 0.05)
    }
}

/// Convertit un gain linéaire en décibels. Le silence vaut [`MIN_DB`].
#[inline]
#[must_use]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1e-6 {
        MIN_DB
    } else {
        20.0 * gain.log10()
    }
}

/// Coefficient d'un lissage exponentiel du premier ordre : la valeur parcourt
/// ~63 % de l'écart en `time_ms` millisecondes. 0 ms donne un suivi immédiat.
#[inline]
#[must_use]
pub fn time_coeff(time_ms: f32, sample_rate: f32) -> f32 {
    if time_ms <= 0.0 || sample_rate <= 0.0 {
        0.0
    } else {
        (-1.0 / (time_ms * 0.001 * sample_rate)).exp()
    }
}

/// Ramène à zéro les valeurs minuscules pour éviter les nombres dénormalisés,
/// très lents sur x86.
#[inline]
#[must_use]
pub fn flush_denormal(x: f64) -> f64 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// Valeur crête (absolue) d'un bloc d'échantillons.
#[inline]
#[must_use]
pub fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// Gain lissé : quand on bouge un fader, le gain glisse vers sa cible en
/// quelques millisecondes au lieu de sauter (ce qui ferait un « clic »).
#[derive(Clone, Debug)]
pub struct SmoothedGain {
    current: f32,
    target: f32,
    coeff: f32,
}

impl SmoothedGain {
    /// Crée un gain lissé à la valeur `initial`, avec un temps de glissement `time_ms`.
    #[must_use]
    pub fn new(initial: f32, sample_rate: f32, time_ms: f32) -> Self {
        Self {
            current: initial,
            target: initial,
            coeff: time_coeff(time_ms, sample_rate),
        }
    }

    /// Change la valeur visée.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Valeur visée.
    #[inline]
    #[must_use]
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Avance d'un échantillon et renvoie le gain courant.
    #[inline]
    pub fn next_gain(&mut self) -> f32 {
        let diff = self.current - self.target;
        let next = self.target + diff * self.coeff;
        // En f32, l'approche exponentielle peut « caler » juste avant la cible :
        // on s'y colle dès que l'écart devient inaudible ou ne diminue plus.
        if diff.abs() < 1e-5 || next == self.current {
            self.current = self.target;
        } else {
            self.current = next;
        }
        self.current
    }

    /// Vrai si le gain a atteint sa cible (on peut alors sauter le lissage).
    #[inline]
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.current == self.target
    }

    /// Gain courant.
    #[inline]
    #[must_use]
    pub fn current(&self) -> f32 {
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_roundtrip() {
        for db in [-60.0f32, -20.0, -6.0, 0.0, 6.0, 12.0] {
            let back = gain_to_db(db_to_gain(db));
            assert!((back - db).abs() < 1e-3, "{db} → {back}");
        }
        assert!((db_to_gain(-6.0206) - 0.5).abs() < 1e-4);
        assert_eq!(db_to_gain(MIN_DB), 0.0);
        assert_eq!(gain_to_db(0.0), MIN_DB);
    }

    #[test]
    fn smoothed_gain_reaches_target_without_jump() {
        let mut g = SmoothedGain::new(0.0, 48_000.0, 5.0);
        g.set_target(1.0);
        let first = g.next_gain();
        assert!(
            first > 0.0 && first < 0.05,
            "premier pas trop grand : {first}"
        );
        let mut last = first;
        for _ in 0..48_000 {
            let v = g.next_gain();
            assert!(v >= last, "le gain doit monter sans osciller");
            last = v;
        }
        assert!(g.is_settled());
        assert_eq!(g.current(), 1.0);
    }

    #[test]
    fn time_coeff_edge_cases() {
        assert_eq!(time_coeff(0.0, 48_000.0), 0.0);
        let c = time_coeff(10.0, 48_000.0);
        assert!(c > 0.99 && c < 1.0);
    }
}
