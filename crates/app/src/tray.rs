//! Icône dans la zone de notification (à côté de l'horloge).

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Ce que l'utilisateur demande depuis l'icône.
pub enum TrayMsg {
    Show,
    Quit,
}

/// L'icône reste affichée tant que cette valeur existe.
pub struct Tray {
    _icon: TrayIcon,
    pub rx: Receiver<TrayMsg>,
}

/// Crée l'icône. Les clics réveillent l'interface même quand la fenêtre est cachée.
pub fn create(ctx: &egui::Context) -> anyhow::Result<Tray> {
    let show = MenuItem::new("Ouvrir mixkik", true, None);
    let quit = MenuItem::new("Quitter", true, None);
    let menu = Menu::new();
    menu.append_items(&[&show, &PredefinedMenuItem::separator(), &quit])?;

    let (tx, rx) = channel();
    let (show_id, quit_id) = (show.id().clone(), quit.id().clone());
    {
        let tx = tx.clone();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let msg = if event.id == show_id {
                TrayMsg::Show
            } else if event.id == quit_id {
                TrayMsg::Quit
            } else {
                return;
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        })));
    }
    let ctx = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tx.send(TrayMsg::Show);
            ctx.request_repaint();
        }
    }));

    let icon = tray_icon::Icon::from_rgba(crate::icon::rgba(32), 32, 32)?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("mixkik")
        .with_icon(icon)
        .build()?;
    Ok(Tray { _icon: tray, rx })
}
