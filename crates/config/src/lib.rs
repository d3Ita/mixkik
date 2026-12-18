//! Réglages de mixkik.
//!
//! Tout est stocké dans un seul fichier TOML lisible à la main :
//! `%APPDATA%\mixkik\config.toml`. Un champ absent prend sa valeur par
//! défaut, et les valeurs hors limites sont ramenées dans les limites :
//! un fichier abîmé ne peut pas planter l'application.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use mixkik_dsp::{CompressorParams, Eq3Params, GateParams, LimiterParams, MicChainParams};
use serde::{Deserialize, Serialize};

/// Version du format de fichier.
pub const CONFIG_VERSION: u32 = 3;
/// Nom du fichier de réglages.
pub const FILE_NAME: &str = "config.toml";

/// Erreurs de lecture ou d'écriture des réglages.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("impossible de lire ou d'écrire {path} : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("fichier de réglages invalide : {0}")]
    Parse(#[from] toml::de::Error),
    #[error("impossible d'écrire les réglages : {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("dossier de réglages introuvable (variable APPDATA absente ?)")]
    NoConfigDir,
}

/// L'ensemble des réglages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub general: General,
    /// Effets appliqués aux entrées marquées `effects = true` (le micro).
    pub mic_effects: MicChainParams,
    /// Entrées périphériques (le micro…). Les applis, elles, sont détectées
    /// toutes seules et n'ont pas besoin d'être déclarées.
    pub inputs: Vec<Input>,
    /// Réglages retenus pour les applis que l'utilisateur a touchées.
    pub apps: Vec<AppSettings>,
    pub outputs: Vec<Output>,
}

/// Réglages généraux.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// Lancer mixkik à l'ouverture de session Windows.
    pub start_with_windows: bool,
    /// Démarrer caché dans la zone de notification.
    pub start_minimized: bool,
    /// Fréquence d'échantillonnage interne (Hz).
    pub sample_rate: u32,
    /// Réserve entre entrées et sorties, en ms. Plus bas = moins de latence,
    /// plus haut = plus de marge contre les craquements.
    pub buffer_ms: u32,
}

impl Default for General {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            sample_rate: 48_000,
            buffer_ms: 20,
        }
    }
}

/// D'où vient le son d'une entrée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    /// Un périphérique d'enregistrement (micro…). `name` est un morceau du
    /// nom affiché par Windows, sans tenir compte des majuscules.
    /// `None` = périphérique d'enregistrement par défaut.
    Device { name: Option<String> },
    /// Ancien format (versions 1 et 2) : applis déclarées à la main. Lu
    /// seulement pour migrer vers [`AppSettings`].
    Apps { executables: Vec<String> },
}

/// Réglages retenus pour une appli détectée, repérée par son exécutable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Nom de l'exécutable, en minuscules (ex. `discord.exe`).
    pub app: String,
    pub gain_db: f32,
    pub muted: bool,
    #[serde(deserialize_with = "deserialize_sends")]
    pub sends: Vec<Send>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            app: String::new(),
            gain_db: 0.0,
            muted: false,
            sends: Vec::new(),
        }
    }
}

impl AppSettings {
    /// Envoi vers la sortie `output_id`, s'il existe.
    #[must_use]
    pub fn send(&self, output_id: &str) -> Option<&Send> {
        self.sends.iter().find(|s| s.output == output_id)
    }
}

/// Clé d'une appli : son exécutable en minuscules.
#[must_use]
pub fn app_key(exe: &str) -> String {
    exe.trim().to_lowercase()
}

/// Une tranche d'entrée du mixeur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    pub name: String,
    pub source: Source,
    /// Volume en dB (fader).
    pub gain_db: f32,
    pub muted: bool,
    /// Passer cette entrée dans la chaîne d'effets micro.
    pub effects: bool,
    /// Envois vers chaque sortie (un par sortie après validation).
    #[serde(deserialize_with = "deserialize_sends")]
    pub sends: Vec<Send>,
}

/// Envoi d'une entrée vers une sortie, avec son propre niveau.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Send {
    /// Identifiant de la sortie.
    pub output: String,
    pub enabled: bool,
    /// Niveau de l'envoi en dB, ajouté au fader de l'entrée.
    pub gain_db: f32,
}

impl Default for Send {
    fn default() -> Self {
        Self {
            output: String::new(),
            enabled: false,
            gain_db: 0.0,
        }
    }
}

impl Send {
    /// Envoi actif à 0 dB.
    #[must_use]
    pub fn on(output: &str) -> Self {
        Self {
            output: output.into(),
            enabled: true,
            gain_db: 0.0,
        }
    }
}

