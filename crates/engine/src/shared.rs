//! État partagé entre les threads audio et l'interface, uniquement par atomiques.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

/// Un `f32` atomique (stocké sous forme de bits dans un `AtomicU32`).
#[derive(Debug, Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    #[must_use]
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    #[inline]
    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    #[inline]
    pub fn store(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
    /// Garde le maximum. Valable pour des valeurs positives : pour elles,
    /// l'ordre des bits suit l'ordre des nombres.
    #[inline]
    pub fn store_max(&self, v: f32) {
        if v > 0.0 {
            self.0.fetch_max(v.to_bits(), Relaxed);
        }
    }
    /// Lit et remet à zéro (crête depuis la dernière lecture).
    #[inline]
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }
}

/// État d'une entrée ou d'une sortie, affiché dans l'interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    Stopped = 0,
    /// En attente : application fermée ou périphérique absent.
    Waiting = 1,
    Running = 2,
    Error = 3,
}

impl Status {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Waiting,
            2 => Self::Running,
            3 => Self::Error,
            _ => Self::Stopped,
        }
    }
}

/// Statut + message, écrits seulement lors d'une (re)connexion, jamais dans
/// la boucle audio : le `Mutex` du message n'y est donc jamais pris.
#[derive(Debug, Default)]
pub struct StatusCell {
    status: AtomicU8,
    detail: Mutex<String>,
}

impl StatusCell {
    pub fn set(&self, status: Status, detail: impl Into<String>) {
        self.status.store(status as u8, Relaxed);
        if let Ok(mut d) = self.detail.lock() {
            *d = detail.into();
        }
    }
    #[must_use]
    pub fn status(&self) -> Status {
        Status::from_u8(self.status.load(Relaxed))
    }
    #[must_use]
    pub fn detail(&self) -> String {
        self.detail.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

/// Une entrée du mixeur.
#[derive(Debug)]
pub struct InputShared {
    pub name: String,
    /// Gain linéaire du fader.
    pub gain: AtomicF32,
    pub muted: AtomicBool,
    /// `sends[o]` : cette entrée part-elle vers la sortie `o` ?
    pub sends: Box<[AtomicBool]>,
    /// Crête depuis la dernière lecture par l'interface (après fader).
    pub peak: AtomicF32,
    pub state: StatusCell,
    /// Nombre de blocs perdus parce qu'une sortie ne suivait pas.
    pub overflows: AtomicU32,
    /// Pour l'entrée micro : le noise gate est-il ouvert ?
    pub gate_open: AtomicBool,
    /// Pour l'entrée micro : réduction de gain du compresseur (dB).
    pub reduction_db: AtomicF32,
    pub has_effects: bool,
}

/// Une sortie du mixeur.
#[derive(Debug)]
pub struct OutputShared {
    pub id: String,
    pub name: String,
    pub gain: AtomicF32,
    pub muted: AtomicBool,
    pub peak: AtomicF32,
    pub state: StatusCell,
    /// Nombre de fois où une entrée n'a pas fourni assez de son à temps.
    pub underruns: AtomicU32,
}

/// Tout l'état partagé du moteur.
#[derive(Debug)]
pub struct EngineShared {
    pub inputs: Box<[InputShared]>,
    pub outputs: Box<[OutputShared]>,
    pub sample_rate: u32,
}
