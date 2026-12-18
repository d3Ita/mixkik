//! Chaîne d'effets du micro : gain → noise gate → égaliseur → compresseur → limiteur.

use crate::compressor::{Compressor, CompressorParams};
use crate::eq::{Eq3, Eq3Params};
use crate::gate::{GateParams, NoiseGate};
use crate::limiter::{Limiter, LimiterParams};
use crate::util::SmoothedGain;
use crate::util::db_to_gain;

/// Tous les réglages de la chaîne micro. `Copy` : on peut l'envoyer au thread
/// audio par une file sans allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct MicChainParams {
    /// Gain d'entrée en dB, appliqué avant les effets.
    pub input_gain_db: f32,
    pub gate_enabled: bool,
    pub gate: GateParams,
    pub eq_enabled: bool,
    pub eq: Eq3Params,
    pub compressor_enabled: bool,
    pub compressor: CompressorParams,
    pub limiter_enabled: bool,
    pub limiter: LimiterParams,
}

impl Default for MicChainParams {
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            gate_enabled: true,
            gate: GateParams::default(),
            eq_enabled: true,
            eq: Eq3Params::default(),
            compressor_enabled: true,
            compressor: CompressorParams::default(),
            limiter_enabled: true,
            limiter: LimiterParams::default(),
        }
    }
}

/// La chaîne d'effets, prête à traiter des blocs mono.
#[derive(Clone, Debug)]
pub struct MicChain {
    params: MicChainParams,
    input_gain: SmoothedGain,
    gate: NoiseGate,
    eq: Eq3,
    compressor: Compressor,
    limiter: Limiter,
}

impl MicChain {
    #[must_use]
    pub fn new(params: &MicChainParams, sample_rate: f32) -> Self {
        Self {
            params: *params,
            input_gain: SmoothedGain::new(db_to_gain(params.input_gain_db), sample_rate, 10.0),
            gate: NoiseGate::new(&params.gate, sample_rate),
            eq: Eq3::new(&params.eq, sample_rate),
            compressor: Compressor::new(&params.compressor, sample_rate),
            limiter: Limiter::new(&params.limiter, sample_rate),
        }
    }

    /// Applique de nouveaux réglages. Sans allocation : appelable depuis le thread audio.
    pub fn set_params(&mut self, p: &MicChainParams) {
        self.params = *p;
        self.input_gain.set_target(db_to_gain(p.input_gain_db));
        self.gate.set_params(&p.gate);
        self.eq.set_params(&p.eq);
        self.compressor.set_params(&p.compressor);
        self.limiter.set_params(&p.limiter);
    }

    /// Vrai si le noise gate est ouvert (ou désactivé).
    #[must_use]
    pub fn gate_open(&self) -> bool {
        !self.params.gate_enabled || self.gate.is_open()
    }

    /// Réduction de gain du compresseur (dB, ≤ 0).
    #[must_use]
    pub fn compressor_reduction_db(&self) -> f32 {
        if self.params.compressor_enabled {
            self.compressor.reduction_db()
        } else {
            0.0
        }
    }

    /// Traite un bloc mono sur place.
    pub fn process(&mut self, buf: &mut [f32]) {
        if self.input_gain.is_settled() {
            let g = self.input_gain.current();
            if g != 1.0 {
                buf.iter_mut().for_each(|x| *x *= g);
            }
        } else {
            buf.iter_mut()
                .for_each(|x| *x *= self.input_gain.next_gain());
        }
        if self.params.gate_enabled {
            self.gate.process(buf);
        }
        if self.params.eq_enabled {
            self.eq.process(buf);
        }
        if self.params.compressor_enabled {
            self.compressor.process(buf);
        }
        if self.params.limiter_enabled {
            self.limiter.process(buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{peak, sine};

    const SR: f32 = 48_000.0;

    #[test]
    fn bypassed_chain_is_transparent() {
        let p = MicChainParams {
            gate_enabled: false,
            eq_enabled: false,
            compressor_enabled: false,
            limiter_enabled: false,
            ..MicChainParams::default()
        };
        let mut chain = MicChain::new(&p, SR);
        let input = sine(500.0, SR, 0.7, 4_800);
        let mut buf = input.clone();
        chain.process(&mut buf);
        assert_eq!(buf, input);
    }

    #[test]
    fn default_chain_never_clips_and_silences_noise() {
        let mut chain = MicChain::new(&MicChainParams::default(), SR);
        let mut loud = sine(300.0, SR, 3.0, 48_000);
        chain.process(&mut loud);
        assert!(peak(&loud) <= db_to_gain(-1.0) + 1e-6);

        let mut noise = sine(300.0, SR, db_to_gain(-70.0), 96_000);
        chain.process(&mut noise);
        assert!(peak(&noise[48_000..]) < db_to_gain(-100.0));
    }

    #[test]
    fn params_update_live() {
        let mut chain = MicChain::new(&MicChainParams::default(), SR);
        let p = MicChainParams {
            input_gain_db: -6.0,
            ..MicChainParams::default()
        };
        chain.set_params(&p);
        let mut buf = sine(300.0, SR, 0.1, 4_800);
        chain.process(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite()));
    }
}
