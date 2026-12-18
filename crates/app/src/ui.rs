//! Interface : faders, vumètres, effets micro et réglages.

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ComboBox, Layout, RichText, Sense, Slider, Stroke, Vec2, ViewportCommand,
};
use mixkik_config::{Config, Input, MicChainParams, Output, Source};
use mixkik_dsp::{Eq3, Eq3Params};
use mixkik_engine::devices::{DeviceDirection, list_audio_apps, list_devices};
use mixkik_engine::{Engine, EngineShared, Status};

use crate::meter::{FLOOR_DB, MeterState, fraction};
use crate::tray::{Tray, TrayMsg};

const STRIP_WIDTH: f32 = 112.0;
const FADER_HEIGHT: f32 = 210.0;
/// Délai entre la dernière modification et l'écriture du fichier de réglages.
const SAVE_DELAY: Duration = Duration::from_secs(1);
/// Rafraîchissement des vumètres (30 images/s : fluide et peu gourmand).
const FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// Lance l'interface (bloque jusqu'à la fermeture).
pub fn run(config_path: PathBuf, minimized: bool) -> anyhow::Result<()> {
    if !acquire_single_instance() {
        log::warn!("mixkik est déjà lancé");
        return Ok(());
    }
    let config = Config::load_or_default(&config_path);
    if config.general.start_with_windows {
        crate::autostart::refresh_if_enabled();
    }
    let hidden = minimized || config.general.start_minimized;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("mixkik")
            .with_inner_size([920.0, 560.0])
            .with_min_inner_size([480.0, 420.0])
            .with_icon(egui::IconData {
                rgba: crate::icon::rgba(64),
                width: 64,
                height: 64,
            })
            .with_visible(!hidden),
        ..Default::default()
    };
    eframe::run_native(
        "mixkik",
        options,
        Box::new(move |cc| Ok(Box::new(MixkikApp::new(cc, config, config_path, hidden)))),
    )
    .map_err(|e| anyhow::anyhow!("impossible d'ouvrir l'interface : {e}"))
}

/// Empêche deux mixkik de tourner en même temps (ils se disputeraient les périphériques).
fn acquire_single_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;
    // SAFETY: nom constant ; le handle est volontairement gardé jusqu'à la fin du processus.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\mixkik-instance-unique")) {
            Ok(_handle) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Mixer,
    Effects,
    Settings,
}

/// Brouillon des réglages, appliqué d'un coup avec « Appliquer ».
struct Draft {
    config: Config,
    /// Texte des listes d'exécutables, une case par entrée.
    apps_text: Vec<String>,
}

impl Draft {
    fn new(config: &Config) -> Self {
        let apps_text = config
            .inputs
            .iter()
            .map(|i| match &i.source {
                Source::Apps { executables } => executables.join(", "),
                Source::Device { .. } => String::new(),
            })
            .collect();
        Self {
            config: config.clone(),
            apps_text,
        }
    }

    /// Recopie le texte des listes d'exécutables dans la configuration.
    fn finish(&mut self) -> Config {
        for (input, text) in self.config.inputs.iter_mut().zip(&self.apps_text) {
            if let Source::Apps { executables } = &mut input.source {
                *executables = text
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            }
        }
        let mut config = self.config.clone();
        config.sanitize();
        config
    }
}

#[derive(Default)]
struct DeviceLists {
    capture: Vec<String>,
    render: Vec<String>,
    apps: Vec<String>,
    error: Option<String>,
}

impl DeviceLists {
    fn load() -> Self {
        let names = |d: DeviceDirection| {
            list_devices(d).map(|l| l.into_iter().map(|d| d.name).collect::<Vec<_>>())
        };
        match (
            names(DeviceDirection::Capture),
            names(DeviceDirection::Render),
        ) {
            (Ok(capture), Ok(render)) => Self {
                capture,
                render,
                apps: list_audio_apps().unwrap_or_default(),
                error: None,
            },
            (Err(e), _) | (_, Err(e)) => Self {
                error: Some(e.to_string()),
                ..Self::default()
            },
        }
    }
}

struct MixkikApp {
    config: Config,
    config_path: PathBuf,
    engine: Option<Engine>,
    input_meters: Vec<MeterState>,
    output_meters: Vec<MeterState>,
    dirty_since: Option<Instant>,
    view: View,
    draft: Option<Draft>,
    devices: Option<DeviceLists>,
    tray: Option<Tray>,
    visible: bool,
    quitting: bool,
    notice: Option<String>,
}

