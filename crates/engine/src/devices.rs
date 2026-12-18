//! Liste et recherche des périphériques audio.

use crate::EngineError;
use wasapi::{Device, DeviceEnumerator, Direction};

pub use wasapi::Direction as DeviceDirection;

/// Un périphérique tel que Windows le présente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Nom affiché, par ex. « Microphone (fifine Microphone) ».
    pub name: String,
    pub is_default: bool,
}

/// Initialise COM pour le thread courant (sans effet s'il l'est déjà).
pub(crate) fn init_com() {
    // Un thread d'interface est souvent déjà en mode STA : l'erreur
    // RPC_E_CHANGED_MODE est alors normale et COM reste utilisable.
    let _ = wasapi::initialize_mta();
}

/// Liste les périphériques actifs dans une direction (lecture ou enregistrement).
pub fn list_devices(direction: Direction) -> Result<Vec<DeviceInfo>, EngineError> {
    init_com();
    let enumerator = DeviceEnumerator::new()?;
    let default_name = enumerator
        .get_default_device(direction)
        .and_then(|d| d.get_friendlyname())
        .ok();
    let collection = enumerator.get_device_collection(direction)?;
    let mut list = Vec::new();
    for device in &collection {
        let name = device?.get_friendlyname()?;
        list.push(DeviceInfo {
            is_default: default_name.as_deref() == Some(name.as_str()),
            name,
        });
    }
    list.sort_by_key(|d| d.name.to_lowercase());
    Ok(list)
}

/// Choisit, parmi des noms, celui qui correspond au motif : nom exact d'abord,
/// sinon premier nom qui contient le motif (sans tenir compte des majuscules).
#[must_use]
pub fn match_name<'a>(names: &'a [String], pattern: &str) -> Option<&'a str> {
    let p = pattern.trim().to_lowercase();
    if p.is_empty() {
        return None;
    }
    names
        .iter()
        .find(|n| n.to_lowercase() == p)
        .or_else(|| names.iter().find(|n| n.to_lowercase().contains(&p)))
        .map(String::as_str)
}

/// Trouve un périphérique par motif de nom ; `None` = périphérique par défaut.
pub(crate) fn find_device(
    direction: Direction,
    pattern: Option<&str>,
) -> Result<(Device, String), EngineError> {
    init_com();
    let enumerator = DeviceEnumerator::new()?;
    let Some(pattern) = pattern.filter(|p| !p.trim().is_empty()) else {
        let device = enumerator.get_default_device(direction)?;
        let name = device.get_friendlyname()?;
        return Ok((device, name));
    };
    let collection = enumerator.get_device_collection(direction)?;
    let mut devices = Vec::new();
    let mut names = Vec::new();
    for device in &collection {
        let device = device?;
        names.push(device.get_friendlyname()?);
        devices.push(device);
    }
    let chosen = match_name(&names, pattern)
        .ok_or_else(|| EngineError::DeviceNotFound(pattern.to_string()))?
        .to_string();
    let index = names.iter().position(|n| *n == chosen).unwrap_or_default();
    Ok((devices.swap_remove(index), chosen))
}

#[cfg(test)]
mod tests {
    use super::match_name;

    #[test]
    fn exact_name_wins_over_substring() {
        let names = vec![
            "CABLE Input 16ch (VB-Audio Virtual Cable)".to_string(),
            "CABLE Input (VB-Audio Virtual Cable)".to_string(),
        ];
        assert_eq!(
            match_name(&names, "cable input (vb-audio virtual cable)"),
            Some("CABLE Input (VB-Audio Virtual Cable)")
        );
        assert_eq!(
            match_name(&names, "CABLE Input"),
            Some("CABLE Input 16ch (VB-Audio Virtual Cable)")
        );
        assert_eq!(match_name(&names, "fifine"), None);
        assert_eq!(match_name(&names, "  "), None);
    }
}
