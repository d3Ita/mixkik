//! Thread de contrôle (pas temps réel).
//!
//! * Chaque seconde, il liste les applis qui ont une session audio
//!   ouverte. Une nouvelle appli prend un emplacement libre, avec les
//!   réglages retenus pour elle (ou ceux de départ). Une appli disparue
//!   depuis quelques secondes libère son emplacement.
//! * Toutes les 100 ms, il règle le volume Windows de chaque appli pour le
//!   casque (fader × envoi casque × fader du casque) et publie ce volume pour
//!   que la capture le compense : le stream garde son niveau.
//!
//! Les sessions audio sont gardées d'un passage à l'autre : régler un volume
//! ne demande pas de tout relister.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mixkik_config::Config;
use mixkik_dsp::db_to_gain;

use crate::apps::{DetectedApp, ProcessCache, group};
use crate::process::display_name;
use crate::rt::sleep_unless_stopped;
use crate::sessions::{Session, SessionInfo, SessionWatcher};
use crate::shared::{EngineShared, InputShared, Status};

const TICK: Duration = Duration::from_millis(100);
const DETECT_EVERY: Duration = Duration::from_secs(1);
/// Une appli sans session audio depuis ce délai libère son emplacement
/// (certaines ferment et rouvrent leur session entre deux sons).
const GRACE: Duration = Duration::from_secs(4);
/// Volume Windows utilisé pour « couper » une appli dans le casque. Pas
/// zéro : la capture du stream doit continuer (elle est compensée).
const MUTE_VOLUME: f32 = 1e-4;

/// Suivi d'un emplacement d'appli.
struct Slot {
    input: usize,
    /// Processus de l'appli qui ont une session audio.
    pids: Vec<u32>,
    /// Volume appliqué ; `None` = à (ré)appliquer au prochain passage.
    applied: Option<f32>,
    last_seen: Instant,
}

pub(crate) struct ControlWorker {
    pub shared: Arc<EngineShared>,
    pub stop: Arc<AtomicBool>,
    /// Réglages retenus par appli, tenus à jour par l'interface.
    pub config: Arc<Mutex<Config>>,
}

impl ControlWorker {
    pub fn run(self) {
        crate::devices::init_com();
        let mut slots: Vec<Slot> = (0..self.shared.inputs.len())
            .filter(|&i| self.shared.inputs[i].is_app())
            .map(|input| Slot {
                input,
                pids: Vec::new(),
                applied: None,
                last_seen: Instant::now(),
            })
            .collect();
        let monitor = self.shared.outputs.iter().position(|o| o.monitor);
        let own_pid = std::process::id();
        let mut watcher = SessionWatcher::new();
        let mut cache = ProcessCache::default();
        let mut sessions: Vec<Session> = Vec::new();
        let mut last_detect = Instant::now() - DETECT_EVERY;
        let mut warned_full = false;

        while !self.stop.load(Relaxed) {
            if last_detect.elapsed() >= DETECT_EVERY {
                last_detect = Instant::now();
                match watcher.scan() {
                    Ok(found) => {
                        sessions = found;
                        let infos: Vec<SessionInfo> = sessions.iter().map(|s| s.info).collect();
                        let pids: Vec<u32> = infos.iter().map(|s| s.pid).collect();
                        cache.update(&pids);
                        let detected = group(&infos, |pid| cache.get(pid), own_pid);
                        warned_full =
                            self.update_slots(&mut slots, &sessions, &detected, warned_full);
                    }
                    Err(e) => log::warn!("liste des sessions audio : {e}"),
                }
            }
            if let Some(monitor) = monitor {
                self.apply_volumes(&mut slots, &sessions, monitor);
            }
            sleep_unless_stopped(&self.stop, TICK);
        }

        // En quittant, les applis retrouvent leur volume normal.
        for slot in &slots {
            set_volume(&sessions, &slot.pids, 1.0);
        }
    }