impl MixkikApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        config_path: PathBuf,
        hidden: bool,
    ) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let tray = match crate::tray::create(&cc.egui_ctx) {
            Ok(t) => Some(t),
            Err(e) => {
                log::warn!("icône de notification indisponible : {e}");
                None
            }
        };
        let mut app = Self {
            engine: None,
            input_meters: Vec::new(),
            output_meters: Vec::new(),
            config,
            config_path,
            dirty_since: None,
            view: View::Mixer,
            draft: None,
            devices: None,
            tray,
            visible: !hidden,
            quitting: false,
            notice: None,
        };
        app.restart_engine();
        app
    }

    fn restart_engine(&mut self) {
        if let Some(engine) = self.engine.take() {
            engine.stop();
        }
        self.engine = Some(Engine::start(&self.config));
        self.input_meters = vec![MeterState::default(); self.config.inputs.len()];
        self.output_meters = vec![MeterState::default(); self.config.outputs.len()];
    }

    fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    fn save_now(&mut self) {
        self.dirty_since = None;
        if let Err(e) = self.config.save(&self.config_path) {
            log::error!("{e}");
            self.notice = Some(e.to_string());
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.visible = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn update_meters(&mut self) {
        let Some(engine) = &self.engine else { return };
        let shared = engine.shared();
        let now = Instant::now();
        for (m, i) in self.input_meters.iter_mut().zip(shared.inputs.iter()) {
            m.update(i.peak.take(), now);
        }
        for (m, o) in self.output_meters.iter_mut().zip(shared.outputs.iter()) {
            m.update(o.peak.take(), now);
        }
    }

    // ---------------------------------------------------------------- Mixeur

    fn mixer_view(&mut self, ui: &mut egui::Ui) {
        let Some(shared) = self.engine.as_ref().map(|e| e.shared().clone()) else {
            return;
        };
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for index in 0..self.config.inputs.len() {
                    self.input_strip(ui, &shared, index);
                }
                ui.separator();
                for index in 0..self.config.outputs.len() {
                    self.output_strip(ui, &shared, index);
                }
            });
        });
    }

    fn input_strip(&mut self, ui: &mut egui::Ui, shared: &EngineShared, index: usize) {
        let outputs: Vec<(String, String)> = self
            .config
            .outputs
            .iter()
            .map(|o| (o.id.clone(), o.name.clone()))
            .collect();
        let live = &shared.inputs[index];
        let meter = self.input_meters[index].clone();
        let engine = &self.engine;
        let input = &mut self.config.inputs[index];
        let mut changed = false;
        strip_frame(ui, |ui| {
            strip_header(ui, &input.name, live.state.status(), &live.state.detail());
            let (gain, mute) = fader(ui, &meter, &mut input.gain_db, &mut input.muted);
            if gain {
                with_engine(engine, |e| e.set_input_gain_db(index, input.gain_db));
            }
            if mute {
                with_engine(engine, |e| e.set_input_muted(index, input.muted));
            }
            changed |= gain || mute;

            ui.label(RichText::new("Envoyer vers").small().weak());
            for (o, (id, name)) in outputs.iter().enumerate() {
                let on = Config::sends_to(input, id);
                let button = egui::Button::selectable(on, name.as_str());
                if ui.add_sized([STRIP_WIDTH - 24.0, 20.0], button).clicked() {
                    if on {
                        input.sends.retain(|s| s != id);
                    } else {
                        input.sends.push(id.clone());
                    }
                    with_engine(engine, |e| e.set_send(index, o, !on));
                    changed = true;
                }
            }
            if live.has_effects {
                ui.add_space(4.0);
                let open = live.gate_open.load(Relaxed);
                ui.horizontal(|ui| {
                    let color = if open {
                        Color32::from_rgb(46, 204, 113)
                    } else {
                        Color32::from_gray(70)
                    };
                    led(ui, color);
                    ui.label(RichText::new("gate").small());
                });
                ui.label(
                    RichText::new(format!("compr. {:.1} dB", live.reduction_db.load()))
                        .small()
                        .weak(),
                );
            }
        });
        if changed {
            self.mark_dirty();
        }
    }

    fn output_strip(&mut self, ui: &mut egui::Ui, shared: &EngineShared, index: usize) {
        let live = &shared.outputs[index];
        let meter = self.output_meters[index].clone();
        let engine = &self.engine;
        let output = &mut self.config.outputs[index];
        let mut changed = false;
        strip_frame(ui, |ui| {
            strip_header(ui, &output.name, live.state.status(), &live.state.detail());
            let (gain, mute) = fader(ui, &meter, &mut output.gain_db, &mut output.muted);
            if gain {
                with_engine(engine, |e| e.set_output_gain_db(index, output.gain_db));
            }
            if mute {
                with_engine(engine, |e| e.set_output_muted(index, output.muted));
            }
            changed |= gain || mute;
            let underruns = live.underruns.load(Relaxed);
            if underruns > 0 {
                ui.label(
                    RichText::new(format!("{underruns} reprises"))
                        .small()
                        .weak(),
                )
                .on_hover_text(
                    "Nombre de fois où une entrée a manqué de son (appli en pause, \
                     périphérique débranché…). Si ça monte sans arrêt pendant que \
                     tu parles, augmente la réserve dans Réglages.",
                );
            }
        });
        if changed {
            self.mark_dirty();
        }
    }

    // ---------------------------------------------------------- Effets micro

    fn effects_view(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let sample_rate = self.config.general.sample_rate;
        let fx = &mut self.config.mic_effects;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                section(ui, "Gain d'entrée", None, |ui| {
                    changed |= param(ui, "Gain", &mut fx.input_gain_db, -24.0..=24.0, " dB");
                });
                section(ui, "Noise gate", Some(&mut fx.gate_enabled), |ui| {
                    let g = &mut fx.gate;
                    changed |= param(ui, "Seuil", &mut g.threshold_db, -90.0..=0.0, " dB");
                    changed |= param(ui, "Atténuation", &mut g.range_db, -100.0..=0.0, " dB");
                    changed |= param(ui, "Attaque", &mut g.attack_ms, 0.0..=50.0, " ms");
                    changed |= param(ui, "Maintien", &mut g.hold_ms, 0.0..=1_000.0, " ms");
                    changed |= param(ui, "Relâchement", &mut g.release_ms, 5.0..=1_000.0, " ms");
                });
                section(ui, "Limiteur", Some(&mut fx.limiter_enabled), |ui| {
                    let l = &mut fx.limiter;
                    changed |= param(ui, "Plafond", &mut l.ceiling_db, -20.0..=0.0, " dB");
                    changed |= param(ui, "Relâchement", &mut l.release_ms, 5.0..=500.0, " ms");
                });

                let ui = &mut cols[1];
                section(ui, "Égaliseur", Some(&mut fx.eq_enabled), |ui| {
                    let e = &mut fx.eq;
                    changed |= param(ui, "Graves", &mut e.low_gain_db, -15.0..=15.0, " dB");
                    changed |= param_log(ui, "  fréquence", &mut e.low_freq, 20.0..=500.0, " Hz");
                    changed |= param(ui, "Médiums", &mut e.mid_gain_db, -15.0..=15.0, " dB");
                    changed |=
                        param_log(ui, "  fréquence", &mut e.mid_freq, 200.0..=5_000.0, " Hz");
                    changed |= param(ui, "  largeur (Q)", &mut e.mid_q, 0.3..=5.0, "");
                    changed |= param(ui, "Aigus", &mut e.high_gain_db, -15.0..=15.0, " dB");
                    changed |= param_log(
                        ui,
                        "  fréquence",
                        &mut e.high_freq,
                        2_000.0..=20_000.0,
                        " Hz",
                    );
                });
                eq_curve(ui, &fx.eq, sample_rate);
                section(ui, "Compresseur", Some(&mut fx.compressor_enabled), |ui| {
                    let c = &mut fx.compressor;
                    changed |= param(ui, "Seuil", &mut c.threshold_db, -60.0..=0.0, " dB");
                    changed |= param(ui, "Taux", &mut c.ratio, 1.0..=20.0, ":1");
                    changed |= param(ui, "Coude", &mut c.knee_db, 0.0..=24.0, " dB");
                    changed |= param(ui, "Attaque", &mut c.attack_ms, 0.0..=100.0, " ms");
                    changed |= param(ui, "Relâchement", &mut c.release_ms, 10.0..=1_000.0, " ms");
                    changed |= param(ui, "Rattrapage", &mut c.makeup_db, 0.0..=24.0, " dB");
                });
            });
            ui.add_space(8.0);
            if ui.button("Remettre les effets par défaut").clicked() {
                *fx = MicChainParams::default();
                changed = true;
            }
        });
        if changed {
            let params = self.config.mic_effects;
            if let Some(e) = &mut self.engine {
                e.set_mic_params(&params);
            }
            self.mark_dirty();
        }
    }

    // ------------------------------------------------------------- Réglages

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let config_path = self.config_path.display().to_string();
        let draft = self.draft.get_or_insert_with(|| Draft::new(&self.config));
        let devices = self.devices.get_or_insert_with(DeviceLists::load);
        let mut apply = false;
        let mut cancel = false;
        let mut refresh = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(err) = &devices.error {
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!("Liste des périphériques indisponible : {err}"),
                );
            }
            ui.heading("Entrées");
            inputs_editor(ui, draft, devices);

            ui.add_space(8.0);
            ui.heading("Sorties");
            outputs_editor(ui, &mut draft.config.outputs, devices);

            ui.add_space(8.0);
            ui.heading("Général");
            let g = &mut draft.config.general;
            ui.checkbox(&mut g.start_with_windows, "Lancer mixkik avec Windows");
            ui.checkbox(
                &mut g.start_minimized,
                "Démarrer caché dans la zone de notification",
            );
            ui.add(Slider::new(&mut g.buffer_ms, 5..=100).text("réserve (ms)"))
                .on_hover_text(
                    "Latence ajoutée entre une entrée et une sortie. 20 ms convient presque \
                     toujours ; monte si tu entends des craquements.",
                );
            ui.label(
                RichText::new(format!("Fichier de réglages : {config_path}"))
                    .small()
                    .weak(),
            );

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                apply = ui.button("Appliquer").clicked();
                cancel = ui.button("Annuler").clicked();
                refresh = ui.button("Rafraîchir les périphériques").clicked();
            });
        });

        if refresh {
            self.devices = None;
        }
        if cancel {
            self.draft = None;
        }
        if apply && let Some(mut draft) = self.draft.take() {
            let new = draft.finish();
            if new.general.start_with_windows != self.config.general.start_with_windows
                && let Err(e) = crate::autostart::set_enabled(new.general.start_with_windows)
            {
                self.notice = Some(format!("Lancement avec Windows : {e}"));
            }
            self.config = new;
            self.restart_engine();
            self.save_now();
        }
    }
}

