//! Moteur audio de mixkik (Windows uniquement).
//!
//! # Architecture
//!
//! ```text
//!  thread capture « Micro » ─(effets)─┐                    ┌─> thread lecture « Casque »
//!  emplacement appli 1 (Discord) ─────┼── files rtrb ──────┤
//!  emplacement appli 2 (Spotify) ─────┤  (une par couple   └─> thread lecture « Stream » ─> OBS
//!  emplacement appli 3 (jeu) ─────────┘   entrée/sortie)
//!                    ▲
//!  thread de contrôle : détecte les applis qui ont une session audio et
//!  les range dans les emplacements libres. Il ne touche pas à leur volume
//!  Windows : OBS les capte chacune à 100 % de son côté.
//! ```
//!
//! * Chaque entrée et chaque sortie a son propre thread WASAPI en mode
//!   « event-driven », enregistré auprès du service MMCSS « Pro Audio »
//!   pendant qu'il traite du son.
//! * Les emplacements d'applis (voir [`MAX_APPS`]) et leurs files sont
//!   préparés au démarrage : une appli qui apparaît ne déclenche aucune
//!   allocation côté audio.
//! * Les entrées écrivent dans une file sans verrou (`rtrb`) par sortie.
//! * Chaque sortie lit ses files au rythme de sa propre horloge et corrige la
//!   dérive avec un rééchantillonneur adaptatif (`mixkik_dsp::AdaptiveResampler`).
//! * Faders, mutes et envois sont des atomiques : l'interface les change sans
//!   jamais bloquer le son. Les réglages d'effets passent par une file `rtrb`.
//! * Aucune allocation ni aucun verrou dans les boucles audio.

#![cfg(windows)]

pub mod apps;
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

pub use engine::{Engine, MAX_APPS};
pub use error::EngineError;
pub use shared::{
    AppSlot, AtomicF32, EngineShared, InputKind, InputShared, OutputShared, SendShared, Status,
    StereoPeak,
};
