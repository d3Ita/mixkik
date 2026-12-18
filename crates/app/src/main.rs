//! mixkik : mixeur audio léger pour streamer sous Windows.

// En version finale, pas de fenêtre console derrière l'interface.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod appicon;
mod autostart;
#[cfg(windows)]
mod cli;
#[cfg(windows)]
mod icon;
#[cfg(windows)]
mod meter;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod widgets;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args = cli::Args::parse(std::env::args().skip(1))?;
    if args.wants_console() {
        cli::attach_parent_console();
    }
    match args.command {
        cli::Command::Help => {
            cli::print_help();
            Ok(())
        }
        cli::Command::ListDevices => cli::list_devices(),
        cli::Command::ListApps => cli::list_apps(),
        cli::Command::Headless { seconds } => cli::headless(&args.config_path()?, seconds),
        cli::Command::Gui => ui::run(args.config_path()?, args.minimized),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("mixkik ne fonctionne que sous Windows.");
}
