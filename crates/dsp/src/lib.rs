//! Traitements audio temps réel de mixkik.
//!
//! Règle d'or de cette crate : les méthodes `process`/`next` n'allouent jamais
//! de mémoire, ne prennent aucun verrou et ne font aucun appel système. Elles
//! peuvent donc être appelées depuis le thread audio sans risque de craquement.
//!
//! Toute la mémoire est réservée à la construction (`new`).

#![forbid(unsafe_code)]

pub mod chain;
pub mod compressor;
pub mod drift;
pub mod eq;
pub mod gate;
pub mod limiter;
pub mod resampler;
pub mod util;

pub use chain::{MicChain, MicChainParams};
pub use compressor::{Compressor, CompressorParams};
pub use drift::DriftController;
pub use eq::{Biquad, BiquadCoeffs, Eq3, Eq3Params};
pub use gate::{GateParams, NoiseGate};
pub use limiter::{Limiter, LimiterParams};
pub use resampler::{AdaptiveResampler, Frame};
pub use util::{SmoothedGain, db_to_gain, gain_to_db, peak};

#[cfg(test)]
pub(crate) mod test_util {
    /// Sinus de test à l'amplitude `amp`, `len` échantillons.
    pub fn sine(freq: f32, sample_rate: f32, amp: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|n| amp * (std::f32::consts::TAU * freq * n as f32 / sample_rate).sin())
            .collect()
    }

    /// Valeur crête d'un bloc.
    pub fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0, |m, x| m.max(x.abs()))
    }
}
