//! Thread de contrôle (pas temps réel) : règle le volume Windows des applis
//! pour le casque.
//!
//! Toutes les 150 ms, pour chaque entrée « appli » :
//! 1. calcule le volume voulu dans le casque (fader × envoi casque × fader casque) ;
//! 2. l'applique aux sessions audio Windows de l'appli si besoin ;
//! 3. publie ce volume pour que le thread de capture le compense, afin que le
//!    stream reste au même niveau.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use mixkik_config::Source;

use crate::process::{ProcessEntry, find_app_root, list_processes, process_tree};
use crate::rt::sleep_unless_stopped;
use crate::sessions;
use crate::shared::EngineShared;

const TICK: Duration = Duration::from_millis(150);
/// Les applis ouvrent parfois leurs sessions audio après coup : on
/// réapplique le volume de temps en temps même s'il n'a pas changé.
const REFRESH: Duration = Duration::from_secs(2);
/// Volume Windows utilisé pour « couper » une appli dans le casque. Pas
/// zéro : la capture du stream doit continuer (elle est compensée).
pub(crate) const MUTE_VOLUME: f32 = 1e-4;

struct AppInput {
    index: usize,
    executables: Vec<String>,
    applied: Option<f32>,
    tree: Vec<u32>,
}

pub(crate) struct ControlWorker {
    pub shared: Arc<EngineShared>,
    pub stop: Arc<AtomicBool>,
    pub sources: Vec<Source>,
}

impl ControlWorker {
    pub fn run(self) {
        let Some(monitor) = self.shared.outputs.iter().position(|o| o.monitor) else {
            return;
        };
        let mut apps: Vec<AppInput> = self
            .sources
            .iter()
            .enumerate()
            .filter_map(|(index, s)| match s {
                Source::Apps { executables } => Some(AppInput {
                    index,
                    executables: executables.clone(),
                    applied: None,
                    tree: Vec::new(),
                }),
                Source::Device { .. } => None,
            })
            .collect();
        if apps.is_empty() {
            return;
        }

        let mut last_refresh = Instant::now() - REFRESH;
        let mut processes: Vec<ProcessEntry> = Vec::new();
        while !self.stop.load(Relaxed) {
            let refresh = last_refresh.elapsed() >= REFRESH;
            if refresh {
                last_refresh = Instant::now();
                processes = list_processes();
            }
            let out = &self.shared.outputs[monitor];
            let out_gain = if out.muted.load(Relaxed) {
                0.0
            } else {
                out.gain.load()
            };
            for app in &mut apps {
                let input = &self.shared.inputs[app.index];
                let wanted = (input.send_gain(monitor) * out_gain).clamp(MUTE_VOLUME, 1.0);
                let changed = app.applied.is_none_or(|v| (v - wanted).abs() > 1e-5);
                if !changed && !refresh {
                    continue;
                }
                if refresh {
                    app.tree = find_app_root(&processes, &app.executables)
                        .map(|root| process_tree(&processes, root.pid))
                        .unwrap_or_default();
                }
                if app.tree.is_empty() {
                    input.app_sessions.store(0, Relaxed);
                    app.applied = None;
                    continue;
                }
                apply(input, &app.tree, wanted, &mut app.applied);
            }
            sleep_unless_stopped(&self.stop, TICK);
        }

        // En quittant, les applis retrouvent leur volume normal.
        for app in &apps {
            if !app.tree.is_empty() {
                let _ = sessions::apply(&app.tree, 1.0, false);
            }
            self.shared.inputs[app.index].app_volume.store(1.0);
        }
    }
}

fn apply(input: &crate::shared::InputShared, tree: &[u32], volume: f32, applied: &mut Option<f32>) {
    // On baisse : d'abord la compensation, puis le volume ; on monte :
    // l'inverse. Le stream ne subit ainsi jamais de creux, au pire un très
    // bref excès pendant la transition.
    let lowering = applied.is_none_or(|v| volume < v);
    if lowering {
        input.app_volume.store(volume);
    }
    match sessions::apply(tree, volume, false) {
        Ok(n) => {
            input.app_sessions.store(n as u32, Relaxed);
            *applied = Some(volume);
            input.app_volume.store(if n == 0 { 1.0 } else { volume });
        }
        Err(e) => {
            log::warn!("volume de « {} » : {e}", input.name);
            *applied = None;
        }
    }
}
