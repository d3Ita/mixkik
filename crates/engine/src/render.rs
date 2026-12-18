//! Threads de lecture : un par sortie (casque, stream…).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use mixkik_dsp::{AdaptiveResampler, DriftController, SmoothedGain};
use rtrb::Consumer;
use wasapi::{Direction, SampleType, StreamMode, WaveFormat};

use crate::EngineError;
use crate::devices::find_device;
use crate::rt::{boost_current_thread, sleep_unless_stopped};
use crate::shared::{EngineShared, Status};

const RETRY_DELAY: Duration = Duration::from_secs(2);
/// Après autant d'attentes sans événement (200 ms chacune), on rouvre le périphérique.
const MAX_SILENT_WAITS: u32 = 10;
/// Durée de glissement des faders.
const FADER_MS: f32 = 15.0;

/// Le lien entre une entrée et cette sortie.
pub(crate) struct Route {
    pub input: usize,
    pub consumer: Consumer<f32>,
    pub resampler: AdaptiveResampler,
    pub drift: DriftController,
    pub gain: SmoothedGain,
    /// Vrai tant que la file n'a pas atteint sa réserve (démarrage ou coupure).
    pub prefilling: bool,
    /// Génération de l'emplacement d'appli vue en dernier (voir `AppSlot`).
    pub generation: u32,
}

pub(crate) struct RenderWorker {
    pub index: usize,
    pub device: Option<String>,
    pub shared: Arc<EngineShared>,
    pub stop: Arc<AtomicBool>,
    pub routes: Vec<Route>,
    pub master: SmoothedGain,
}

impl RenderWorker {
    pub fn run(mut self) {
        crate::devices::init_com();
        while !self.stop.load(Relaxed) {
            match self.stream() {
                Ok(()) => break,
                Err(e) => {
                    let state = &self.shared.outputs[self.index].state;
                    let status = if e.is_waiting() {
                        Status::Waiting
                    } else {
                        Status::Error
                    };
                    if status == Status::Error {
                        log::warn!("sortie « {} » : {e}", self.shared.outputs[self.index].name);
                    }
                    state.set(status, e.to_string());
                    sleep_unless_stopped(&self.stop, RETRY_DELAY);
                }
            }
        }
        self.shared.outputs[self.index]
            .state
            .set(Status::Stopped, "");
    }

