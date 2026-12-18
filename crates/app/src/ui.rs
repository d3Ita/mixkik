//! Interface : table de mixage, effets micro et réglages.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ComboBox, CornerRadius, Layout, RichText, Sense, Slider, Stroke, Vec2,
    ViewportCommand,
};
use mixkik_config::{Config, Input, MicChainParams, Output, Send};
use mixkik_dsp::{Eq3, Eq3Params};
use mixkik_engine::devices::{DeviceDirection, list_devices};
use mixkik_engine::{Engine, EngineShared, Status};

use crate::meter::MeterState;
use crate::theme;
use crate::tray::{Tray, TrayMsg};
use crate::widgets::{self, Badge};

const STRIP_WIDTH: f32 = 152.0;
const STRIP_GAP: f32 = 10.0;
/// Hauteur des faders : suit la taille de la fenêtre, dans ces limites.
const FADER_HEIGHT: RangeInclusive<f32> = 170.0..=520.0;
/// Haut de tranche (pastille, nom, statut) : fixe, pour aligner les faders.
const STRIP_HEAD: f32 = 74.0;
/// Bas de tranche hors envois (boutons, titre « ENVOIS », place pour une
/// alerte).
const STRIP_FOOT: f32 = 140.0;
/// Hauteur d'un envoi (interrupteur + curseur).
const SEND_HEIGHT: f32 = 40.0;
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
    let mut config = Config::load_or_default(&config_path);
    // Le registre fait foi : l'installateur peut avoir coché la case.
    config.general.start_with_windows = crate::autostart::is_enabled();
    if config.general.start_with_windows {
        crate::autostart::refresh_if_enabled();
    }
    let hidden = minimized || config.general.start_minimized;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("mixkik")
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([520.0, 460.0])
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
}

impl Draft {
    fn new(config: &Config) -> Self {
        Self {
            config: config.clone(),
        }
    }

    fn finish(&mut self) -> Config {
        let mut config = self.config.clone();
        config.sanitize();
        config
    }
}

#[derive(Default)]
struct DeviceLists {
    capture: Vec<String>,
    render: Vec<String>,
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
                error: None,
            },
            (Err(e), _) | (_, Err(e)) => Self {
                error: Some(e.to_string()),
                ..Self::default()
            },
        }
    }
}

type Meters = [MeterState; 2];

struct MixkikApp {
    config: Config,
    config_path: PathBuf,
    engine: Option<Engine>,
    input_meters: Vec<Meters>,
    output_meters: Vec<Meters>,
    dirty_since: Option<Instant>,
    view: View,
    draft: Option<Draft>,
    devices: Option<DeviceLists>,
    tray: Option<Tray>,
    logo: egui::TextureHandle,
    visible: bool,
    quitting: bool,
    notice: Option<String>,
    fader_height: f32,
    /// Icône de chaque appli (clé : exécutable), chargée une seule fois.
    icons: HashMap<String, Option<egui::TextureHandle>>,
}

