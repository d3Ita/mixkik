//! Priorité temps réel des threads audio (service MMCSS de Windows).

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};
use windows::core::w;

/// Tant que ce garde existe, le thread est planifié comme un thread audio
/// professionnel par Windows.
pub(crate) struct MmcssGuard(HANDLE);

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        // SAFETY: le handle vient d'AvSetMmThreadCharacteristicsW sur ce même thread.
        let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
    }
}

/// Inscrit le thread courant dans la classe MMCSS « Pro Audio ».
pub(crate) fn boost_current_thread() -> Option<MmcssGuard> {
    let mut task_index = 0u32;
    // SAFETY: chaîne constante terminée par zéro, pointeur valide vers task_index.
    match unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) } {
        Ok(h) => Some(MmcssGuard(h)),
        Err(e) => {
            log::warn!("priorité MMCSS refusée : {e}");
            None
        }
    }
}

/// Attend `total`, par petites tranches, en s'arrêtant si `stop` passe à vrai.
pub(crate) fn sleep_unless_stopped(
    stop: &std::sync::atomic::AtomicBool,
    total: std::time::Duration,
) {
    let step = std::time::Duration::from_millis(50);
    let start = std::time::Instant::now();
    while start.elapsed() < total && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(step);
    }
}