impl eframe::App for MixkikApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let messages: Vec<TrayMsg> = self
            .tray
            .as_ref()
            .map(|t| t.rx.try_iter().collect())
            .unwrap_or_default();
        for msg in messages {
            match msg {
                TrayMsg::Show => self.show_window(ctx),
                TrayMsg::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }

        // La croix cache la fenêtre : le mixeur continue de tourner.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.visible = false;
        }

        if self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DELAY) {
            self.save_now();
        }
        if self.dirty_since.is_some() {
            ctx.request_repaint_after(SAVE_DELAY);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update_meters();

        egui::Panel::top("onglets").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("mixkik").strong().size(18.0));
                ui.add_space(12.0);
                let before = self.view;
                ui.selectable_value(&mut self.view, View::Mixer, "Mixeur");
                ui.selectable_value(&mut self.view, View::Effects, "Effets micro");
                ui.selectable_value(&mut self.view, View::Settings, "Réglages");
                if before != self.view && self.view == View::Settings {
                    self.draft = None;
                    self.devices = None;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("Cacher")
                        .on_hover_text("Le mixeur continue de tourner")
                        .clicked()
                    {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        });
        if let Some(notice) = self.notice.clone() {
            egui::Panel::bottom("message").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::LIGHT_RED, notice);
                    if ui.small_button("OK").clicked() {
                        self.notice = None;
                    }
                });
            });
        }
        egui::CentralPanel::default().show(ui, |ui| match self.view {
            View::Mixer => self.mixer_view(ui),
            View::Effects => self.effects_view(ui),
            View::Settings => self.settings_view(ui),
        });

        if self.visible {
            ui.ctx().request_repaint_after(FRAME_INTERVAL);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.dirty_since.is_some() {
            self.save_now();
        }
        if let Some(engine) = self.engine.take() {
            engine.stop();
        }
    }
}