impl MixkikApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        config_path: PathBuf,
        hidden: bool,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let tray = match crate::tray::create(&cc.egui_ctx) {
            Ok(t) => Some(t),
            Err(e) => {
                log::warn!("icône de notification indisponible : {e}");
                None
            }
        };
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::icon::rgba(64)),
            egui::TextureOptions::LINEAR,
        );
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
            logo,
            visible: !hidden,
            quitting: false,
            notice: None,
            fader_height: *FADER_HEIGHT.start(),
            icons: HashMap::new(),
        };
        app.restart_engine();
        app
    }

    fn restart_engine(&mut self) {
        if let Some(engine) = self.engine.take() {
            engine.stop();
        }
        let engine = Engine::start(&self.config);
        self.input_meters = vec![Meters::default(); engine.shared().inputs.len()];
        self.output_meters = vec![Meters::default(); self.config.outputs.len()];
        self.engine = Some(engine);
    }

    /// Icône de l'appli `key`, lue dans l'exécutable du processus `pid`.
    fn app_icon(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        pid: u32,
    ) -> Option<egui::TextureHandle> {
        if let Some(icon) = self.icons.get(key) {
            return icon.clone();
        }
        if pid == 0 {
            return None;
        }
        let texture = mixkik_engine::process::image_path(pid)
            .and_then(|path| crate::appicon::load(&path))
            .map(|rgba| {
                let size = crate::appicon::SIZE as usize;
                ctx.load_texture(
                    format!("icone-{key}"),
                    egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba),
                    egui::TextureOptions::LINEAR,
                )
            });
        self.icons.insert(key.to_owned(), texture.clone());
        texture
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
            let [l, r] = i.peak.take();
            m[0].update(l, now);
            m[1].update(r, now);
        }
        for (m, o) in self.output_meters.iter_mut().zip(shared.outputs.iter()) {
            let [l, r] = o.peak.take();
            m[0].update(l, now);
            m[1].update(r, now);
        }
    }

    // ------------------------------------------------------------ En-tête

    fn header(&mut self, ui: &mut egui::Ui) {
        let shared = self.engine.as_ref().map(|e| e.shared().clone());
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((self.logo.id(), Vec2::splat(26.0))));
            ui.label(RichText::new("mixkik").strong().size(19.0));
            ui.add_space(18.0);
            let views = [View::Mixer, View::Effects, View::Settings];
            let selected = views.iter().position(|v| *v == self.view).unwrap_or(0);
            if let Some(i) = widgets::tabs(ui, &["Mixeur", "Effets micro", "Réglages"], selected) {
                self.view = views[i];
                if self.view == View::Settings && i != selected {
                    self.draft = None;
                    self.devices = None;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Cacher")
                    .on_hover_text("Le mixeur continue de tourner dans la zone de notification")
                    .clicked()
                {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                if let Some(shared) = &shared {
                    ui.add_space(8.0);
                    for o in shared.outputs.iter().rev() {
                        let (color, _) = status_style(o.state.status());
                        ui.label(RichText::new(&o.name).small().color(theme::TEXT_DIM))
                            .on_hover_text(o.state.detail());
                        widgets::led(ui, color);
                        ui.add_space(10.0);
                    }
                }
            });
        });
    }

    // ---------------------------------------------------------------- Mixeur

    fn mixer_view(&mut self, ui: &mut egui::Ui) {
        let Some(shared) = self.engine.as_ref().map(|e| e.shared().clone()) else {
            return;
        };
        let mut open_effects = false;
        // Place pour la barre de défilement horizontale sous les tranches.
        let strip_height = (ui.available_height() - 14.0).max(420.0);
        let sends = self.config.outputs.len() as f32 * SEND_HEIGHT;
        self.fader_height =
            (strip_height - 2.0 * widgets::STRIP_MARGIN - STRIP_HEAD - STRIP_FOOT - sends)
                .clamp(*FADER_HEIGHT.start(), *FADER_HEIGHT.end());
        let strip = Vec2::new(STRIP_WIDTH, strip_height);
        // Les sorties restent fixées à droite ; les entrées défilent si
        // beaucoup d'applis sortent du son en même temps.
        let outputs_width =
            self.config.outputs.len() as f32 * (STRIP_WIDTH + STRIP_GAP) + 2.0 * STRIP_GAP;
        let inputs_width = (ui.available_width() - outputs_width).max(STRIP_WIDTH + STRIP_GAP);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = STRIP_GAP;
            ui.allocate_ui(egui::vec2(inputs_width, ui.available_height()), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("entrees")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = STRIP_GAP;
                            let mut apps = 0;
                            for (index, input) in shared.inputs.iter().enumerate() {
                                if input.is_present() {
                                    apps += usize::from(input.is_app());
                                    open_effects |= self.input_strip(ui, &shared, index, strip);
                                }
                            }
                            if apps == 0 {
                                no_apps_hint(ui, strip);
                            }
                        });
                    });
            });
            let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, strip_height), Sense::hover());
            ui.painter().rect_filled(rect, 0.0, theme::STRIP_BORDER);
            for index in 0..self.config.outputs.len() {
                self.output_strip(ui, &shared, index, strip);
            }
        });
        if open_effects {
            self.view = View::Effects;
        }
    }

    /// Dessine une tranche d'entrée (micro ou appli détectée). Renvoie vrai
    /// si on a cliqué sur « EFFETS ».
    fn input_strip(
        &mut self,
        ui: &mut egui::Ui,
        shared: &EngineShared,
        index: usize,
        size: Vec2,
    ) -> bool {
        let outputs: Vec<(String, String)> = self
            .config
            .outputs
            .iter()
            .map(|o| (o.id.clone(), o.name.clone()))
            .collect();
        let live = &shared.inputs[index];
        let meters = self.input_meters[index].clone();
        let height = self.fader_height;
        let is_app = live.is_app();

        // Copie de travail des réglages de la tranche, réécrite si modifiée.
        let mut app_settings = None;
        let (name, effects, accent, mut gain_db, mut muted, mut sends) = if is_app {
            let key = live.app.key();
            let settings = self.config.app_settings(&key);
            let model = (
                live.name(),
                false,
                theme::app_accent(&key),
                settings.gain_db,
                settings.muted,
                settings.sends.clone(),
            );
            app_settings = Some(settings);
            model
        } else {
            let input = &self.config.inputs[index];
            (
                input.name.clone(),
                input.effects,
                theme::input_accent(index),
                input.gain_db,
                input.muted,
                input.sends.clone(),
            )
        };
        let icon = if is_app {
            self.app_icon(ui.ctx(), &live.app.key(), live.app.pid())
        } else {
            None
        };
        let badge = match &icon {
            Some(texture) => Badge::Icon(texture),
            None if is_app => Badge::Letter(&name),
            None => Badge::Mic,
        };
        let engine = &self.engine;
        let mut changed = false;
        let mut open_effects = false;

        widgets::strip_frame(ui, size, accent, |ui| {
            let subtitle = if is_app {
                live.app.key()
            } else if effects {
                "micro".into()
            } else {
                "entrée".into()
            };
            strip_head(ui, &badge, &name, &subtitle, accent, |ui| {
                if is_app {
                    app_status_line(ui, live);
                } else {
                    status_line(ui, live.state.status(), &live.state.detail());
                }
            });

            centered(ui, widgets::FADER_WIDTH, |ui| {
                let r = widgets::channel_fader(ui, &mut gain_db, height, accent, &meters, muted);
                if r.changed() {
                    with_engine(engine, |e| e.set_input_gain_db(index, gain_db));
                    changed = true;
                }
            });

            ui.add_space(8.0);
            let inner = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let width = if effects { (inner - 6.0) / 2.0 } else { inner };
                if widgets::toggle_button(ui, "MUET", muted, theme::RED, width).clicked() {
                    muted = !muted;
                    with_engine(engine, |e| e.set_input_muted(index, muted));
                    changed = true;
                }
                if effects
                    && widgets::toggle_button(ui, "EFFETS", false, accent, width)
                        .on_hover_text("Régler gate, égaliseur, compresseur, limiteur")
                        .clicked()
                {
                    open_effects = true;
                }
            });

            section_title(ui, "ENVOIS");
            for (o, (id, name)) in outputs.iter().enumerate() {
                let Some(send) = sends.iter_mut().find(|s| s.output == *id) else {
                    continue;
                };
                changed |= send_row(ui, engine, index, o, send, name, accent);
            }

            if live.has_effects {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let open = live.gate_open.load(Relaxed);
                    widgets::led(
                        ui,
                        if open {
                            theme::GREEN
                        } else {
                            theme::TEXT_FAINT
                        },
                    );
                    ui.label(RichText::new("gate").small().color(theme::TEXT_DIM));
                    let reduction = live.reduction_db.load();
                    widgets::reduction_bar(ui, reduction, ui.available_width());
                })
                .response
                .on_hover_text("Voyant : le gate laisse passer ta voix. Barre : compression.");
            }

            // OBS capte l'appli après le volume de Windows : on prévient s'il
            // n'est pas à 100 %.
            let windows_volume = live.app.windows_volume.load();
            if is_app && windows_volume < 0.995 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    widgets::led(ui, theme::ORANGE);
                    ui.label(
                        RichText::new(format!(
                            "Windows : {:.0} %",
                            (windows_volume * 100.0).round()
                        ))
                        .small()
                        .color(theme::ORANGE),
                    );
                })
                .response
                .on_hover_text(
                    "Cette appli est baissée dans le mélangeur de volume de Windows : \
                     OBS la reçoit moins fort. Remets-la à 100 % pour que le stream \
                     l'ait au maximum.",
                );
                if widgets::toggle_button(
                    ui,
                    "Remettre à 100 %",
                    false,
                    theme::ORANGE,
                    ui.available_width(),
                )
                .clicked()
                {
                    with_engine(engine, |e| e.reset_app_volume(index));
                }
            }
        });

        if changed {
            match app_settings {
                Some(mut settings) => {
                    settings.gain_db = gain_db;
                    settings.muted = muted;
                    settings.sends = sends;
                    with_engine(&self.engine, |e| e.remember_app(&settings));
                    self.config.remember_app(settings);
                }
                None => {
                    let input = &mut self.config.inputs[index];
                    input.gain_db = gain_db;
                    input.muted = muted;
                    input.sends = sends;
                }
            }
            self.mark_dirty();
        }
        open_effects
    }

    fn output_strip(&mut self, ui: &mut egui::Ui, shared: &EngineShared, index: usize, size: Vec2) {
        let live = &shared.outputs[index];
        let meters = self.output_meters[index].clone();
        let height = self.fader_height;
        let engine = &self.engine;
        let output = &mut self.config.outputs[index];
        let accent = theme::output_accent(output.monitor);
        let mut changed = false;
        widgets::strip_frame(ui, size, accent, |ui| {
            let kind = if output.monitor { "écoute" } else { "sortie" };
            let detail = live.state.detail();
            let badge = if output.monitor {
                Badge::Headphones
            } else {
                Badge::Broadcast
            };
            strip_head(ui, &badge, &output.name, kind, accent, |ui| {
                if output.monitor && detail.to_lowercase().contains("cable") {
                    ui.horizontal(|ui| {
                        widgets::led(ui, theme::RED);
                        ui.label(RichText::new("câble muet !").small().color(theme::RED));
                    })
                    .response
                    .on_hover_text(
                        "Cette sortie est le câble muet où jouent les applis : tu \
                         n'entends rien. Choisis ton vrai casque dans Réglages.",
                    );
                } else {
                    status_line(ui, live.state.status(), &detail);
                }
            });
            centered(ui, widgets::FADER_WIDTH, |ui| {
                let r = widgets::channel_fader(
                    ui,
                    &mut output.gain_db,
                    height,
                    accent,
                    &meters,
                    output.muted,
                );
                let r = if output.monitor {
                    r.on_hover_text("Règle tout ce que tu entends, sans toucher au stream")
                } else {
                    r
                };
                if r.changed() {
                    with_engine(engine, |e| e.set_output_gain_db(index, output.gain_db));
                    changed = true;
                }
            });
            ui.add_space(8.0);
            let width = ui.available_width();
            if widgets::toggle_button(ui, "MUET", output.muted, theme::RED, width).clicked() {
                output.muted = !output.muted;
                with_engine(engine, |e| e.set_output_muted(index, output.muted));
                changed = true;
            }
            let underruns = live.underruns.load(Relaxed);
            if underruns > 0 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{underruns} reprises"))
                        .small()
                        .color(theme::TEXT_FAINT),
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
        let mic = self
            .engine
            .as_ref()
            .and_then(|e| e.shared().inputs.iter().find(|i| i.has_effects))
            .map(|i| (i.gate_open.load(Relaxed), i.reduction_db.load()));
        let fx = &mut self.config.mic_effects;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some((open, reduction)) = mic {
                ui.horizontal(|ui| {
                    widgets::led(
                        ui,
                        if open {
                            theme::GREEN
                        } else {
                            theme::TEXT_FAINT
                        },
                    );
                    ui.label(if open { "Gate ouvert" } else { "Gate fermé" });
                    ui.add_space(16.0);
                    ui.label(format!("Compression {reduction:.1} dB"));
                    widgets::reduction_bar(ui, reduction, 160.0);
                });
                ui.add_space(6.0);
            }
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                card(ui, "Gain d'entrée", None, |ui| {
                    changed |= param(ui, "Gain", &mut fx.input_gain_db, -24.0..=24.0, " dB");
                });
                card(ui, "Noise gate", Some(&mut fx.gate_enabled), |ui| {
                    let g = &mut fx.gate;
                    changed |= param(ui, "Seuil", &mut g.threshold_db, -90.0..=0.0, " dB");
                    changed |= param(ui, "Atténuation", &mut g.range_db, -100.0..=0.0, " dB");
                    changed |= param(ui, "Attaque", &mut g.attack_ms, 0.0..=50.0, " ms");
                    changed |= param(ui, "Maintien", &mut g.hold_ms, 0.0..=1_000.0, " ms");
                    changed |= param(ui, "Relâchement", &mut g.release_ms, 5.0..=1_000.0, " ms");
                });
                card(ui, "Limiteur", Some(&mut fx.limiter_enabled), |ui| {
                    let l = &mut fx.limiter;
                    changed |= param(ui, "Plafond", &mut l.ceiling_db, -20.0..=0.0, " dB");
                    changed |= param(ui, "Relâchement", &mut l.release_ms, 5.0..=500.0, " ms");
                });

                let ui = &mut cols[1];
                card(ui, "Égaliseur", Some(&mut fx.eq_enabled), |ui| {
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
                    eq_curve(ui, e, sample_rate);
                });
                card(ui, "Compresseur", Some(&mut fx.compressor_enabled), |ui| {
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
                    theme::RED,
                    format!("Liste des périphériques indisponible : {err}"),
                );
            }
            card(ui, "Entrées", None, |ui| {
                inputs_editor(ui, draft, devices);
            });
            card(ui, "Sorties", None, |ui| {
                outputs_editor(ui, &mut draft.config.outputs, devices);
            });
            card(ui, "Applis retenues", None, |ui| {
                remembered_apps(ui, &mut draft.config);
            });
            card(ui, "Général", None, |ui| {
                let g = &mut draft.config.general;
                ui.checkbox(&mut g.start_with_windows, "Lancer mixkik avec Windows");
                ui.end_row();
                ui.checkbox(
                    &mut g.start_minimized,
                    "Démarrer caché dans la zone de notification",
                );
                ui.end_row();
                ui.add(Slider::new(&mut g.buffer_ms, 5..=100).text("réserve (ms)"))
                    .on_hover_text(
                        "Latence ajoutée entre une entrée et une sortie. 20 ms convient \
                         presque toujours ; monte si tu entends des craquements.",
                    );
                ui.end_row();
                ui.label(
                    RichText::new(format!("Fichier de réglages : {config_path}"))
                        .small()
                        .color(theme::TEXT_FAINT),
                );
                ui.end_row();
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                apply = widgets::toggle_button(ui, "Appliquer", true, theme::BLUE, 120.0).clicked();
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
            self.view = View::Mixer;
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

        egui::Panel::top("en-tete")
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0, theme::STRIP_BORDER)),
            )
            .show(ui, |ui| self.header(ui));
        if let Some(notice) = self.notice.clone() {
            egui::Panel::bottom("message").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(theme::RED, notice);
                    if ui.small_button("OK").clicked() {
                        self.notice = None;
                    }
                });
            });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(16))
            .show(ui, |ui| match self.view {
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

// ------------------------------------------------------ Morceaux de tranche

fn with_engine(engine: &Option<Engine>, f: impl FnOnce(&Engine)) {
    if let Some(e) = engine {
        f(e);
    }
}

fn status_style(status: Status) -> (Color32, &'static str) {
    match status {
        Status::Running => (theme::GREEN, "actif"),
        Status::Waiting => (theme::ORANGE, "en attente"),
        Status::Error => (theme::RED, "erreur"),
        Status::Stopped => (theme::TEXT_FAINT, "arrêté"),
    }
}

fn status_line(ui: &mut egui::Ui, status: Status, detail: &str) {
    let (color, text) = status_style(status);
    ui.horizontal(|ui| {
        widgets::led(ui, color);
        ui.add(
            egui::Label::new(
                RichText::new(format!("{text} · {detail}"))
                    .small()
                    .color(theme::TEXT_DIM),
            )
            .truncate(),
        )
        .on_hover_text(detail);
    });
}

/// Statut d'une appli : joue, silencieuse, ou en cours de connexion.
fn app_status_line(ui: &mut egui::Ui, live: &mixkik_engine::InputShared) {
    let (color, text) = match live.state.status() {
        Status::Running if live.app.active.load(Relaxed) => (theme::GREEN, "joue"),
        Status::Running => (theme::TEXT_FAINT, "silencieuse"),
        Status::Waiting => (theme::ORANGE, "connexion…"),
        Status::Error => (theme::RED, "erreur"),
        Status::Stopped => (theme::TEXT_FAINT, "arrêtée"),
    };
    ui.horizontal(|ui| {
        widgets::led(ui, color);
        ui.label(RichText::new(text).small().color(theme::TEXT_DIM));
    })
    .response
    .on_hover_text(live.state.detail());
}

/// Encadré affiché quand aucune appli ne sort de son.
fn no_apps_hint(ui: &mut egui::Ui, size: Vec2) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, theme::STRIP_BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(STRIP_WIDTH * 1.5 - 32.0);
            ui.set_height(size.y - 32.0);
            ui.vertical_centered(|ui| {
                ui.add_space(size.y / 2.0 - 60.0);
                ui.label(
                    RichText::new("Aucune appli")
                        .strong()
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Lance un jeu, Discord, de la musique… Chaque appli qui sort \
                         du son apparaît ici toute seule.",
                    )
                    .small()
                    .color(theme::TEXT_FAINT),
                );
            });
        });
}