    /// Place les nouvelles applis, suit celles qui redémarrent, libère les
    /// disparues. Renvoie vrai si l'avertissement « plus de place » est donné.
    fn update_slots(
        &self,
        slots: &mut [Slot],
        sessions: &[Session],
        detected: &[DetectedApp],
        warned: bool,
    ) -> bool {
        let now = Instant::now();
        let mut warned = warned;
        for app in detected {
            let existing = slots.iter_mut().find(|s| {
                let input = &self.shared.inputs[s.input];
                input.app.pid() != 0 && input.app.key() == app.key
            });
            match existing {
                Some(slot) => {
                    slot.last_seen = now;
                    let input = &self.shared.inputs[slot.input];
                    input.app.active.store(app.active, Relaxed);
                    if input.app.pid() != app.root {
                        // L'appli a été relancée : nouveau processus à capter.
                        self.assign(slot, app);
                    } else if slot.pids != app.pids {
                        // Nouvelle session (ex. l'appli change de sortie) : on
                        // lui applique le volume au prochain passage.
                        slot.pids.clone_from(&app.pids);
                        slot.applied = None;
                    }
                }
                None => match slots
                    .iter_mut()
                    .find(|s| self.shared.inputs[s.input].app.pid() == 0)
                {
                    Some(slot) => {
                        slot.last_seen = now;
                        self.assign(slot, app);
                    }
                    None if !warned => {
                        log::warn!("trop d'applis à la fois : « {} » n'est pas captée", app.exe);
                        warned = true;
                    }
                    None => {}
                },
            }
        }
        for slot in slots.iter_mut() {
            let input = &self.shared.inputs[slot.input];
            if input.app.pid() != 0 && now.duration_since(slot.last_seen) > GRACE {
                self.release(slot, sessions);
            }
        }
        warned
    }

    fn assign(&self, slot: &mut Slot, app: &DetectedApp) {
        let input = &self.shared.inputs[slot.input];
        let settings = self
            .config
            .lock()
            .map(|c| c.app_settings(&app.key))
            .unwrap_or_default();
        input.set_name(&display_name(app.root, &app.exe));
        input.gain.store(db_to_gain(settings.gain_db));
        input.muted.store(settings.muted, Relaxed);
        for (output, send) in self.shared.outputs.iter().zip(input.sends.iter()) {
            let s = settings.send(&output.id);
            send.enabled.store(s.is_some_and(|s| s.enabled), Relaxed);
            send.gain.store(db_to_gain(s.map_or(0.0, |s| s.gain_db)));
        }
        input.app.active.store(app.active, Relaxed);
        input.app.volume.store(1.0);
        input.app.sessions.store(0, Relaxed);
        input.state.set(Status::Waiting, "connexion…");
        input.app.assign(app.root, &app.key);
        slot.applied = None;
        slot.pids.clone_from(&app.pids);
        log::info!("appli détectée : {} ({})", input.name(), app.exe);
    }

    fn release(&self, slot: &mut Slot, sessions: &[Session]) {
        let input = &self.shared.inputs[slot.input];
        set_volume(sessions, &slot.pids, 1.0);
        log::info!("appli partie : {}", input.name());
        input.app.assign(0, "");
        input.app.volume.store(1.0);
        input.app.active.store(false, Relaxed);
        input.state.set(Status::Stopped, "");
        slot.pids.clear();
        slot.applied = None;
    }

    fn apply_volumes(&self, slots: &mut [Slot], sessions: &[Session], monitor: usize) {
        let out = &self.shared.outputs[monitor];
        let out_gain = if out.muted.load(Relaxed) {
            0.0
        } else {
            out.gain.load()
        };
        for slot in slots.iter_mut().filter(|s| !s.pids.is_empty()) {
            let input = &self.shared.inputs[slot.input];
            let wanted = (input.send_gain(monitor) * out_gain).clamp(MUTE_VOLUME, 1.0);
            if slot.applied.is_some_and(|v| (v - wanted).abs() <= 1e-5) {
                continue;
            }
            // On baisse : d'abord la compensation, puis le volume ; on monte :
            // l'inverse. Le stream ne subit ainsi jamais de creux, au pire un
            // très bref excès pendant la transition.
            if slot.applied.is_none_or(|v| wanted < v) {
                input.app.volume.store(wanted);
            }
            let n = set_volume(sessions, &slot.pids, wanted);
            report(input, n, wanted);
            slot.applied = Some(wanted);
        }
    }
}

/// Règle le volume des sessions des processus `pids`. Renvoie combien ont
/// été réglées.
fn set_volume(sessions: &[Session], pids: &[u32], volume: f32) -> usize {
    sessions
        .iter()
        .filter(|s| pids.contains(&s.info.pid))
        .filter(|s| match s.set_volume(volume) {
            Ok(()) => true,
            Err(e) => {
                log::debug!("volume d'une session : {e}");
                false
            }
        })
        .count()
}

fn report(input: &InputShared, sessions: usize, volume: f32) {
    input.app.sessions.store(sessions as u32, Relaxed);
    // Sans session réglée, l'appli joue à plein volume : pas de compensation.
    input
        .app
        .volume
        .store(if sessions == 0 { 1.0 } else { volume });
}
