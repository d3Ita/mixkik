use thiserror::Error;

/// Erreurs du moteur. Elles ne remontent jamais jusqu'au son : chaque thread
/// les affiche dans l'interface puis réessaie tout seul.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("périphérique introuvable : « {0} »")]
    DeviceNotFound(String),
    #[error("application non lancée ({0})")]
    AppNotRunning(String),
    #[error("l'application s'est fermée")]
    AppExited,
    #[error("le périphérique ne répond plus")]
    DeviceStalled,
    #[error("erreur WASAPI : {0}")]
    Wasapi(#[from] wasapi::WasapiError),
    #[error("erreur Windows : {0}")]
    Windows(#[from] windows::core::Error),
}

impl EngineError {
    /// Vrai pour une absence attendue (appli fermée, câble non branché)
    /// plutôt qu'une vraie panne.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        matches!(
            self,
            Self::DeviceNotFound(_) | Self::AppNotRunning(_) | Self::AppExited
        )
    }
}