    fn stream(&mut self) -> Result<(), EngineError> {
        let sample_rate = self.shared.sample_rate as usize;
        let (device, label) = find_device(Direction::Render, self.device.as_deref())?;
        let mut client = device.get_iaudioclient()?;
        let (default_period, _) = client.get_device_period()?;
        let format = WaveFormat::new(32, 32, SampleType::Float, sample_rate, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: default_period,
        };
        client.initialize_client(&format, Direction::Render, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let render = client.get_audiorenderclient()?;
        let buffer_frames = client.get_buffer_size()? as usize;
        let _mmcss = boost_current_thread();

        // Mémoire réservée une fois pour toutes.
        let mut mix = vec![0.0f32; buffer_frames * 2];
        for route in &mut self.routes {
            route.prefilling = true;
        }

        // Démarre sur un tampon de silence (recommandation Microsoft).
        let initial = client.get_available_space_in_frames()? as usize;
        mix.fill(0.0);
        render.write_to_device(
            bytemuck::cast_slice(&mix[..initial.min(buffer_frames) * 2]),
            None,
        )?;
        client.start_stream()?;
        self.shared.outputs[self.index]
            .state
            .set(Status::Running, label);

        let mut silent_waits = 0;
        let result = loop {
            if self.stop.load(Relaxed) {
                break Ok(());
            }
            if event.wait_for_event(200).is_err() {
                silent_waits += 1;
                if silent_waits >= MAX_SILENT_WAITS {
                    break Err(EngineError::DeviceStalled);
                }
                continue;
            }
            silent_waits = 0;
            let frames = match client.get_available_space_in_frames() {
                Ok(n) => (n as usize).min(buffer_frames),
                Err(e) => break Err(e.into()),
            };
            if frames == 0 {
                continue;
            }
            let block = &mut mix[..frames * 2];
            self.mix_block(block);
            if let Err(e) = render.write_to_device(bytemuck::cast_slice(block), None) {
                break Err(e.into());
            }
        };
        let _ = client.stop_stream();
        result
    }

    /// Mélange toutes les entrées dans `out` (stéréo entrelacé). Sans allocation.
    fn mix_block(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let output = &self.shared.outputs[self.index];

        for route in &mut self.routes {
            let input = &self.shared.inputs[route.input];
            // Une appli joue déjà directement dans le casque : ne pas la doubler.
            let gain = if input.is_app() && output.monitor {
                0.0
            } else {
                input.send_gain(self.index)
            };

            if input.is_app() {
                let generation = input.app.generation();
                if generation != route.generation {
                    // Nouvelle appli dans l'emplacement : on jette ce qui reste
                    // de l'ancienne et on démarre directement au bon niveau.
                    route.generation = generation;
                    let stale = route.consumer.slots();
                    if let Ok(chunk) = route.consumer.read_chunk(stale) {
                        chunk.commit_all();
                    }
                    route.prefilling = true;
                    route.gain = SmoothedGain::new(gain, self.shared.sample_rate as f32, FADER_MS);
                }
                if input.app.pid() == 0 {
                    continue;
                }
            }
            route.gain.set_target(gain);

            let target = route.drift.target_frames();
            let mut available = route.consumer.slots() / 2;
            if route.prefilling {
                if available < target {
                    continue;
                }
                route.prefilling = false;
                route.resampler.reset();
                route.drift.reset();
            }
            // Trop de retard accumulé (sortie bloquée un moment) : on saute
            // l'excédent pour revenir à la latence visée.
            if available > target * 4 + frames {
                let skip = available - target;
                if let Ok(chunk) = route.consumer.read_chunk(skip * 2) {
                    chunk.commit_all();
                }
                available = target;
            }

            let ratio = route.drift.update(available, frames);
            route.resampler.set_ratio(ratio);

            let Ok(chunk) = route.consumer.read_chunk(available * 2) else {
                continue;
            };
            let (first, second) = chunk.as_slices();
            let mut source = first
                .as_chunks::<2>()
                .0
                .iter()
                .chain(second.as_chunks::<2>().0);
            let mut consumed = 0usize;
            let mut underrun = false;
            let silent = route.gain.is_settled() && route.gain.current() == 0.0;
            for frame in out.as_chunks_mut::<2>().0 {
                let s = route.resampler.next_frame(|| match source.next() {
                    Some(s) => {
                        consumed += 1;
                        *s
                    }
                    None => {
                        underrun = true;
                        [0.0; 2]
                    }
                });
                // L'entrée est lue même coupée, pour rester synchronisée.
                if !silent {
                    let g = route.gain.next_gain();
                    frame[0] += s[0] * g;
                    frame[1] += s[1] * g;
                }
            }
            chunk.commit(consumed * 2);
            if underrun {
                route.prefilling = true;
                output.underruns.fetch_add(1, Relaxed);
            }
        }

        self.master.set_target(if output.muted.load(Relaxed) {
            0.0
        } else {
            output.gain.load()
        });
        if self.master.is_settled() {
            let g = self.master.current();
            if g != 1.0 {
                out.iter_mut().for_each(|x| *x *= g);
            }
        } else {
            for frame in out.as_chunks_mut::<2>().0 {
                let g = self.master.next_gain();
                frame[0] *= g;
                frame[1] *= g;
            }
        }
        output.peak.measure(out, 1.0);
    }
}

/// Durée de glissement des faders, utilisée à la construction des routes.
pub(crate) const fn fader_ms() -> f32 {
    FADER_MS
}
