//! Volume des applis dans le casque, par les sessions audio de Windows.
//!
//! Une appli (jeu, Discord, Spotify…) joue directement sur sa sortie
//! habituelle. Pour régler son volume dans le casque, mixkik règle le volume
//! de ses sessions audio, comme le mélangeur de volume de Windows. La capture
//! pour le stream se fait avant ce réglage : baisser une appli dans le casque
//! ne la baisse pas dans le stream.

use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, Interface};

use crate::EngineError;
use crate::devices::init_com;

/// Identifie les changements de volume faits par mixkik.
const EVENT_CONTEXT: GUID = GUID::from_u128(0x6d69_786b_696b_4000_8000_7365_7373_696f);

/// Règle volume (0 → 1) et coupure de toutes les sessions audio des
/// processus `pids`, sur toutes les sorties. Renvoie le nombre de sessions
/// trouvées. Ne touche une session que si sa valeur change.
pub fn apply(pids: &[u32], volume: f32, muted: bool) -> Result<usize, EngineError> {
    let volume = volume.clamp(0.0, 1.0);
    for_each_session(pids, |simple| {
        // SAFETY: interface valide pendant l'appel ; contexte constant.
        unsafe {
            if (simple.GetMasterVolume()? - volume).abs() > 1e-4 {
                simple.SetMasterVolume(volume, &EVENT_CONTEXT)?;
            }
            if simple.GetMute()?.as_bool() != muted {
                simple.SetMute(muted, &EVENT_CONTEXT)?;
            }
        }
        Ok(())
    })
}

/// Volume Windows actuel de chaque session audio des processus `pids`.
pub fn volumes(pids: &[u32]) -> Result<Vec<f32>, EngineError> {
    let mut out = Vec::new();
    for_each_session(pids, |simple| {
        // SAFETY: interface valide pendant l'appel.
        out.push(unsafe { simple.GetMasterVolume()? });
        Ok(())
    })?;
    Ok(out)
}

/// Appelle `f` pour chaque session audio des processus `pids`, sur toutes
/// les sorties actives. Renvoie le nombre de sessions trouvées.
fn for_each_session(
    pids: &[u32],
    mut f: impl FnMut(&ISimpleAudioVolume) -> windows::core::Result<()>,
) -> Result<usize, EngineError> {
    init_com();
    let mut found = 0;
    // SAFETY: appels COM standard sur des interfaces obtenues juste avant ;
    // les pointeurs passés sont valides pendant l'appel.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in 0..devices.GetCount()? {
            let Ok(manager) = devices
                .Item(d)?
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
            else {
                continue;
            };
            let sessions = manager.GetSessionEnumerator()?;
            for s in 0..sessions.GetCount()? {
                let control = sessions.GetSession(s)?;
                let Ok(pid) = control
                    .cast::<IAudioSessionControl2>()
                    .and_then(|c| c.GetProcessId())
                else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                f(&control.cast()?)?;
                found += 1;
            }
        }
    }
    Ok(found)
}
