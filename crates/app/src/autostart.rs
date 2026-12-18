//! Lancement automatique à l'ouverture de session (clé « Run » de l'utilisateur,
//! pas besoin de droits administrateur).

use anyhow::Context;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "mixkik";

fn command_line() -> anyhow::Result<String> {
    let exe = std::env::current_exe().context("chemin de l'exécutable introuvable")?;
    Ok(format!("\"{}\" --minimized", exe.display()))
}

/// Active ou désactive le lancement avec Windows.
pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .context("clé de démarrage inaccessible")?;
    if enabled {
        key.set_value(VALUE_NAME, &command_line()?)?;
    } else {
        match key.delete_value(VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Si le lancement automatique est actif mais pointe vers un ancien
/// emplacement de l'exécutable, le corrige.
pub fn refresh_if_enabled() {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_READ)
    else {
        return;
    };
    let current: Result<String, _> = key.get_value(VALUE_NAME);
    if let (Ok(current), Ok(expected)) = (current, command_line())
        && current != expected
        && let Err(e) = set_enabled(true)
    {
        log::warn!("mise à jour du lancement automatique impossible : {e}");
    }
}

/// Vrai si mixkik est inscrit au lancement avec Windows (par l'appli ou par
/// l'installateur).
pub fn is_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|key| key.get_value::<String, _>(VALUE_NAME))
        .is_ok()
}