/// Accepte l'ancien format (`sends = ["stream"]`) et le nouveau (tables).
fn deserialize_sends<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Send>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Repr {
        Id(String),
        Full(Send),
    }
    Ok(Vec::<Repr>::deserialize(d)?
        .into_iter()
        .map(|r| match r {
            Repr::Id(id) => Send::on(&id),
            Repr::Full(s) => s,
        })
        .collect())
}

impl Input {
    /// Envoi vers la sortie `output_id`, s'il existe.
    #[must_use]
    pub fn send(&self, output_id: &str) -> Option<&Send> {
        self.sends.iter().find(|s| s.output == output_id)
    }

    /// Vrai si le son vient d'applis (et non d'un périphérique).
    #[must_use]
    pub fn is_app(&self) -> bool {
        matches!(self.source, Source::Apps { .. })
    }
}

impl Default for Input {
    fn default() -> Self {
        Self {
            name: "Entrée".into(),
            source: Source::Device { name: None },
            gain_db: 0.0,
            muted: false,
            effects: false,
            sends: Vec::new(),
        }
    }
}

/// Une sortie (bus) du mixeur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    /// Identifiant court et stable, utilisé par `Input::sends`.
    pub id: String,
    pub name: String,
    /// Morceau du nom du périphérique de lecture ; `None` = sortie par défaut.
    pub device: Option<String>,
    pub gain_db: f32,
    pub muted: bool,
    /// Sortie d'écoute (le casque). Les applis y jouent directement : leur
    /// niveau y est réglé par le volume Windows de l'appli, pas par un mixage.
    pub monitor: bool,
}

impl Default for Output {
    fn default() -> Self {
        Self {
            id: "sortie".into(),
            name: "Sortie".into(),
            device: None,
            gain_db: 0.0,
            muted: false,
            monitor: false,
        }
    }
}

/// Identifiant de la sortie casque par défaut.
pub const OUTPUT_HEADPHONES: &str = "casque";
/// Identifiant de la sortie stream par défaut.
pub const OUTPUT_STREAM: &str = "stream";

impl Default for Config {
    fn default() -> Self {
        let mut config = Self {
            version: CONFIG_VERSION,
            general: General::default(),
            mic_effects: MicChainParams::default(),
            inputs: vec![Input {
                name: "Micro".into(),
                // Le micro choisi dans Windows ; modifiable dans Réglages.
                source: Source::Device { name: None },
                effects: true,
                sends: vec![Send::on(OUTPUT_STREAM)],
                ..Input::default()
            }],
            apps: Vec::new(),
            outputs: vec![
                Output {
                    id: OUTPUT_HEADPHONES.into(),
                    name: "Casque".into(),
                    device: None,
                    monitor: true,
                    ..Output::default()
                },
                Output {
                    id: OUTPUT_STREAM.into(),
                    name: "Stream (OBS)".into(),
                    device: Some("CABLE Input".into()),
                    ..Output::default()
                },
            ],
        };
        config.sanitize();
        config
    }
}