/// Haut d'une tranche, de hauteur fixe : pastille, nom, sous-titre, statut.
fn strip_head(
    ui: &mut egui::Ui,
    badge: &Badge<'_>,
    name: &str,
    subtitle: &str,
    accent: Color32,
    status: impl FnOnce(&mut egui::Ui),
) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, STRIP_HEAD),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_min_size(Vec2::new(width, STRIP_HEAD));
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                widgets::badge(ui, badge, accent, 34.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(name).strong().size(14.0)).truncate())
                        .on_hover_text(name);
                    ui.add(
                        egui::Label::new(RichText::new(subtitle).small().color(theme::TEXT_FAINT))
                            .truncate(),
                    );
                });
            });
            ui.add_space(4.0);
            status(ui);
        },
    );
}

/// Place un élément de largeur connue au centre de la tranche.
fn centered(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        add(ui);
    });
}

/// Petit titre de section dans une tranche.
fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(text)
            .small()
            .strong()
            .color(theme::TEXT_FAINT),
    );
}

/// Un envoi : interrupteur, nom de la sortie, niveau, puis le curseur.
/// Renvoie vrai si modifié.
fn send_row(
    ui: &mut egui::Ui,
    engine: &Option<Engine>,
    input: usize,
    output: usize,
    send: &mut Send,
    output_name: &str,
    accent: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if widgets::switch(ui, send.enabled, accent)
            .on_hover_text(format!("Envoyer vers « {output_name} »"))
            .clicked()
        {
            send.enabled = !send.enabled;
            with_engine(engine, |e| e.set_send(input, output, send.enabled));
            changed = true;
        }
        let color = if send.enabled {
            theme::TEXT
        } else {
            theme::TEXT_FAINT
        };
        const VALUE_WIDTH: f32 = 34.0;
        let name_width = (ui.available_width() - VALUE_WIDTH - 6.0).max(10.0);
        ui.allocate_ui(Vec2::new(name_width, 16.0), |ui| {
            ui.set_width(name_width);
            ui.add(egui::Label::new(RichText::new(output_name).small().color(color)).truncate());
        });
        ui.allocate_ui_with_layout(
            Vec2::new(VALUE_WIDTH, 16.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(widgets::short_db(send.gain_db))
                        .small()
                        .monospace()
                        .color(theme::TEXT_DIM),
                );
            },
        );
    });
    let width = ui.available_width();
    let r = widgets::send_slider(ui, &mut send.gain_db, width, accent, send.enabled)
        .on_hover_text("Glisser (Maj : précis) · double-clic : 0 dB");
    if r.changed() {
        with_engine(engine, |e| e.set_send_gain_db(input, output, send.gain_db));
        changed = true;
    }
    changed
}

