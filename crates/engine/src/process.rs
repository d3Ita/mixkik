//! Recherche des applications (Spotify, Discord, le jeu…) à capter.

use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Un processus en cours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe: String,
}

/// Liste les processus en cours (instantané Toolhelp).
#[must_use]
pub fn list_processes() -> Vec<ProcessEntry> {
    let mut list = Vec::new();
    // SAFETY: appels Toolhelp standard ; la structure est initialisée avec sa taille,
    // et le handle est fermé à la fin.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return list;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            list.push(ProcessEntry {
                pid: entry.th32ProcessID,
                parent_pid: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    list
}

/// Parmi les exécutables donnés (dans l'ordre de préférence), trouve le
/// premier lancé et renvoie le processus racine de son arbre : Spotify ou
/// Discord lancent plusieurs processus, et la capture Windows doit viser le
/// parent pour inclure tous ses enfants.
#[must_use]
pub fn find_app_root(processes: &[ProcessEntry], executables: &[String]) -> Option<ProcessEntry> {
    executables.iter().find_map(|exe| {
        let same = |p: &ProcessEntry| p.exe.eq_ignore_ascii_case(exe);
        processes
            .iter()
            .filter(|p| same(p))
            .find(|p| {
                !processes
                    .iter()
                    .any(|parent| parent.pid == p.parent_pid && same(parent))
            })
            .cloned()
    })
}

/// Le processus `root` et tous ses descendants.
#[must_use]
pub fn process_tree(processes: &[ProcessEntry], root: u32) -> Vec<u32> {
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for p in processes {
            // `pid != parent` : certains processus système se déclarent leur propre parent.
            if p.parent_pid == parent && p.pid != parent && !tree.contains(&p.pid) {
                tree.push(p.pid);
            }
        }
        i += 1;
    }
    tree
}

/// Vrai si le processus `pid` tourne toujours.
#[must_use]
pub fn is_alive(pid: u32) -> bool {
    // SAFETY: handle ouvert en lecture limitée puis refermé.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        alive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent_pid: u32, exe: &str) -> ProcessEntry {
        ProcessEntry {
            pid,
            parent_pid,
            exe: exe.into(),
        }
    }

    #[test]
    fn picks_root_of_process_tree() {
        let procs = vec![
            p(1, 0, "explorer.exe"),
            p(20, 10, "Spotify.exe"),
            p(10, 1, "Spotify.exe"),
            p(30, 10, "Spotify.exe"),
        ];
        let found = find_app_root(&procs, &["spotify.exe".into()]).unwrap();
        assert_eq!(found.pid, 10);
    }

    #[test]
    fn respects_preference_order() {
        let procs = vec![p(5, 1, "RocketLeague.exe"), p(6, 1, "cod.exe")];
        let exes = vec!["cod.exe".into(), "RocketLeague.exe".into()];
        assert_eq!(find_app_root(&procs, &exes).unwrap().pid, 6);
        assert!(find_app_root(&procs, &["Discord.exe".into()]).is_none());
    }

    #[test]
    fn collects_whole_tree() {
        let procs = vec![
            p(10, 1, "Discord.exe"),
            p(11, 10, "Discord.exe"),
            p(12, 11, "Discord.exe"),
            p(13, 1, "autre.exe"),
            p(14, 14, "boucle.exe"),
        ];
        let mut tree = process_tree(&procs, 10);
        tree.sort_unstable();
        assert_eq!(tree, vec![10, 11, 12]);
        assert_eq!(process_tree(&procs, 14), vec![14]);
    }

    #[test]
    fn finds_current_process() {
        let me = std::process::id();
        assert!(list_processes().iter().any(|p| p.pid == me));
        assert!(is_alive(me));
    }
}