// ------------------------------------------------------ Éditeurs de réglages

fn inputs_editor(ui: &mut egui::Ui, draft: &mut Draft, devices: &DeviceLists) {
    let mut remove = None;
    let count = draft.config.inputs.len();
    let rows = draft
        .config
        .inputs
        .iter_mut()
        .zip(draft.apps_text.iter_mut())
        .enumerate();
    for (i, (input, apps_text)) in rows {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut input.name).desired_width(140.0));
                match &mut input.source {
                    Source::Device { name } => {
                        device_combo(ui, ("in", i), name, &devices.capture);
                        ui.checkbox(&mut input.effects, "effets micro");
                    }
                    Source::Apps { .. } => {
                        ui.label("Applis :");
                        ui.add(
                            egui::TextEdit::singleline(apps_text)
                                .desired_width(320.0)
                                .hint_text("Spotify.exe, Discord.exe…"),
                        )
                        .on_hover_text(
                            "Noms des exécutables, séparés par des virgules. \
                             Le premier lancé est capté.",
                        );
                    }
                }
                if count > 1 && ui.small_button("Supprimer").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        draft.config.inputs.remove(i);
        draft.apps_text.remove(i);
    }
    ui.horizontal(|ui| {
        if ui.button("+ Entrée appli").clicked() {
            draft.config.inputs.push(Input {
                name: "Appli".into(),
                source: Source::Apps {
                    executables: Vec::new(),
                },
                ..Input::default()
            });
            draft.apps_text.push(String::new());
        }
        if ui.button("+ Entrée micro / périphérique").clicked() {
            draft.config.inputs.push(Input {
                name: "Périphérique".into(),
                ..Input::default()
            });
            draft.apps_text.push(String::new());
        }
    });
    if !devices.apps.is_empty() {
        ui.label(
            RichText::new(format!(
                "Applis qui ont du son ouvert en ce moment : {}",
                devices.apps.join(", ")
            ))
            .small()
            .weak(),
        );
    }
}