// ------------------------------------------------------ Éditeurs de réglages

fn inputs_editor(ui: &mut egui::Ui, draft: &mut Draft, devices: &DeviceLists) {
    ui.label(
        RichText::new(
            "Les applis n'ont pas besoin d'être ajoutées : chacune apparaît toute \
             seule dans le mixeur dès qu'elle sort du son.",
        )
        .small()
        .color(theme::TEXT_FAINT),
    );
    ui.end_row();
    let mut remove = None;
    let count = draft.config.inputs.len();
    for (i, input) in draft.config.inputs.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            widgets::led(ui, theme::input_accent(i));
            ui.add(egui::TextEdit::singleline(&mut input.name).desired_width(130.0));
            if let mixkik_config::Source::Device { name } = &mut input.source {
                device_combo(ui, ("in", i), name, &devices.capture);
            }
            ui.checkbox(&mut input.effects, "effets micro");
            if count > 1 && ui.small_button("Supprimer").clicked() {
                remove = Some(i);
            }
        });
        ui.end_row();
    }
    if let Some(i) = remove {
        draft.config.inputs.remove(i);
    }
    if ui.button("+ Entrée micro / périphérique").clicked() {
        draft.config.inputs.push(Input {
            name: "Périphérique".into(),
            ..Input::default()
        });
    }
    ui.end_row();
}

