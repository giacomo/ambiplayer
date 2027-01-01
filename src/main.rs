//! AmbiPlayer: kleiner Videoplayer mit Ambilight auf den übrigen Bildschirmen.
//!
//! Aufruf: ambiplayer.exe [Dateien oder Adresse] [--fullscreen] [--mute] [--settings] [--focus]
//! Mit `--open` (so trägt es der Installer ein) gehen die Dateien an den laufenden Player.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ambient;
mod app;
mod cache;
mod gpu;
mod guide;
mod hbbtv;
mod i18n;
mod layout;
mod logos;
mod platform;
mod playlist;
mod playlist_ui;
mod settings_ui;
mod taskbar;
mod tray;
mod update;
mod ui;
mod visualizer;
mod vlc;

use std::path::PathBuf;
use std::time::Duration;

use winit::event_loop::EventLoop;

use app::{App, Options, UserEvent};

fn main() {
    if log::set_logger(&platform::StderrLog).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let mut options = Options::default();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--fullscreen") => options.fullscreen = true,
            Some("--mute") => options.muted = true,
            Some("--settings") => options.settings = true,
            Some("--focus") => options.focus = true,
            Some("--open") => options.gather = true,
            _ => options.files.push(arg.into()),
        }
    }

    // Aus dem Menü der Taskleiste: Läuft der Player schon, schaltet er selbst.
    if options.focus && platform::signal_focus() {
        return;
    }

    let name = platform::inbox_name();
    let mut inbox = platform::Inbox::claim(&name);
    // Läuft schon ein Player, bekommt er die Dateien. Beim Öffnen mehrerer Dateien starten
    // viele zugleich, dann ist man nicht gleich an der Reihe.
    if options.gather && inbox.is_none() {
        let files: Vec<_> = options.files.iter().map(absolute).collect();
        for _ in 0..200 {
            if platform::send_files(&name, &files) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
            inbox = platform::Inbox::claim(&name);
            if inbox.is_some() {
                break;
            }
        }
    }

    // winit schaltet Windows auf „per monitor DPI aware“: alle Koordinaten sind echte Pixel.
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("Ereignisschleife");
    let proxy = event_loop.create_proxy();
    // Vor dem Laden von VLC: Die anderen Starts warten schon.
    if let Some(inbox) = inbox {
        let received = proxy.clone();
        inbox.listen(move |files| {
            let _ = received.send_event(UserEvent::Received(files));
        });
    }

    let settings = layout::Settings::load();
    let frames = proxy.clone();
    let notify = Box::new(move || {
        let _ = frames.send_event(UserEvent::Frame);
    });
    let player = match vlc::Player::new(notify, settings.language.texts()) {
        Ok(player) => player,
        Err(e) => {
            platform::error_box(&e);
            return;
        }
    };

    let requests = proxy.clone();
    platform::on_focus_request(move || {
        let _ = requests.send_event(UserEvent::ToggleFocus);
    });
    let mut app = App::new(proxy, options, player, settings);
    if let Err(e) = event_loop.run_app(&mut app) {
        platform::error_box(&e.to_string());
    }
}

/// Der andere Player arbeitet in einem anderen Ordner.
fn absolute(file: &PathBuf) -> PathBuf {
    if playlist::is_url(&file.to_string_lossy()) {
        return file.clone();
    }
    std::path::absolute(file).unwrap_or_else(|_| file.clone())
}
