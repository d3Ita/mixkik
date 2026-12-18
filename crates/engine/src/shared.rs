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

/// Crêtes gauche et droite depuis la dernière lecture par l'interface.
#[derive(Debug, Default)]
pub struct StereoPeak([AtomicF32; 2]);

impl StereoPeak {
    /// Mesure un bloc stéréo entrelacé, multiplié par `gain`.
    #[inline]
    pub fn measure(&self, interleaved: &[f32], gain: f32) {
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for [a, b] in interleaved.as_chunks::<2>().0 {
            l = l.max(a.abs());
            r = r.max(b.abs());
        }
        self.0[0].store_max(l * gain);
        self.0[1].store_max(r * gain);
    }

    /// Lit et remet à zéro.
    pub fn take(&self) -> [f32; 2] {
        [self.0[0].take(), self.0[1].take()]
    }
}

/// Envoi d'une entrée vers une sortie.
#[derive(Debug)]
pub struct SendShared {
    pub enabled: AtomicBool,
    /// Gain linéaire de l'envoi.
    pub gain: AtomicF32,
}

/// Une entrée du mixeur.
#[derive(Debug)]
pub struct InputShared {
    pub name: String,
    /// Gain linéaire du fader.
    pub gain: AtomicF32,
    pub muted: AtomicBool,
    /// `sends[o]` : envoi vers la sortie `o`.
    pub sends: Box<[SendShared]>,
    /// Crêtes depuis la dernière lecture par l'interface (après fader).
    pub peak: StereoPeak,
    pub state: StatusCell,
    /// Nombre de blocs perdus parce qu'une sortie ne suivait pas.
    pub overflows: AtomicU32,
    /// Pour l'entrée micro : le noise gate est-il ouvert ?
    pub gate_open: AtomicBool,
    /// Pour l'entrée micro : réduction de gain du compresseur (dB).
    pub reduction_db: AtomicF32,
    pub has_effects: bool,
    /// Entrée qui capte des applis (et non un périphérique).
    pub is_app: bool,
    /// Pour une appli : volume Windows actuellement appliqué (0 → 1). La
    /// capture est multipliée par son inverse pour que le stream n'en
    /// dépende pas.
    pub app_volume: AtomicF32,
    /// Pour une appli : nombre de sessions audio Windows pilotées.
    pub app_sessions: AtomicU32,
}

impl InputShared {
    /// Gain effectif de l'envoi vers la sortie `output` (0 = coupé).
    #[inline]
    #[must_use]
    pub fn send_gain(&self, output: usize) -> f32 {
        let send = &self.sends[output];
        if self.muted.load(Relaxed) || !send.enabled.load(Relaxed) {
            0.0
        } else {
            self.gain.load() * send.gain.load()
        }
    }
}

/// Une sortie du mixeur.
#[derive(Debug)]
pub struct OutputShared {
    pub id: String,
    pub name: String,
    pub gain: AtomicF32,
    pub muted: AtomicBool,
    pub peak: StereoPeak,
    pub state: StatusCell,
    /// Sortie d'écoute (casque) : les applis y jouent directement.
    pub monitor: bool,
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