/// Applis dont l'utilisateur a changé les réglages, avec un bouton pour les
/// oublier.
fn remembered_apps(ui: &mut egui::Ui, config: &mut Config) {
    if config.apps.is_empty() {
        ui.label(
            RichText::new(
                "Aucune pour l'instant. Dès que tu règles une appli dans le mixeur, \
                 mixkik s'en souvient pour la prochaine fois.",
            )
            .small()
            .color(theme::TEXT_FAINT),
        );
        ui.end_row();
        return;
    }
    let mut forget = None;
    for app in &config.apps {
        ui.horizontal(|ui| {
            widgets::led(ui, theme::app_accent(&app.app));
            ui.label(&app.app);
            let to: Vec<&str> = app
                .sends
                .iter()
                .filter(|s| s.enabled)
                .filter_map(|s| config.outputs.iter().find(|o| o.id == s.output))
                .map(|o| o.name.as_str())
                .collect();
            let to = if to.is_empty() {
                "nulle part".to_string()
            } else {
                to.join(", ")
            };
            ui.label(
                RichText::new(format!("{} · vers {to}", widgets::db_text(app.gain_db)))
                    .small()
                    .color(theme::TEXT_DIM),
            );
            if ui.small_button("Oublier").clicked() {
                forget = Some(app.app.clone());
            }
        });
        ui.end_row();
    }
    if let Some(key) = forget {
        config.forget_app(&key);
    }
}

