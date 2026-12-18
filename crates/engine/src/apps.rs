//! Détection automatique des applis qui sortent du son.
//!
//! Windows ouvre une « session audio » pour chaque programme qui joue (ou
//! s'apprête à jouer) du son. mixkik les liste toutes, regroupe les
//! processus d'une même appli (Discord, Spotify et les navigateurs en lancent
//! plusieurs) et en fait une appli par exécutable. Rien n'est préréglé :
//! toute appli qui ouvre une session apparaît.

use std::collections::HashMap;

use crate::EngineError;
use crate::process::{app_root, list_processes};
use crate::sessions::{SessionInfo, scan};

/// Une appli qui a au moins une session audio ouverte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedApp {
    /// Exécutable en minuscules : sert à retenir les réglages.
    pub key: String,
    /// Exécutable tel qu'écrit sur le disque (`Discord.exe`).
    pub exe: String,
    /// Processus racine de l'appli : la capture vise tout son arbre.
    pub root: u32,
    /// Vrai si l'appli joue du son en ce moment.
    pub active: bool,
    /// Processus qui ont une session audio (pour régler leur volume).
    pub pids: Vec<u32>,
}

/// Retrouve l'appli (racine, exécutable) d'un processus.
pub type Resolved = Option<(u32, String)>;

/// Mémorise l'appli de chaque processus qui a du son : la liste complète des
/// processus de Windows est coûteuse, on ne la relit que si un nouveau
/// processus ouvre une session.
#[derive(Default)]
pub struct ProcessCache {
    map: HashMap<u32, Resolved>,
}

impl ProcessCache {
    /// Met le cache à jour pour ces processus (et oublie les autres).
    pub fn update(&mut self, pids: &[u32]) {
        self.map.retain(|pid, _| pids.contains(pid));
        if pids.iter().all(|pid| self.map.contains_key(pid)) {
            return;
        }
        let processes = list_processes();
        for &pid in pids {
            self.map.entry(pid).or_insert_with(|| {
                app_root(&processes, pid).map(|root| (root.pid, root.exe.clone()))
            });
        }
    }

    #[must_use]
    pub fn get(&self, pid: u32) -> Resolved {
        self.map.get(&pid).cloned().flatten()
    }
}

/// Regroupe les sessions par appli. `own_pid` (mixkik lui-même) est ignoré.
/// L'ordre suit la première apparition dans `sessions`.
#[must_use]
pub fn group(
    sessions: &[SessionInfo],
    resolve: impl Fn(u32) -> Resolved,
    own_pid: u32,
) -> Vec<DetectedApp> {
    let mut apps: Vec<DetectedApp> = Vec::new();
    for session in sessions {
        if session.pid == 0 || session.pid == own_pid {
            continue;
        }
        let Some((root, exe)) = resolve(session.pid) else {
            continue; // processus déjà terminé
        };
        if root == own_pid {
            continue;
        }
        let key = mixkik_config::app_key(&exe);
        match apps.iter_mut().find(|a| a.key == key) {
            Some(app) => {
                app.active |= session.active;
                if !app.pids.contains(&session.pid) {
                    app.pids.push(session.pid);
                }
            }
            None => apps.push(DetectedApp {
                key,
                exe,
                root,
                active: session.active,
                pids: vec![session.pid],
            }),
        }
    }
    apps
}

/// Les applis qui ont une session audio ouverte en ce moment.
pub fn detect() -> Result<Vec<DetectedApp>, EngineError> {
    let sessions = scan()?;
    let processes = list_processes();
    let resolve = |pid| app_root(&processes, pid).map(|r| (r.pid, r.exe.clone()));
    Ok(group(&sessions, resolve, std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::ProcessEntry;

    fn p(pid: u32, parent_pid: u32, exe: &str) -> ProcessEntry {
        ProcessEntry {
            pid,
            parent_pid,
            exe: exe.into(),
        }
    }

    fn s(pid: u32, active: bool) -> SessionInfo {
        SessionInfo { pid, active }
    }

    #[test]
    fn one_app_per_executable_even_with_many_processes() {
        let procs = vec![
            p(1, 0, "explorer.exe"),
            p(10, 1, "Discord.exe"),
            p(11, 10, "Discord.exe"),
            p(20, 1, "chrome.exe"),
            p(21, 20, "chrome.exe"),
            p(22, 20, "chrome.exe"),
            p(30, 1, "mixkik.exe"),
        ];
        let sessions = [
            s(11, false),
            s(21, false),
            s(22, true),
            s(30, true),
            s(0, true),
            s(99, true),
        ];
        let resolve = |pid| app_root(&procs, pid).map(|r| (r.pid, r.exe.clone()));
        let apps = group(&sessions, resolve, 30);
        assert_eq!(
            apps.len(),
            2,
            "mixkik, sons système et processus fini ignorés"
        );
        assert_eq!(apps[0].key, "discord.exe");
        assert_eq!(apps[0].root, 10);
        assert!(!apps[0].active);
        assert_eq!(apps[1].exe, "chrome.exe");
        assert_eq!(apps[1].root, 20);
        assert!(apps[1].active, "actif si une de ses sessions joue");
        assert_eq!(apps[1].pids, vec![21, 22]);
    }

    #[test]
    fn detects_on_this_machine_without_error() {
        assert!(detect().is_ok());
    }
}
