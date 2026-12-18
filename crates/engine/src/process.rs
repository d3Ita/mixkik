//! Processus Windows : liste, arbre parent/enfants, nom lisible.

use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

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

/// Le processus racine de l'appli à laquelle appartient `pid`. Beaucoup
/// d'applis (Discord, Spotify, les navigateurs…) lancent plusieurs processus
/// du même nom : on remonte les parents tant que l'exécutable est le même.
#[must_use]
pub fn app_root(processes: &[ProcessEntry], pid: u32) -> Option<&ProcessEntry> {
    let mut current = processes.iter().find(|p| p.pid == pid)?;
    // Borne de sécurité contre une boucle parent/enfant.
    for _ in 0..64 {
        let parent = processes.iter().find(|p| {
            p.pid == current.parent_pid
                && p.pid != current.pid
                && p.exe.eq_ignore_ascii_case(&current.exe)
        });
        match parent {
            Some(parent) => current = parent,
            None => break,
        }
    }
    Some(current)
}

/// Chemin complet de l'exécutable d'un processus.
#[must_use]
pub fn image_path(pid: u32) -> Option<String> {
    // SAFETY: handle ouvert en lecture limitée puis refermé ; le tampon et
    // sa taille sont cohérents.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Description d'un exécutable (« Discord », « Google Chrome »…), lue dans
/// ses informations de version.
#[must_use]
pub fn file_description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: le bloc de version est lu dans un tampon de la taille annoncée
    // par Windows ; les pointeurs renvoyés par VerQueryValueW pointent dans
    // ce tampon, qui vit jusqu'à la fin de la fonction.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;

        let query = |sub: &str| -> Option<(*const u8, usize)> {
            let sub = HSTRING::from(sub);
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(sub.as_ptr()),
                &mut ptr,
                &mut len,
            )
            .as_bool()
            .then_some((ptr as *const u8, len as usize))
            .filter(|(p, l)| !p.is_null() && *l > 0)
        };

        let mut languages = Vec::new();
        if let Some((ptr, len)) = query("\\VarFileInfo\\Translation") {
            let words = std::slice::from_raw_parts(ptr.cast::<u16>(), len / 2);
            for [lang, codepage] in words.as_chunks::<2>().0 {
                languages.push(format!("{lang:04x}{codepage:04x}"));
            }
        }
        languages.extend(["040904b0".into(), "040904e4".into(), "000004b0".into()]);
        languages.into_iter().find_map(|lang| {
            let (ptr, len) = query(&format!("\\StringFileInfo\\{lang}\\FileDescription"))?;
            // `len` compte les caractères, zéro final compris.
            let text = std::slice::from_raw_parts(ptr.cast::<u16>(), len);
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            let text = String::from_utf16_lossy(&text[..end]).trim().to_string();
            (!text.is_empty()).then_some(text)
        })
    }
}

/// Nom lisible d'une appli : la description de son exécutable, sinon son
/// nom de fichier sans « .exe ».
#[must_use]
pub fn display_name(pid: u32, exe: &str) -> String {
    image_path(pid)
        .and_then(|path| file_description(&path))
        .unwrap_or_else(|| {
            exe.strip_suffix(".exe")
                .or_else(|| exe.strip_suffix(".EXE"))
                .unwrap_or(exe)
                .to_string()
        })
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
    fn climbs_to_app_root_but_not_past_other_programs() {
        let procs = vec![
            p(1, 0, "explorer.exe"),
            p(10, 1, "Discord.exe"),
            p(11, 10, "Discord.exe"),
            p(12, 11, "Discord.exe"),
            p(20, 1, "steam.exe"),
            p(21, 20, "cod.exe"),
        ];
        assert_eq!(app_root(&procs, 12).unwrap().pid, 10);
        assert_eq!(
            app_root(&procs, 21).unwrap().pid,
            21,
            "le lanceur n'est pas inclus"
        );
        assert!(app_root(&procs, 99).is_none());
    }

    #[test]
    fn describes_current_executable() {
        let path = image_path(std::process::id()).unwrap();
        assert!(path.to_lowercase().ends_with(".exe"));
        // Les tests n'ont pas d'informations de version : on retombe sur le nom.
        let name = display_name(std::process::id(), "test.exe");
        assert!(!name.is_empty());
    }

    #[test]
    fn finds_current_process() {
        let me = std::process::id();
        assert!(list_processes().iter().any(|p| p.pid == me));
        assert!(is_alive(me));
    }
}
