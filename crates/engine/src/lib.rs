//! Moteur audio de mixkik (Windows uniquement).
//!
//! # Architecture
//!
//! ```text
//!  thread capture « Micro »  ─┐ (effets)          ┌─> thread lecture « Casque »
//!  thread capture « Jeu »    ─┼── files rtrb ─────┤
//!  thread capture « Discord »─┤  (une par couple  └─> thread lecture « Stream » ─> CABLE Input ─> OBS
//!  thread capture « Spotify »─┘   entrée/sortie)
//! ```
//!
//! * Chaque entrée et chaque sortie a son propre thread WASAPI en mode
//!   « event-driven », enregistré auprès du service MMCSS « Pro Audio ».
//! * Les entrées écrivent dans une file sans verrou (`rtrb`) par sortie.
//! * Chaque sortie lit ses files au rythme de sa propre horloge et corrige la
//!   dérive avec un rééchantillonneur adaptatif (`mixkik_dsp::AdaptiveResampler`).
//! * Faders, mutes et envois sont des atomiques : l'interface les change sans
//!   jamais bloquer le son. Les réglages d'effets passent par une file `rtrb`.
//! * Aucune allocation ni aucun verrou dans les boucles audio : toute la
//!   mémoire est réservée avant le démarrage du flux.

#![cfg(windows)]

mod capture;
mod control;
pub mod devices;
mod engine;
mod error;
pub mod process;
mod render;
mod rt;
pub mod sessions;
pub mod shared;

pub use engine::Engine;
pub use error::EngineError;
pub use shared::{
    AtomicF32, EngineShared, InputShared, OutputShared, SendShared, Status, StereoPeak,
};
