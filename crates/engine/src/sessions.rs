//! Sessions audio de Windows : liste des programmes qui ont du son ouvert,
//! et volume de chacun dans le casque.
//!
//! Une appli joue directement sur sa sortie habituelle. Pour régler son
//! volume dans le casque, mixkik règle le volume de ses sessions audio, comme
//! le mélangeur de volume de Windows.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, Interface};

use crate::EngineError;
use crate::devices::init_com;

/// Identifie les changements de volume faits par mixkik.
const EVENT_CONTEXT: GUID = GUID::from_u128(0x6d69_786b_696b_4000_8000_7365_7373_696f);
/// Les sorties audio (casque branché, câble virtuel installé…) sont
/// relistées à ce rythme.
const DEVICES_REFRESH: Duration = Duration::from_secs(10);

/// Une session audio ouverte par un programme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub pid: u32,
    /// Vrai si le programme joue du son en ce moment.
    pub active: bool,
}

/// Une session audio, avec de quoi régler son volume sans la rechercher.
pub struct Session {
    pub info: SessionInfo,
    volume: ISimpleAudioVolume,
}

impl Session {
    /// Règle le volume (0 → 1) et enlève une éventuelle coupure ; ne touche
    /// à rien si c'est déjà la bonne valeur.
    pub fn set_volume(&self, volume: f32) -> Result<(), EngineError> {
        let volume = volume.clamp(0.0, 1.0);
        // SAFETY: interface valide tant que `self` existe ; contexte constant.
        unsafe {
            if (self.volume.GetMasterVolume()? - volume).abs() > 1e-4 {
                self.volume.SetMasterVolume(volume, &EVENT_CONTEXT)?;
            }
            if self.volume.GetMute()?.as_bool() {
                self.volume.SetMute(false, &EVENT_CONTEXT)?;
            }
        }
        Ok(())
    }

    /// Volume actuel (0 → 1).
    pub fn volume(&self) -> Result<f32, EngineError> {
        // SAFETY: interface valide tant que `self` existe.
        Ok(unsafe { self.volume.GetMasterVolume()? })
    }
}

/// Garde les gestionnaires de sessions de chaque sortie, pour lister les
/// sessions souvent sans tout reconstruire. À utiliser depuis un seul thread.
#[derive(Default)]
pub struct SessionWatcher {
    managers: Vec<IAudioSessionManager2>,
    listed: Option<Instant>,
}

impl SessionWatcher {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Toutes les sessions ouvertes sur les sorties actives, sauf les sons
    /// système de Windows et les sessions fermées.
    pub fn scan(&mut self) -> Result<Vec<Session>, EngineError> {
        if self.listed.is_none_or(|t| t.elapsed() >= DEVICES_REFRESH) {
            self.managers = list_managers()?;
            self.listed = Some(Instant::now());
        }
        let mut list = Vec::new();
        for manager in &self.managers {
            if let Err(e) = collect(manager, &mut list) {
                // Sortie débranchée : on relistera tout la prochaine fois.
                self.listed = None;
                log::debug!("sessions d'une sortie illisibles : {e}");
            }
        }
        Ok(list)
    }
}

fn list_managers() -> Result<Vec<IAudioSessionManager2>, EngineError> {
    init_com();
    let mut managers = Vec::new();
    // SAFETY: appels COM standard sur des interfaces obtenues juste avant.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in 0..devices.GetCount()? {
            if let Ok(manager) = devices
                .Item(d)?
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
            {
                managers.push(manager);
            }
        }
    }
    Ok(managers)
}

fn collect(manager: &IAudioSessionManager2, list: &mut Vec<Session>) -> windows::core::Result<()> {
    // SAFETY: appels COM standard sur des interfaces obtenues juste avant.
    unsafe {
        let sessions = manager.GetSessionEnumerator()?;
        for s in 0..sessions.GetCount()? {
            let Ok(control) = sessions
                .GetSession(s)
                .and_then(|c| c.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            if control.IsSystemSoundsSession() == S_OK {
                continue;
            }
            let (Ok(pid), Ok(state)) = (control.GetProcessId(), control.GetState()) else {
                continue;
            };
            if state == AudioSessionStateExpired {
                continue;
            }
            list.push(Session {
                info: SessionInfo {
                    pid,
                    active: state == AudioSessionStateActive,
                },
                volume: control.cast()?,
            });
        }
    }
    Ok(())
}

/// Liste ponctuelle des sessions ouvertes (sans garder de veilleur).
pub fn scan() -> Result<Vec<SessionInfo>, EngineError> {
    Ok(SessionWatcher::new()
        .scan()?
        .iter()
        .map(|s| s.info)
        .collect())
}

/// Règle le volume (0 → 1) de toutes les sessions des processus `pids`.
/// Renvoie le nombre de sessions trouvées.
pub fn apply(pids: &[u32], volume: f32) -> Result<usize, EngineError> {
    let mut found = 0;
    for session in SessionWatcher::new().scan()? {
        if pids.contains(&session.info.pid) {
            session.set_volume(volume)?;
            found += 1;
        }
    }
    Ok(found)
}

/// Volume actuel de chaque session des processus `pids`.
pub fn volumes(pids: &[u32]) -> Result<Vec<f32>, EngineError> {
    SessionWatcher::new()
        .scan()?
        .iter()
        .filter(|s| pids.contains(&s.info.pid))
        .map(Session::volume)
        .collect()
}
