//! Noise gate : coupe le bruit de fond (clavier, ventilateur) quand on ne parle pas.

use crate::util::{db_to_gain, time_coeff};

/// Réglages du noise gate.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct GateParams {
    /// Seuil d'ouverture, en dBFS. En dessous, le gate se referme.
    pub threshold_db: f32,
    /// Atténuation appliquée quand le gate est fermé (ex. -80 dB ≈ silence).
    pub range_db: f32,
    /// Temps d'ouverture en ms.
    pub attack_ms: f32,
    /// Temps pendant lequel le gate reste ouvert après être passé sous le seuil.
    pub hold_ms: f32,
    /// Temps de fermeture en ms.
    pub release_ms: f32,
}

impl Default for GateParams {
    fn default() -> Self {
        Self {
            threshold_db: -45.0,
            range_db: -80.0,
            attack_ms: 1.0,
            hold_ms: 150.0,
            release_ms: 120.0,
        }
    }
}

/// Écart entre seuil d'ouverture et seuil de fermeture (hystérésis), en dB :
/// évite que le gate « bégaie » quand la voix tourne autour du seuil.
const HYSTERESIS_DB: f32 = 6.0;
/// Temps de retour du détecteur de crête.
const DETECTOR_RELEASE_MS: f32 = 10.0;

/// Noise gate avec hystérésis et maintien (hold).
#[derive(Clone, Debug)]
pub struct NoiseGate {
    sample_rate: f32,
    open_threshold: f32,
    close_threshold: f32,
    closed_gain: f32,
    attack_coeff: f32,
    release_coeff: f32,
    detector_coeff: f32,
    hold_samples: u32,
    hold_counter: u32,
    envelope: f32,
    gain: f32,
    open: bool,
}

impl NoiseGate {
    #[must_use]
    pub fn new(params: &GateParams, sample_rate: f32) -> Self {
        let mut gate = Self {
            sample_rate,
            open_threshold: 0.0,
            close_threshold: 0.0,
            closed_gain: 0.0,
            attack_coeff: 0.0,
            release_coeff: 0.0,
            detector_coeff: time_coeff(DETECTOR_RELEASE_MS, sample_rate),
            hold_samples: 0,
            hold_counter: 0,
            envelope: 0.0,
            gain: 0.0,
            open: false,
        };
        gate.set_params(params);
        gate.gain = gate.closed_gain;
        gate
    }

    /// Applique de nouveaux réglages sans réinitialiser l'état (pas de clic).
    pub fn set_params(&mut self, p: &GateParams) {
        self.open_threshold = db_to_gain(p.threshold_db);
        self.close_threshold = db_to_gain(p.threshold_db - HYSTERESIS_DB);
        self.closed_gain = db_to_gain(p.range_db.min(0.0));
        self.attack_coeff = time_coeff(p.attack_ms, self.sample_rate);
        self.release_coeff = time_coeff(p.release_ms, self.sample_rate);
        self.hold_samples = (p.hold_ms.max(0.0) * 0.001 * self.sample_rate) as u32;
    }

    /// Vrai si le gate laisse passer le son.
    #[inline]
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Traite un bloc mono sur place.
    pub fn process(&mut self, buf: &mut [f32]) {
        for x in buf.iter_mut() {
            let level = x.abs();
            self.envelope = level.max(self.envelope * self.detector_coeff);

            if self.envelope >= self.open_threshold {
                self.open = true;
                self.hold_counter = self.hold_samples;
            } else if self.open && self.envelope < self.close_threshold {
                if self.hold_counter > 0 {
                    self.hold_counter -= 1;
                } else {
                    self.open = false;
                }
            }

            let target = if self.open { 1.0 } else { self.closed_gain };
            let coeff = if target > self.gain {
                self.attack_coeff
            } else {
                self.release_coeff
            };
            self.gain = target + (self.gain - target) * coeff;
            *x *= self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{peak, sine};

    const SR: f32 = 48_000.0;

    #[test]
    fn quiet_noise_is_attenuated() {
        let mut gate = NoiseGate::new(&GateParams::default(), SR);
        // Bruit de fond à -60 dBFS, sous le seuil de -45 dB.
        let mut buf = sine(200.0, SR, db_to_gain(-60.0), 48_000);
        gate.process(&mut buf);
        assert!(!gate.is_open());
        let tail = peak(&buf[24_000..]);
        assert!(tail < db_to_gain(-110.0), "bruit encore audible : {tail}");
    }

    #[test]
    fn voice_passes_through() {
        let mut gate = NoiseGate::new(&GateParams::default(), SR);
        let input = sine(300.0, SR, db_to_gain(-12.0), 48_000);
        let mut buf = input.clone();
        gate.process(&mut buf);
        assert!(gate.is_open());
        // Après l'attaque (1 ms), le signal passe intact.
        for (o, i) in buf[4_800..].iter().zip(&input[4_800..]) {
            assert!((o - i).abs() < 1e-4);
        }
    }

    #[test]
    fn hold_keeps_gate_open_between_words() {
        let params = GateParams {
            hold_ms: 200.0,
            ..GateParams::default()
        };
        let mut gate = NoiseGate::new(&params, SR);
        let mut voice = sine(300.0, SR, db_to_gain(-12.0), 4_800);
        gate.process(&mut voice);
        assert!(gate.is_open());
        // 100 ms de silence : toujours ouvert grâce au hold.
        let mut silence = vec![0.0; 4_800];
        gate.process(&mut silence);
        assert!(gate.is_open());
        // 300 ms de plus : refermé.
        let mut silence = vec![0.0; 14_400];
        gate.process(&mut silence);
        assert!(!gate.is_open());
    }

    #[test]
    fn hysteresis_prevents_chatter() {
        let mut gate = NoiseGate::new(&GateParams::default(), SR);
        let mut loud = sine(300.0, SR, db_to_gain(-30.0), 4_800);
        gate.process(&mut loud);
        assert!(gate.is_open());
        // -48 dB : sous le seuil d'ouverture (-45) mais au-dessus du seuil de fermeture (-51).
        let mut between = sine(300.0, SR, db_to_gain(-48.0), 48_000);
        gate.process(&mut between);
        assert!(
            gate.is_open(),
            "le gate ne doit pas se fermer dans la zone d'hystérésis"
        );
    }
}