fn outputs_editor(ui: &mut egui::Ui, outputs: &mut Vec<Output>, devices: &DeviceLists) {
    ui.label(
        RichText::new(
            "Pour le casque, choisis ton vrai casque (pas « Par défaut ») : la \
             sortie par défaut de Windows sera le câble muet où jouent les applis.",
        )
        .small()
        .color(theme::TEXT_FAINT),
    );
    ui.end_row();
    let mut remove = None;
    let mut new_monitor = None;
    let count = outputs.len();
    for (o, output) in outputs.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            widgets::led(ui, theme::output_accent(output.monitor));
            ui.add(egui::TextEdit::singleline(&mut output.name).desired_width(130.0));
            device_combo(ui, ("out", o), &mut output.device, &devices.render);
            if ui
                .checkbox(&mut output.monitor, "écoute (casque)")
                .on_hover_text(
                    "La sortie où tu écoutes. Une appli jamais réglée y est \
                     envoyée, et nulle part ailleurs.",
                )
                .changed()
                && output.monitor
            {
                new_monitor = Some(o);
            }
            if count > 1 && ui.small_button("Supprimer").clicked() {
                remove = Some(o);
            }
        });
        ui.end_row();
    }
    if let Some(m) = new_monitor {
        for (o, output) in outputs.iter_mut().enumerate() {
            output.monitor = o == m;
        }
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
    ui.end_row();
}

