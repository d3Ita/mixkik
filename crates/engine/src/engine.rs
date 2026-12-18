//! Démarrage et pilotage du moteur.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use mixkik_config::{AppSettings, Config, Source};
use mixkik_dsp::{
    AdaptiveResampler, DriftController, MicChain, MicChainParams, SmoothedGain, db_to_gain,
};
use rtrb::{Producer, RingBuffer};

use crate::capture::{CaptureSource, CaptureWorker};
use crate::control::ControlWorker;
use crate::render::{RenderWorker, Route, fader_ms};
use crate::shared::{
    AtomicF32, EngineShared, InputKind, InputShared, OutputShared, SendShared, StatusCell,
    StereoPeak,
};

/// Capacité des files d'un périphérique vers une sortie, en millisecondes.
const DEVICE_QUEUE_MS: usize = 1_000;
/// Capacité des files d'une appli vers une sortie, en millisecondes.
const APP_QUEUE_MS: usize = 500;
/// Nombre d'applis captées en même temps, au plus. Les emplacements sont
/// préparés au démarrage : aucune allocation quand une appli apparaît.
pub const MAX_APPS: usize = 24;

/// Le moteur en marche. Il s'arrête proprement quand on le détruit.
pub struct Engine {
    shared: Arc<EngineShared>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    effect_params: Vec<Producer<MicChainParams>>,
    config: Arc<Mutex<Config>>,
}

impl Engine {
    /// Démarre un thread par périphérique, par emplacement d'appli et par
    /// sortie, plus le thread de contrôle qui détecte les applis. Ne peut
    /// pas échouer : un périphérique absent est signalé et réessayé.
    #[must_use]
    pub fn start(config: &Config) -> Self {
        let sample_rate = config.general.sample_rate;
        let sr = sample_rate as f32;
        let target_frames = (sample_rate * config.general.buffer_ms / 1_000) as usize;
        let queue = |ms: usize| sample_rate as usize * 2 * ms / 1_000;
        let n_out = config.outputs.len();
        let devices: Vec<_> = config.inputs.iter().filter(|i| !i.is_app()).collect();

        let mut inputs = Vec::with_capacity(devices.len() + MAX_APPS);
        for d in &devices {
            let sends = config
                .outputs
                .iter()
                .map(|o| {
                    let send = d.send(&o.id);
                    SendShared {
                        enabled: AtomicBool::new(send.is_some_and(|s| s.enabled)),
                        gain: AtomicF32::new(db_to_gain(send.map_or(0.0, |s| s.gain_db))),
                    }
                })
                .collect();
            let mut input = InputShared::new(InputKind::Device, &d.name, sends);
            input.gain.store(db_to_gain(d.gain_db));
            input.muted.store(d.muted, Relaxed);
            input.has_effects = d.effects;
            inputs.push(input);
        }
        for _ in 0..MAX_APPS {
            let sends = config
                .outputs
                .iter()
                .map(|_| SendShared {
                    enabled: AtomicBool::new(false),
                    gain: AtomicF32::new(1.0),
                })
                .collect();
            inputs.push(InputShared::new(InputKind::App, "", sends));
        }

        let shared = Arc::new(EngineShared {
            sample_rate,
            inputs: inputs.into_boxed_slice(),
            outputs: config
                .outputs
                .iter()
                .map(|o| OutputShared {
                    id: o.id.clone(),
                    name: o.name.clone(),
                    gain: AtomicF32::new(db_to_gain(o.gain_db)),
                    muted: AtomicBool::new(o.muted),
                    peak: StereoPeak::default(),
                    state: StatusCell::default(),
                    monitor: o.monitor,
                    underruns: AtomicU32::new(0),
                })
                .collect(),
        });
        let stop = Arc::new(AtomicBool::new(false));

        // Une file par couple (entrée, sortie). Les applis jouent déjà
        // directement dans le casque : pas de file vers la sortie d'écoute.
        let mut routes: Vec<Vec<Route>> = (0..n_out).map(|_| Vec::new()).collect();
        let mut captures = Vec::new();
        let mut effect_params = Vec::new();
        for (index, input) in shared.inputs.iter().enumerate() {
            let is_app = input.is_app();
            let capacity = queue(if is_app {
                APP_QUEUE_MS
            } else {
                DEVICE_QUEUE_MS
            });
            let mut producers = Vec::with_capacity(n_out);
            for (o, output_routes) in routes.iter_mut().enumerate() {
                if is_app && shared.outputs[o].monitor {
                    continue;
                }
                let (producer, consumer) = RingBuffer::new(capacity);
                producers.push(producer);
                output_routes.push(Route {
                    input: index,
                    consumer,
                    resampler: AdaptiveResampler::new(),
                    drift: DriftController::new(target_frames, sample_rate),
                    gain: SmoothedGain::new(input.send_gain(o), sr, fader_ms()),
                    prefilling: true,
                    generation: 0,
                });
            }
            let (source, effects) = if is_app {
                (CaptureSource::AppSlot, None)
            } else {
                let device = devices[index];
                let name = match &device.source {
                    Source::Device { name } => name.clone(),
                    Source::Apps { .. } => None,
                };
                let effects = device.effects.then(|| {
                    let (tx, rx) = RingBuffer::new(64);
                    effect_params.push(tx);
                    (MicChain::new(&config.mic_effects, sr), rx)
                });
                (CaptureSource::Device(name), effects)
            };
            captures.push(CaptureWorker {
                index,
                source,
                shared: Arc::clone(&shared),
                stop: Arc::clone(&stop),
                producers,
                effects,
                compensation: SmoothedGain::new(1.0, sr, fader_ms()),
            });
        }

        let mut threads = Vec::new();
        for (index, (output, routes)) in config.outputs.iter().zip(routes).enumerate() {
            let worker = RenderWorker {
                index,
                device: output.device.clone(),
                shared: Arc::clone(&shared),
                stop: Arc::clone(&stop),
                routes,
                master: SmoothedGain::new(
                    if output.muted {
                        0.0
                    } else {
                        db_to_gain(output.gain_db)
                    },
                    sr,
                    fader_ms(),
                ),
            };
            threads.push(spawn(format!("mixkik sortie {}", output.name), move || {
                worker.run()
            }));
        }
        for worker in captures {
            let name = if worker.index < devices.len() {
                format!("mixkik entrée {}", shared.inputs[worker.index].name())
            } else {
                format!("mixkik appli {}", worker.index - devices.len() + 1)
            };
            threads.push(spawn(name, move || worker.run()));
        }
        let config = Arc::new(Mutex::new(config.clone()));
        let control = ControlWorker {
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
            config: Arc::clone(&config),
        };
        threads.push(spawn("mixkik contrôle".into(), move || control.run()));

        Self {
            shared,
            stop,
            threads,
            effect_params,
            config,
        }
    }

