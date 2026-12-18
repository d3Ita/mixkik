//! Threads de capture : un par entrée (micro ou application).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use mixkik_config::Source;
use mixkik_dsp::{MicChain, MicChainParams, SmoothedGain};
use rtrb::{Consumer, Producer};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

use crate::EngineError;
use crate::devices::find_device;
use crate::process::{find_app_root, is_alive, list_processes};
use crate::rt::{boost_current_thread, sleep_unless_stopped};
use crate::shared::{EngineShared, Status};

/// Taille du tampon WASAPI demandé en capture (100 ms : grande marge, sans
/// effet sur la latence car on lit dès que l'événement arrive).
const CAPTURE_BUFFER_HNS: i64 = 1_000_000;
/// Délai avant de réessayer après une erreur ou une absence.
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// Tout ce dont a besoin le thread d'une entrée.
pub(crate) struct CaptureWorker {
    pub index: usize,
    pub source: Source,
    pub shared: Arc<EngineShared>,
    pub stop: Arc<AtomicBool>,
    /// Une file par sortie, dans l'ordre des sorties.
    pub producers: Vec<Producer<f32>>,
    /// Chaîne d'effets et file de réglages, pour l'entrée micro.
    pub effects: Option<(MicChain, Consumer<MicChainParams>)>,
    /// Compensation du volume Windows de l'appli (voir `InputShared::app_volume`).
    pub compensation: SmoothedGain,
}

/// Volume Windows minimal pris en compte : en dessous, on ne compense plus.
const MIN_APP_VOLUME: f32 = 1e-4;

impl CaptureWorker {
    pub fn run(mut self) {
        crate::devices::init_com();
        let _mmcss = boost_current_thread();
        let shared = Arc::clone(&self.shared);
        let state = &shared.inputs[self.index].state;
        while !self.stop.load(Relaxed) {
            match self.stream() {
                Ok(()) => break,
                Err(e) => {
                    let status = if e.is_waiting() {
                        Status::Waiting
                    } else {
                        Status::Error
                    };
                    if status == Status::Error {
                        log::warn!("entrée « {} » : {e}", self.shared.inputs[self.index].name);
                    }
                    state.set(status, e.to_string());
                    sleep_unless_stopped(&self.stop, RETRY_DELAY);
                }
            }
        }
        state.set(Status::Stopped, "");
    }

    /// Ouvre la source et lit en boucle jusqu'à l'arrêt (Ok) ou une erreur.
    fn stream(&mut self) -> Result<(), EngineError> {
        let sample_rate = self.shared.sample_rate as usize;
        let (mut client, label, watched_pid) = match &self.source {
            Source::Device { name } => {
                let (device, label) = find_device(Direction::Capture, name.as_deref())?;
                (device.get_iaudioclient()?, label, None)
            }
            Source::Apps { executables } => {
                let app = find_app_root(&list_processes(), executables)
                    .ok_or_else(|| EngineError::AppNotRunning(executables.join(", ")))?;
                let client = AudioClient::new_application_loopback_client(app.pid, true)?;
                (client, app.exe, Some(app.pid))
            }
        };

        // On demande toujours du float 32 bits stéréo à la fréquence interne :
        // Windows convertit si le périphérique fonctionne autrement.
        let format = WaveFormat::new(32, 32, SampleType::Float, sample_rate, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: CAPTURE_BUFFER_HNS,
        };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;

        // Mémoire réservée une fois pour toutes : 1 s, bien plus qu'un paquet.
        let mut stereo = vec![0.0f32; sample_rate * 2];
        let mut mono = vec![0.0f32; sample_rate];

        client.start_stream()?;
        self.shared.inputs[self.index]
            .state
            .set(Status::Running, label);
        let mut last_check = Instant::now();

        let result = loop {
            if self.stop.load(Relaxed) {
                break Ok(());
            }
            // Un délai dépassé n'est pas une erreur : une appli silencieuse
            // peut ne rien envoyer.
            let _ = event.wait_for_event(200);
            let drained = (|| -> Result<(), EngineError> {
                while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
                    let (frames, _) =
                        capture.read_from_device(bytemuck::cast_slice_mut(&mut stereo[..]))?;
                    let frames = frames as usize;
                    if frames == 0 {
                        break;
                    }
                    self.process_block(&mut stereo[..frames * 2], &mut mono[..frames]);
                }
                Ok(())
            })();
            if let Err(e) = drained {
                break Err(e);
            }
            if let Some(pid) = watched_pid
                && last_check.elapsed() > RETRY_DELAY
            {
                last_check = Instant::now();
                if !is_alive(pid) {
                    break Err(EngineError::AppExited);
                }
            }
        };
        let _ = client.stop_stream();
        result
    }

    /// Effets, vumètre, puis envoi vers chaque sortie. Sans allocation.
    fn process_block(&mut self, stereo: &mut [f32], mono: &mut [f32]) {
        let input = &self.shared.inputs[self.index];

        if input.is_app {
            // L'appli a été baissée dans le casque : on remonte d'autant ce qu'on capte.
            self.compensation
                .set_target(1.0 / input.app_volume.load().max(MIN_APP_VOLUME));
            if self.compensation.is_settled() {
                let g = self.compensation.current();
                if g != 1.0 {
                    stereo.iter_mut().for_each(|x| *x *= g);
                }
            } else {
                for frame in stereo.as_chunks_mut::<2>().0 {
                    let g = self.compensation.next_gain();
                    frame[0] *= g;
                    frame[1] *= g;
                }
            }
        }

        if let Some((chain, params)) = &mut self.effects {
            while let Ok(p) = params.pop() {
                chain.set_params(&p);
            }
            for (m, [l, r]) in mono.iter_mut().zip(stereo.as_chunks::<2>().0) {
                *m = 0.5 * (l + r);
            }
            chain.process(mono);
            for (m, frame) in mono.iter().zip(stereo.as_chunks_mut::<2>().0) {
                *frame = [*m; 2];
            }
            input.gate_open.store(chain.gate_open(), Relaxed);
            input.reduction_db.store(chain.compressor_reduction_db());
        }

        let fader = if input.muted.load(Relaxed) {
            0.0
        } else {
            input.gain.load()
        };
        input.peak.measure(stereo, fader);

        for producer in &mut self.producers {
            // On n'écrit que des trames entières (paires gauche/droite).
            let n = stereo.len().min(producer.slots() & !1);
            if n < stereo.len() {
                input.overflows.fetch_add(1, Relaxed);
            }
            if n > 0
                && let Ok(chunk) = producer.write_chunk_uninit(n)
            {
                chunk.fill_from_iter(stereo[..n].iter().copied());
            }
        }
    }
}