impl Config {
    /// Lit des réglages depuis du texte TOML, puis les valide.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let mut config: Config = toml::from_str(text)?;
        if config.version < 2 {
            config.migrate_v1();
        }
        if config.version < 3 {
            config.migrate_v2();
        }
        config.sanitize();
        Ok(config)
    }

    /// Écrit les réglages en TOML.
    pub fn to_toml(&self) -> Result<String, ConfigError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Format 1 : pas de sortie d'écoute, et les applis jouaient toujours
    /// dans le casque. On garde ce comportement.
    fn migrate_v1(&mut self) {
        if !self.outputs.iter().any(|o| o.monitor)
            && let Some(o) = self.outputs.iter_mut().find(|o| o.id == OUTPUT_HEADPHONES)
        {
            o.monitor = true;
        }
        let monitor = self
            .outputs
            .iter()
            .find(|o| o.monitor)
            .map(|o| o.id.clone());
        if let Some(monitor) = monitor {
            for i in self.inputs.iter_mut().filter(|i| i.is_app()) {
                i.sends.retain(|s| s.output != monitor);
                i.sends.push(Send::on(&monitor));
            }
        }
    }

    /// Format 2 : applis déclarées comme entrées. Elles sont maintenant
    /// détectées seules ; on garde leurs réglages, exécutable par exécutable.
    fn migrate_v2(&mut self) {
        for input in &self.inputs {
            if let Source::Apps { executables } = &input.source {
                for exe in executables {
                    self.apps.push(AppSettings {
                        app: app_key(exe),
                        gain_db: input.gain_db,
                        muted: input.muted,
                        sends: input.sends.clone(),
                    });
                }
            }
        }
        self.inputs.retain(|i| !i.is_app());
    }

    /// Réglages d'une appli : ceux retenus, sinon ceux d'une appli jamais
    /// touchée (audible dans le casque comme d'habitude, rien vers les
    /// autres sorties tant que l'utilisateur ne l'a pas décidé).
    #[must_use]
    pub fn app_settings(&self, key: &str) -> AppSettings {
        self.apps
            .iter()
            .find(|a| a.app == key)
            .cloned()
            .unwrap_or_else(|| self.new_app(key))
    }

    fn new_app(&self, key: &str) -> AppSettings {
        AppSettings {
            app: key.into(),
            sends: self
                .outputs
                .iter()
                .map(|o| Send {
                    output: o.id.clone(),
                    enabled: o.monitor,
                    gain_db: 0.0,
                })
                .collect(),
            ..AppSettings::default()
        }
    }

    /// Retient les réglages d'une appli (remplace les précédents).
    pub fn remember_app(&mut self, settings: AppSettings) {
        match self.apps.iter_mut().find(|a| a.app == settings.app) {
            Some(a) => *a = settings,
            None => self.apps.push(settings),
        }
    }

    /// Oublie une appli : elle reprendra les réglages de départ.
    pub fn forget_app(&mut self, key: &str) {
        self.apps.retain(|a| a.app != key);
    }

    /// Ramène toutes les valeurs dans des limites raisonnables et répare les
    /// incohérences (identifiants en double, envois vers une sortie inconnue).
    pub fn sanitize(&mut self) {
        self.version = CONFIG_VERSION;
        let g = &mut self.general;
        g.sample_rate = match g.sample_rate {
            44_100 | 48_000 | 96_000 => g.sample_rate,
            _ => 48_000,
        };
        g.buffer_ms = g.buffer_ms.clamp(5, 200);

        let m = &mut self.mic_effects;
        m.input_gain_db = clamp(m.input_gain_db, -24.0, 24.0, 0.0);
        let gate = &mut m.gate;
        gate.threshold_db = clamp(gate.threshold_db, -90.0, 0.0, -45.0);
        gate.range_db = clamp(gate.range_db, -100.0, 0.0, -80.0);
        gate.attack_ms = clamp(gate.attack_ms, 0.0, 100.0, 1.0);
        gate.hold_ms = clamp(gate.hold_ms, 0.0, 2_000.0, 150.0);
        gate.release_ms = clamp(gate.release_ms, 1.0, 2_000.0, 120.0);
        let eq = &mut m.eq;
        eq.low_gain_db = clamp(eq.low_gain_db, -15.0, 15.0, 0.0);
        eq.low_freq = clamp(eq.low_freq, 20.0, 500.0, 120.0);
        eq.mid_gain_db = clamp(eq.mid_gain_db, -15.0, 15.0, 0.0);
        eq.mid_freq = clamp(eq.mid_freq, 200.0, 5_000.0, 1_000.0);
        eq.mid_q = clamp(eq.mid_q, 0.1, 10.0, 0.8);
        eq.high_gain_db = clamp(eq.high_gain_db, -15.0, 15.0, 0.0);
        eq.high_freq = clamp(eq.high_freq, 2_000.0, 20_000.0, 8_000.0);
        let c = &mut m.compressor;
        c.threshold_db = clamp(c.threshold_db, -60.0, 0.0, -20.0);
        c.ratio = clamp(c.ratio, 1.0, 20.0, 3.0);
        c.knee_db = clamp(c.knee_db, 0.0, 24.0, 6.0);
        c.attack_ms = clamp(c.attack_ms, 0.0, 200.0, 5.0);
        c.release_ms = clamp(c.release_ms, 1.0, 2_000.0, 100.0);
        c.makeup_db = clamp(c.makeup_db, 0.0, 24.0, 4.0);
        let l = &mut m.limiter;
        l.ceiling_db = clamp(l.ceiling_db, -20.0, 0.0, -1.0);
        l.release_ms = clamp(l.release_ms, 1.0, 1_000.0, 60.0);

        let mut seen = Vec::new();
        self.outputs.retain(|o| {
            let new = !o.id.is_empty() && !seen.contains(&o.id);
            seen.push(o.id.clone());
            new
        });
        let mut has_monitor = false;
        for o in &mut self.outputs {
            o.gain_db = clamp(o.gain_db, -60.0, 12.0, 0.0);
            // Une seule sortie d'écoute.
            o.monitor &= !has_monitor;
            has_monitor |= o.monitor;
        }
        self.inputs.retain(|i| !i.is_app());
        for i in &mut self.inputs {
            i.gain_db = clamp(i.gain_db, -60.0, 12.0, 0.0);
            i.sends = normalize_sends(&self.outputs, &i.sends);
        }
        let mut seen = Vec::new();
        self.apps.retain_mut(|a| {
            a.app = app_key(&a.app);
            let new = !a.app.is_empty() && !seen.contains(&a.app);
            seen.push(a.app.clone());
            new
        });
        for a in &mut self.apps {
            a.gain_db = clamp(a.gain_db, -60.0, 12.0, 0.0);
            a.sends = normalize_sends(&self.outputs, &a.sends);
        }
    }

    /// Indique si l'entrée `input` est envoyée vers la sortie `output_id`.
    #[must_use]
    pub fn sends_to(input: &Input, output_id: &str) -> bool {
        input.send(output_id).is_some_and(|s| s.enabled)
    }

    /// Chemin du fichier de réglages : `%APPDATA%\mixkik\config.toml`.
    pub fn default_path() -> Result<PathBuf, ConfigError> {
        directories::ProjectDirs::from("", "", "mixkik")
            .map(|d| d.config_dir().join(FILE_NAME))
            .ok_or(ConfigError::NoConfigDir)
    }

    /// Charge les réglages. Fichier absent → réglages par défaut. Fichier
    /// illisible → il est mis de côté (`.toml.bak`) et on repart des défauts.
    #[must_use]
    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => match Self::from_toml(&text) {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("{e} — réglages par défaut utilisés");
                    let backup = path.with_extension("toml.bak");
                    if let Err(e) = fs::rename(path, &backup) {
                        log::warn!("sauvegarde de l'ancien fichier impossible : {e}");
                    }
                    Self::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                log::warn!("lecture de {} impossible : {e}", path.display());
                Self::default()
            }
        }
    }

    /// Enregistre les réglages de façon atomique (fichier temporaire puis
    /// renommage) : une coupure pendant l'écriture ne corrompt pas le fichier.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let io_err = |source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
        }
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, self.to_toml()?).map_err(io_err)?;
        fs::rename(&tmp, path).map_err(io_err)
    }
}

