//! AmbiPlayer: kleiner Videoplayer mit Ambilight auf den übrigen Bildschirmen.
//!
//! Aufruf: ambiplayer.exe [Datei] [--fullscreen] [--mute] [--einstellungen]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ambient;
mod app;
mod gpu;
mod layout;
mod platform;
mod settings_ui;
mod ui;
mod vlc;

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
            Some("--einstellungen") => options.settings = true,
            _ => options.file = Some(arg.into()),
        }
    }

    // winit schaltet Windows auf „per monitor DPI aware“: alle Koordinaten sind echte Pixel.
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("Ereignisschleife");
    let proxy = event_loop.create_proxy();

    let frames = proxy.clone();
    let player = match vlc::Player::new(Box::new(move || {
        let _ = frames.send_event(UserEvent::Frame);
    })) {
        Ok(player) => player,
        Err(e) => {
            platform::error_box(&e);
            return;
        }
    };

    let mut app = App::new(proxy, options, player);
    if let Err(e) = event_loop.run_app(&mut app) {
        platform::error_box(&e.to_string());
    }
}