fn outputs_editor(ui: &mut egui::Ui, outputs: &mut Vec<Output>, devices: &DeviceLists) {
    let mut remove = None;
    let count = outputs.len();
    for (o, output) in outputs.iter_mut().enumerate() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut output.name).desired_width(140.0));
                device_combo(ui, ("out", o), &mut output.device, &devices.render);
                if count > 1 && ui.small_button("Supprimer").clicked() {
                    remove = Some(o);
                }
            });
        });
    }
    if let Some(o) = remove {
        outputs.remove(o);
    }
    if ui.button("+ Sortie").clicked() {
        let n = outputs.len() + 1;
        outputs.push(Output {
            id: format!("sortie{n}"),
            name: format!("Sortie {n}"),
            ..Output::default()
        });
    }
}

// -------------------------------------------------------------- Widgets

fn with_engine(engine: &Option<Engine>, f: impl FnOnce(&Engine)) {
    if let Some(e) = engine {
        f(e);
    }
}

fn strip_frame(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH - 16.0);
        ui.with_layout(Layout::top_down(Align::Center), add);
    });
}

fn strip_header(ui: &mut egui::Ui, name: &str, status: Status, detail: &str) {
    ui.label(RichText::new(name).strong());
    let (color, text) = match status {
        Status::Running => (Color32::from_rgb(46, 204, 113), "actif"),
        Status::Waiting => (Color32::from_rgb(230, 160, 40), "en attente"),
        Status::Error => (Color32::from_rgb(231, 76, 60), "erreur"),
        Status::Stopped => (Color32::from_gray(110), "arrêté"),
    };
    ui.horizontal(|ui| {
        led(ui, color);
        ui.label(RichText::new(text).small());
    });
    ui.add(egui::Label::new(RichText::new(detail).small().weak()).truncate())
        .on_hover_text(detail);
}

fn led(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// Vumètre + fader + bouton muet. Renvoie (gain modifié, muet modifié).
fn fader(
    ui: &mut egui::Ui,
    meter: &MeterState,
    gain_db: &mut f32,
    muted: &mut bool,
) -> (bool, bool) {
    let mut gain_changed = false;
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        draw_meter(ui, meter, *muted);
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = FADER_HEIGHT;
            let r = ui.add(
                Slider::new(gain_db, -60.0..=12.0)
                    .vertical()
                    .show_value(false),
            );
            gain_changed = r.changed();
            if r.double_clicked() {
                *gain_db = 0.0;
                gain_changed = true;
            }
            r.on_hover_text("Double-clic : 0 dB");
        });
    });
    ui.label(RichText::new(format!("{gain_db:+.1} dB")).monospace());
    let label = if *muted { "Muet" } else { "Couper" };
    let mute_changed = ui
        .add_sized(
            [STRIP_WIDTH - 24.0, 22.0],
            egui::Button::selectable(*muted, label),
        )
        .clicked();
    if mute_changed {
        *muted = !*muted;
    }
    (gain_changed, mute_changed)
}