/// Un envoi par sortie, dans l'ordre des sorties ; les envois vers une
/// sortie inconnue disparaissent.
fn normalize_sends(outputs: &[Output], old: &[Send]) -> Vec<Send> {
    outputs
        .iter()
        .map(|o| {
            let mut send = old
                .iter()
                .find(|s| s.output == o.id)
                .cloned()
                .unwrap_or_default();
            send.output.clone_from(&o.id);
            send.gain_db = clamp(send.gain_db, -60.0, 12.0, 0.0);
            send
        })
        .collect()
}

/// Borne une valeur ; une valeur non numérique (NaN) prend la valeur par défaut.
fn clamp(v: f32, min: f32, max: f32, default: f32) -> f32 {
    if v.is_nan() {
        default
    } else {
        v.clamp(min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_roundtrip() {
        let c = Config::default();
        let text = c.to_toml().unwrap();
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn defaults_are_already_sane() {
        let mut c = Config::default();
        let before = c.clone();
        c.sanitize();
        assert_eq!(c, before);
    }

    #[test]
    fn nothing_prefilled_by_default() {
        let c = Config::default();
        assert!(c.apps.is_empty(), "aucune appli préréglée");
        assert_eq!(c.inputs.len(), 1);
        let mic = &c.inputs[0];
        assert_eq!(
            mic.source,
            Source::Device { name: None },
            "micro de Windows"
        );
        assert!(Config::sends_to(mic, OUTPUT_STREAM));
        assert_eq!(c.outputs.iter().filter(|o| o.monitor).count(), 1);
    }

    #[test]
    fn new_app_plays_in_headphones_only() {
        let c = Config::default();
        let a = c.app_settings("spotify.exe");
        assert!(a.send(OUTPUT_HEADPHONES).unwrap().enabled);
        assert!(!a.send(OUTPUT_STREAM).unwrap().enabled);
    }

    #[test]
    fn remembered_app_settings_are_kept() {
        let mut c = Config::default();
        let mut a = c.app_settings("discord.exe");
        a.gain_db = -6.0;
        a.sends[1].enabled = true;
        c.remember_app(a.clone());
        let back = Config::from_toml(&c.to_toml().unwrap()).unwrap();
        assert_eq!(back.app_settings("discord.exe"), a);
        c.forget_app("discord.exe");
        assert!(c.apps.is_empty());
    }

    #[test]
    fn missing_fields_take_defaults() {
        let c = Config::from_toml("[general]\nbuffer_ms = 30\n").unwrap();
        assert_eq!(c.general.buffer_ms, 30);
        assert_eq!(c.general.sample_rate, 48_000);
        assert_eq!(c.outputs.len(), 2);
        assert_eq!(c.mic_effects, MicChainParams::default());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let text = r#"
            [general]
            sample_rate = 12345
            buffer_ms = 0

            [mic_effects.compressor]
            ratio = 0.2
            threshold_db = 50.0

            [[outputs]]
            id = "a"
            gain_db = 99.0

            [[outputs]]
            id = "a"

            [[inputs]]
            name = "Micro"
            gain_db = -500.0
            sends = ["a", "inconnue"]
            source = { type = "device", name = "fifine" }
        "#;
        let c = Config::from_toml(text).unwrap();
        assert_eq!(c.general.sample_rate, 48_000);
        assert_eq!(c.general.buffer_ms, 5);
        assert_eq!(c.mic_effects.compressor.ratio, 1.0);
        assert_eq!(c.mic_effects.compressor.threshold_db, 0.0);
        assert_eq!(c.outputs.len(), 1, "identifiant en double supprimé");
        assert_eq!(c.outputs[0].gain_db, 12.0);
        assert_eq!(c.inputs[0].gain_db, -60.0);
        assert_eq!(c.inputs[0].sends, vec![Send::on("a")]);
    }

    #[test]
    fn one_send_per_output_and_single_monitor() {
        let text = r#"
            [[outputs]]
            id = "casque"
            monitor = true

            [[outputs]]
            id = "stream"
            monitor = true

            [[inputs]]
            name = "Jeu"
            sends = [{ output = "stream", enabled = true, gain_db = -6.0 }]
        "#;
        let c = Config::from_toml(text).unwrap();
        assert!(c.outputs[0].monitor);
        assert!(!c.outputs[1].monitor, "une seule sortie d'écoute");
        let sends = &c.inputs[0].sends;
        assert_eq!(sends.len(), 2);
        assert_eq!(sends[0].output, "casque");
        assert!(!sends[0].enabled);
        assert_eq!(sends[1].gain_db, -6.0);
        assert!(Config::sends_to(&c.inputs[0], "stream"));
    }

    #[test]
    fn migrates_version_2_apps_to_remembered_settings() {
        let text = r#"
            version = 2
            [[inputs]]
            name = "Micro"
            effects = true
            sends = ["stream"]
            source = { type = "device", name = "fifine" }
            [[inputs]]
            name = "Jeu"
            gain_db = -3
            sends = [{ output = "casque", enabled = true, gain_db = -20 }, "stream"]
            source = { type = "apps", executables = ["cod.exe", "Warframe.x64.exe"] }
            [[outputs]]
            id = "casque"
            monitor = true
            [[outputs]]
            id = "stream"
        "#;
        let c = Config::from_toml(text).unwrap();
        assert_eq!(c.inputs.len(), 1, "seul le micro reste une entrée");
        assert_eq!(c.apps.len(), 2);
        let wf = c.app_settings("warframe.x64.exe");
        assert_eq!(wf.gain_db, -3.0);
        assert_eq!(wf.send("casque").unwrap().gain_db, -20.0);
        assert!(wf.send("stream").unwrap().enabled);
    }

    #[test]
    fn migrates_version_1() {
        let text = r#"
            version = 1
            [[outputs]]
            id = "casque"
            [[outputs]]
            id = "stream"
            [[inputs]]
            name = "Discord"
            sends = ["stream"]
            source = { type = "apps", executables = ["Discord.exe"] }
        "#;
        let c = Config::from_toml(text).unwrap();
        assert_eq!(c.version, CONFIG_VERSION);
        assert!(c.outputs[0].monitor);
        let d = c.app_settings("discord.exe");
        assert!(d.send("casque").unwrap().enabled, "l'appli reste audible");
        assert!(d.send("stream").unwrap().enabled);
    }

    #[test]
    fn save_and_load_from_disk() {
        let dir = std::env::temp_dir().join(format!("mixkik-test-{}", std::process::id()));
        let path = dir.join(FILE_NAME);
        let mut c = Config::default();
        c.general.buffer_ms = 42;
        c.save(&path).unwrap();
        assert_eq!(Config::load_or_default(&path), c);

        // Fichier corrompu : défauts + copie de sauvegarde.
        fs::write(&path, "ceci n'est pas du toml [[[").unwrap();
        assert_eq!(Config::load_or_default(&path), Config::default());
        assert!(path.with_extension("toml.bak").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("mixkik-n-existe-pas/config.toml");
        assert_eq!(Config::load_or_default(&path), Config::default());
    }
}
