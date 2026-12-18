//! Ligne de commande : utile pour tester sans interface et pour le dépannage.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use mixkik_config::Config;
use mixkik_dsp::gain_to_db;
use mixkik_engine::devices::{self, DeviceDirection};
use mixkik_engine::{Engine, Status};

pub enum Command {
    Gui,
    Help,
    ListDevices,
    ListApps,
    Headless { seconds: Option<u64> },
}

pub struct Args {
    pub command: Command,
    pub minimized: bool,
    pub config: Option<PathBuf>,
}

impl Args {
    pub fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Self> {
        let mut parsed = Self {
            command: Command::Gui,
            minimized: false,
            config: None,
        };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-h" | "--help" => parsed.command = Command::Help,
                "--list-devices" => parsed.command = Command::ListDevices,
                "--list-apps" => parsed.command = Command::ListApps,
                "--headless" => parsed.command = Command::Headless { seconds: None },
                "--seconds" => {
                    let n = args
                        .next()
                        .context("--seconds attend un nombre")?
                        .parse()
                        .context("--seconds attend un nombre")?;
                    parsed.command = Command::Headless { seconds: Some(n) };
                }
                "--minimized" => parsed.minimized = true,
                "--config" => {
                    parsed.config = Some(args.next().context("--config attend un chemin")?.into());
                }
                other => bail!("option inconnue : {other} (voir --help)"),
            }
        }
        Ok(parsed)
    }

    pub fn wants_console(&self) -> bool {
        !matches!(self.command, Command::Gui)
    }

    pub fn config_path(&self) -> anyhow::Result<PathBuf> {
        match &self.config {
            Some(p) => Ok(p.clone()),
            None => Ok(Config::default_path()?),
        }
    }
}

/// En version finale l'exécutable n'a pas de console : on se rattache à
/// celle du terminal qui l'a lancé pour que les messages s'affichent.
pub fn attach_parent_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: appel sans pointeur ; échoue sans effet si aucune console parente.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

pub fn print_help() {
    println!(
        "mixkik {} — mixeur audio pour streamer

Utilisation :
  mixkik                    ouvre l'interface
  mixkik --minimized        démarre caché dans la zone de notification
  mixkik --list-devices     liste les périphériques audio
  mixkik --list-apps        liste les applications qui jouent du son
  mixkik --headless         fait tourner le mixeur sans interface
  mixkik --seconds N        idem, pendant N secondes
  mixkik --config CHEMIN    utilise un autre fichier de réglages",
        env!("CARGO_PKG_VERSION")
    );
}

pub fn list_devices() -> anyhow::Result<()> {
    for (title, dir) in [
        ("Enregistrement (entrées)", DeviceDirection::Capture),
        ("Lecture (sorties)", DeviceDirection::Render),
    ] {
        println!("{title} :");
        for d in devices::list_devices(dir)? {
            let mark = if d.is_default { "  (par défaut)" } else { "" };
            println!("  - {}{mark}", d.name);
        }
        println!();
    }
    Ok(())
}

pub fn list_apps() -> anyhow::Result<()> {
    println!("Applications avec une session audio ouverte :");
    for app in devices::list_audio_apps()? {
        println!("  - {app}");
    }
    Ok(())
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Stopped => "arrêté",
        Status::Waiting => "en attente",
        Status::Running => "ok",
        Status::Error => "erreur",
    }
}

fn max2([l, r]: [f32; 2]) -> f32 {
    l.max(r)
}

fn level(peak: f32) -> String {
    let db = gain_to_db(peak);
    if db <= -90.0 {
        "   -∞ dB".into()
    } else {
        format!("{db:5.1} dB")
    }
}

/// Fait tourner le moteur sans interface en affichant les niveaux chaque seconde.
pub fn headless(config_path: &std::path::Path, seconds: Option<u64>) -> anyhow::Result<()> {
    let config = Config::load_or_default(config_path);
    println!("Réglages : {}", config_path.display());
    println!("Mixeur lancé. Ctrl+C pour arrêter.\n");
    let engine = Engine::start(&config);
    let shared = engine.shared().clone();
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        for i in shared.inputs.iter() {
            let effects = if i.has_effects {
                format!(
                    "  gate {}  compression {:4.1} dB",
                    if i.gate_open.load(std::sync::atomic::Ordering::Relaxed) {
                        "ouvert"
                    } else {
                        "fermé "
                    },
                    i.reduction_db.load()
                )
            } else {
                String::new()
            };
            println!(
                "  entrée {:<10} {:<10} {}{effects}  [{}]",
                i.name,
                status_text(i.state.status()),
                level(max2(i.peak.take())),
                i.state.detail()
            );
        }
        for o in shared.outputs.iter() {
            println!(
                "  sortie {:<10} {:<10} {}  coupures {}  [{}]",
                o.name,
                status_text(o.state.status()),
                level(max2(o.peak.take())),
                o.underruns.load(std::sync::atomic::Ordering::Relaxed),
                o.state.detail()
            );
        }
        println!();
        if seconds.is_some_and(|s| start.elapsed().as_secs() >= s) {
            break;
        }
    }
    engine.stop();
    Ok(())
}