fn draw_meter(ui: &mut egui::Ui, meter: &MeterState, muted: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, FADER_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, Color32::from_gray(48));
    let level = fraction(meter.level_db());
    let zones = [
        (FLOOR_DB, -18.0, Color32::from_rgb(46, 204, 113)),
        (-18.0, -6.0, Color32::from_rgb(241, 196, 15)),
        (-6.0, 0.0, Color32::from_rgb(231, 76, 60)),
    ];
    for (lo, hi, color) in zones {
        let (a, b) = (fraction(lo), fraction(hi).min(level));
        if b <= a {
            continue;
        }
        let color = if muted {
            color.gamma_multiply(0.35)
        } else {
            color
        };
        let segment = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.bottom() - b * rect.height()),
            egui::pos2(rect.right() - 1.0, rect.bottom() - a * rect.height()),
        );
        painter.rect_filled(segment, 1.0, color);
    }
    if meter.hold_db() > FLOOR_DB {
        let y = rect.bottom() - fraction(meter.hold_db()) * rect.height();
        painter.hline(rect.x_range(), y, Stroke::new(1.5, Color32::WHITE));
    }
}

fn section(
    ui: &mut egui::Ui,
    title: &str,
    enabled: Option<&mut bool>,
    add: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let active = match enabled {
            Some(e) => {
                ui.checkbox(e, RichText::new(title).strong());
                *e
            }
            None => {
                ui.label(RichText::new(title).strong());
                true
            }
        };
        ui.add_enabled_ui(active, |ui| {
            egui::Grid::new(title).num_columns(2).show(ui, add);
        });
    });
    ui.add_space(4.0);
}

fn param(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    range: RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    ui.label(label);
    let slider = Slider::new(v, range).suffix(suffix).max_decimals(1);
    let changed = ui.add(slider).changed();
    ui.end_row();
    changed
}

fn param_log(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    range: RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    ui.label(label);
    let slider = Slider::new(v, range)
        .logarithmic(true)
        .suffix(suffix)
        .max_decimals(0);
    let changed = ui.add(slider).changed();
    ui.end_row();
    changed
}

/// Courbe de réponse de l'égaliseur, de 20 Hz à 20 kHz, ±15 dB.
fn eq_curve(ui: &mut egui::Ui, params: &Eq3Params, sample_rate: u32) {
    let eq = Eq3::new(params, sample_rate as f32);
    let size = Vec2::new(ui.available_width(), 90.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, Color32::from_gray(24));
    painter.hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, Color32::from_gray(60)),
    );
    let steps = 120;
    let points: Vec<egui::Pos2> = (0..=steps)
        .map(|k| {
            let t = k as f32 / steps as f32;
            let freq = 20.0 * 1_000f32.powf(t);
            let db = (eq.magnitude_db(f64::from(freq)) as f32).clamp(-15.0, 15.0);
            egui::pos2(
                rect.left() + t * rect.width(),
                rect.center().y - db / 15.0 * rect.height() * 0.45,
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(2.0, Color32::from_rgb(52, 152, 219)),
    ));
    ui.add_space(4.0);
}

fn device_combo(
    ui: &mut egui::Ui,
    id: (&str, usize),
    selected: &mut Option<String>,
    choices: &[String],
) {
    const DEFAULT: &str = "Par défaut (Windows)";
    let label = selected.clone().unwrap_or_else(|| DEFAULT.into());
    ComboBox::from_id_salt(id)
        .width(280.0)
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, DEFAULT);
            for name in choices {
                ui.selectable_value(selected, Some(name.clone()), name);
            }
            // Un périphérique réglé mais absent (ex. VB-Cable pas encore
            // installé) reste visible et sélectionné.
            if let Some(current) = selected.clone() {
                let needle = current.to_lowercase();
                if !choices.iter().any(|c| c.to_lowercase().contains(&needle)) {
                    let text = format!("{current} (absent)");
                    ui.selectable_value(selected, Some(current), text);
                }
            }
        });
}