// -------------------------------------------------------------- Widgets

/// Carte avec titre (et case d'activation facultative) contenant une grille.
fn card(
    ui: &mut egui::Ui,
    title: &str,
    enabled: Option<&mut bool>,
    add: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(theme::STRIP)
        .stroke(Stroke::new(1.0, theme::STRIP_BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let active = match enabled {
                Some(e) => {
                    ui.checkbox(e, RichText::new(title).strong().size(15.0));
                    *e
                }
                None => {
                    ui.label(RichText::new(title).strong().size(15.0));
                    true
                }
            };
            ui.add_space(8.0);
            ui.add_enabled_ui(active, |ui| {
                egui::Grid::new(title)
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, add);
            });
        });
    ui.add_space(10.0);
}

fn param(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    range: RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    ui.label(RichText::new(label).color(theme::TEXT_DIM));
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
    ui.label(RichText::new(label).color(theme::TEXT_DIM));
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
    ui.label("");
    let size = Vec2::new(ui.available_width().max(200.0), 90.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, theme::TRACK);
    for db in [-10.0f32, 0.0, 10.0] {
        let y = rect.center().y - db / 15.0 * rect.height() * 0.45;
        let color = if db == 0.0 {
            theme::STRIP_BORDER
        } else {
            theme::STRIP
        };
        painter.hline(rect.x_range(), y, Stroke::new(1.0, color));
    }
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
    painter.add(egui::Shape::line(points, Stroke::new(2.0, theme::BLUE)));
    ui.end_row();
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
            // Un périphérique réglé mais absent (ex. câble virtuel pas encore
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
