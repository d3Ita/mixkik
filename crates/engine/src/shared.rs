//! État partagé entre les threads audio et l'interface, uniquement par atomiques.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed, Ordering::SeqCst};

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

/// Nature d'une entrée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// Périphérique d'enregistrement (micro…), déclaré dans les réglages.
    Device,
    /// Emplacement pour une appli détectée automatiquement.
    App,
}

/// Partie propre aux emplacements d'applis.
#[derive(Debug, Default)]
pub struct AppSlot {
    /// Processus racine de l'appli captée ; 0 = emplacement libre.
    pid: AtomicU32,
    /// Augmente à chaque changement d'appli dans l'emplacement : les
    /// threads audio repartent alors de zéro.
    generation: AtomicU32,
    /// Exécutable en minuscules (clé des réglages retenus).
    key: Mutex<String>,
    /// Vrai si l'appli joue du son en ce moment.
    pub active: AtomicBool,
    /// Volume de l'appli dans le mélangeur de Windows (0 → 1, le plus bas
    /// de ses sessions). mixkik n'y touche pas : sous 100 %, OBS et mixkik
    /// reçoivent l'appli baissée, et l'interface le signale.
    pub windows_volume: AtomicF32,
    /// Demande de l'interface : remettre l'appli à 100 % dans Windows.
    pub reset_volume: AtomicBool,
}

impl AppSlot {
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid.load(SeqCst)
    }
    #[must_use]
    pub fn generation(&self) -> u32 {
        self.generation.load(SeqCst)
    }
    #[must_use]
    pub fn key(&self) -> String {
        self.key.lock().map(|k| k.clone()).unwrap_or_default()
    }
    /// Place une appli dans l'emplacement (ou le libère avec `pid = 0`).
    pub(crate) fn assign(&self, pid: u32, key: &str) {
        if let Ok(mut k) = self.key.lock() {
            key.clone_into(&mut k);
        }
        self.pid.store(pid, SeqCst);
        self.generation.fetch_add(1, SeqCst);
    }
}

/// Une entrée du mixeur : un périphérique, ou un emplacement d'appli.
#[derive(Debug)]
pub struct InputShared {
    pub kind: InputKind,
    /// Nom affiché ; jamais lu par les threads audio.
    name: Mutex<String>,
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
    /// Pour un emplacement d'appli.
    pub app: AppSlot,
}

impl InputShared {
    pub(crate) fn new(kind: InputKind, name: &str, sends: Box<[SendShared]>) -> Self {
        Self {
            kind,
            name: Mutex::new(name.into()),
            gain: AtomicF32::new(1.0),
            muted: AtomicBool::new(false),
            sends,
            peak: StereoPeak::default(),
            state: StatusCell::default(),
            overflows: AtomicU32::new(0),
            gate_open: AtomicBool::new(false),
            reduction_db: AtomicF32::default(),
            has_effects: false,
            app: AppSlot {
                windows_volume: AtomicF32::new(1.0),
                ..AppSlot::default()
            },
        }
    }

    #[must_use]
    pub fn is_app(&self) -> bool {
        self.kind == InputKind::App
    }

    /// Vrai pour un périphérique, ou un emplacement occupé par une appli.
    #[must_use]
    pub fn is_present(&self) -> bool {
        !self.is_app() || self.app.pid() != 0
    }

    #[must_use]
    pub fn name(&self) -> String {
        self.name.lock().map(|n| n.clone()).unwrap_or_default()
    }

    pub(crate) fn set_name(&self, name: &str) {
        if let Ok(mut n) = self.name.lock() {
            name.clone_into(&mut n);
        }
    }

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
    /// Sortie d'écoute (casque).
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
