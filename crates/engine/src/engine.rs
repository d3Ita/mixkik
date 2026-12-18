//! Démarrage et pilotage du moteur.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::thread::JoinHandle;

use mixkik_config::Config;
use mixkik_dsp::{
    AdaptiveResampler, DriftController, MicChain, MicChainParams, SmoothedGain, db_to_gain,
};
use rtrb::{Producer, RingBuffer};

use crate::capture::CaptureWorker;
use crate::control::ControlWorker;
use crate::render::{RenderWorker, Route, fader_ms};
use crate::shared::{
    AtomicF32, EngineShared, InputShared, OutputShared, SendShared, StatusCell, StereoPeak,
};

/// Capacité de chaque file entrée → sortie, en secondes.
const QUEUE_SECONDS: usize = 1;

/// Le moteur en marche. Il s'arrête proprement quand on le détruit.
pub struct Engine {
    shared: Arc<EngineShared>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    effect_params: Vec<Producer<MicChainParams>>,
}

impl Engine {
    /// Démarre un thread par entrée et par sortie. Ne peut pas échouer :
    /// un périphérique absent est signalé dans son statut et réessayé.
    #[must_use]
    pub fn start(config: &Config) -> Self {
        let sample_rate = config.general.sample_rate;
        let sr = sample_rate as f32;
        let target_frames = (sample_rate * config.general.buffer_ms / 1_000) as usize;
        let capacity = sample_rate as usize * 2 * QUEUE_SECONDS;
        let n_out = config.outputs.len();

        let shared = Arc::new(EngineShared {
            sample_rate,
            inputs: config
                .inputs
                .iter()
                .map(|i| InputShared {
                    name: i.name.clone(),
                    gain: AtomicF32::new(db_to_gain(i.gain_db)),
                    muted: AtomicBool::new(i.muted),
                    sends: config
                        .outputs
                        .iter()
                        .map(|o| {
                            let send = i.send(&o.id);
                            SendShared {
                                enabled: AtomicBool::new(send.is_some_and(|s| s.enabled)),
                                gain: AtomicF32::new(db_to_gain(send.map_or(0.0, |s| s.gain_db))),
                            }
                        })
                        .collect(),
                    peak: StereoPeak::default(),
                    state: StatusCell::default(),
                    overflows: AtomicU32::new(0),
                    gate_open: AtomicBool::new(false),
                    reduction_db: AtomicF32::default(),
                    has_effects: i.effects,
                    is_app: i.is_app(),
                    app_volume: AtomicF32::new(1.0),
                    app_sessions: AtomicU32::new(0),
                })
                .collect(),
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

        // Une file par couple (entrée, sortie).
        let mut routes: Vec<Vec<Route>> = (0..n_out).map(|_| Vec::new()).collect();
        let mut captures = Vec::new();
        let mut effect_params = Vec::new();
        for (index, input) in config.inputs.iter().enumerate() {
            let mut producers = Vec::with_capacity(n_out);
            for (o, output_routes) in routes.iter_mut().enumerate() {
                let (producer, consumer) = RingBuffer::new(capacity);
                producers.push(producer);
                let initial = if input.is_app() && shared.outputs[o].monitor {
                    0.0
                } else {
                    shared.inputs[index].send_gain(o)
                };
                output_routes.push(Route {
                    input: index,
                    consumer,
                    resampler: AdaptiveResampler::new(),
                    drift: DriftController::new(target_frames, sample_rate),
                    gain: SmoothedGain::new(initial, sr, fader_ms()),
                    prefilling: true,
                });
            }
            let effects = input.effects.then(|| {
                let (tx, rx) = RingBuffer::new(64);
                effect_params.push(tx);
                (MicChain::new(&config.mic_effects, sr), rx)
            });
            captures.push(CaptureWorker {
                index,
                source: input.source.clone(),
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
            let name = format!("mixkik entrée {}", shared.inputs[worker.index].name);
            threads.push(spawn(name, move || worker.run()));
        }
        let control = ControlWorker {
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
            sources: config.inputs.iter().map(|i| i.source.clone()).collect(),
        };
        threads.push(spawn("mixkik contrôle".into(), move || control.run()));

        Self {
            shared,
            stop,
            threads,
            effect_params,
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
