//! Régulation du remplissage d'un tampon entre deux horloges.
//!
//! Le thread de sortie mesure combien de trames attendent dans la file venant
//! d'une entrée. S'il y en a trop, on lit un tout petit peu plus vite
//! (rapport > 1) ; s'il n'y en a pas assez, un tout petit peu plus lentement.
//! C'est un régulateur PI réglé pour être très doux (constante de temps de
//! quelques secondes), donc inaudible.

/// Écart maximal toléré entre deux horloges (0,5 %).
const MAX_DEVIATION: f64 = 0.005;
/// Gain proportionnel (par seconde).
const KP: f64 = 0.2;
/// Gain intégral (par seconde²). KP² = 4·KI : amortissement critique.
const KI: f64 = 0.01;
/// Constante de temps du filtre de mesure, en secondes.
const FILTER_SECONDS: f64 = 0.5;

/// Régulateur PI qui calcule le rapport de rééchantillonnage.
#[derive(Clone, Debug)]
pub struct DriftController {
    sample_rate: f64,
    target_frames: f64,
    filtered: f64,
    integral: f64,
    ratio: f64,
}

impl DriftController {
    /// `target_frames` : nombre de trames qu'on veut garder en réserve dans la file.
    #[must_use]
    pub fn new(target_frames: usize, sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate),
            target_frames: target_frames as f64,
            filtered: target_frames as f64,
            integral: 0.0,
            ratio: 1.0,
        }
    }

    /// Réserve visée, en trames.
    #[must_use]
    pub fn target_frames(&self) -> usize {
        self.target_frames as usize
    }

    /// Repart de zéro (après une coupure), en gardant la correction apprise.
    pub fn reset(&mut self) {
        self.filtered = self.target_frames;
    }

    /// Rapport actuel.
    #[must_use]
    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    /// À appeler à chaque bloc de sortie : `fill_frames` est le remplissage
    /// mesuré, `block_frames` la taille du bloc qui va être produit.
    /// Renvoie le rapport à donner au rééchantillonneur.
    pub fn update(&mut self, fill_frames: usize, block_frames: usize) -> f64 {
        let dt = block_frames as f64 / self.sample_rate;
        let alpha = (dt / FILTER_SECONDS).min(1.0);
        self.filtered += alpha * (fill_frames as f64 - self.filtered);

        let error_seconds = (self.filtered - self.target_frames) / self.sample_rate;
        self.integral += error_seconds * dt;
        // Anti-emballement : l'intégrale seule ne dépasse jamais l'écart maximal.
        let limit = MAX_DEVIATION / KI;
        self.integral = self.integral.clamp(-limit, limit);

        let deviation =
            (KP * error_seconds + KI * self.integral).clamp(-MAX_DEVIATION, MAX_DEVIATION);
        self.ratio = 1.0 + deviation;
        self.ratio
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simule une entrée dont l'horloge diffère de `ppm` millionièmes, avec des
    /// paquets de 10 ms des deux côtés, et vérifie que la file reste stable.
    fn simulate(ppm: f64) -> (f64, f64, f64) {
        let sr = 48_000u32;
        let target = 960usize;
        let block = 480usize;
        let mut ctl = DriftController::new(target, sr);
        let mut fill = target as f64;
        let mut min_fill = f64::MAX;
        let in_per_block = block as f64 * (1.0 + ppm * 1e-6);
        let mut produced_frac = 0.0;
        // 10 minutes simulées.
        for step in 0..60_000 {
            produced_frac += in_per_block;
            let whole = produced_frac.floor();
            produced_frac -= whole;
            fill += whole;
            let ratio = ctl.update(fill as usize, block);
            fill -= block as f64 * ratio;
            if step > 3_000 {
                min_fill = min_fill.min(fill);
            }
        }
        (fill, min_fill, ctl.ratio())
    }

    #[test]
    fn compensates_fast_input_clock() {
        let (fill, min_fill, ratio) = simulate(300.0);
        assert!((fill - 960.0).abs() < 600.0, "remplissage final {fill}");
        assert!(min_fill > 100.0, "la file a failli se vider : {min_fill}");
        assert!((ratio - 1.0003).abs() < 1e-4, "rapport {ratio}");
    }

    #[test]
    fn compensates_slow_input_clock() {
        let (fill, min_fill, ratio) = simulate(-800.0);
        assert!((fill - 960.0).abs() < 600.0, "remplissage final {fill}");
        assert!(min_fill > 100.0, "la file a failli se vider : {min_fill}");
        assert!((ratio - 0.9992).abs() < 1e-4, "rapport {ratio}");
    }

    #[test]
    fn ratio_is_bounded() {
        let mut ctl = DriftController::new(960, 48_000);
        for _ in 0..100_000 {
            ctl.update(48_000, 480);
        }
        assert!(ctl.ratio() <= 1.0 + MAX_DEVIATION + 1e-12);
        for _ in 0..200_000 {
            ctl.update(0, 480);
        }
        assert!(ctl.ratio() >= 1.0 - MAX_DEVIATION - 1e-12);
    }
}