    /// Retient les réglages d'une appli : ils seront appliqués à chaque fois
    /// qu'elle réapparaîtra pendant que le moteur tourne.
    pub fn remember_app(&self, settings: &AppSettings) {
        if let Ok(mut c) = self.config.lock() {
            c.remember_app(settings.clone());
        }
    }

    /// Oublie les réglages d'une appli.
    pub fn forget_app(&self, key: &str) {
        if let Ok(mut c) = self.config.lock() {
            c.forget_app(key);
        }
    }

    /// État partagé (vumètres, statuts…), à lire depuis l'interface.
    #[must_use]
    pub fn shared(&self) -> &Arc<EngineShared> {
        &self.shared
    }

    /// Envoie de nouveaux réglages d'effets micro (sans bloquer).
    pub fn set_mic_params(&mut self, params: &MicChainParams) {
        for tx in &mut self.effect_params {
            if tx.push(*params).is_err() {
                log::warn!("file des réglages d'effets pleine, réglage ignoré");
            }
        }
    }

    pub fn set_input_gain_db(&self, input: usize, db: f32) {
        if let Some(i) = self.shared.inputs.get(input) {
            i.gain.store(db_to_gain(db));
        }
    }

    pub fn set_input_muted(&self, input: usize, muted: bool) {
        if let Some(i) = self.shared.inputs.get(input) {
            i.muted.store(muted, Relaxed);
        }
    }

    pub fn set_send(&self, input: usize, output: usize, enabled: bool) {
        if let Some(s) = self
            .shared
            .inputs
            .get(input)
            .and_then(|i| i.sends.get(output))
        {
            s.enabled.store(enabled, Relaxed);
        }
    }

    pub fn set_send_gain_db(&self, input: usize, output: usize, db: f32) {
        if let Some(s) = self
            .shared
            .inputs
            .get(input)
            .and_then(|i| i.sends.get(output))
        {
            s.gain.store(db_to_gain(db));
        }
    }

    pub fn set_output_gain_db(&self, output: usize, db: f32) {
        if let Some(o) = self.shared.outputs.get(output) {
            o.gain.store(db_to_gain(db));
        }
    }

    pub fn set_output_muted(&self, output: usize, muted: bool) {
        if let Some(o) = self.shared.outputs.get(output) {
            o.muted.store(muted, Relaxed);
        }
    }

    /// Arrête tous les threads et attend leur fin.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn spawn(name: String, f: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name(name)
        .spawn(f)
        .expect("création d'un thread audio impossible")
}
