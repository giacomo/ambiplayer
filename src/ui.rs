//! Bedienleiste (egui).

use std::collections::BTreeSet;

use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{
    Align, Color32, Frame, Layout, Margin, Panel, PopupCloseBehavior, Rect, Response, RichText,
    Sense, Shape, Slider, Stroke, Ui, pos2, vec2,
};

use crate::i18n::{Language, Texts};
use crate::layout::{Fit, Monitor, Others};
use crate::vlc::{Player, State};

pub enum Action {
    Open,
    TogglePause,
    Stop,
    Seek(i64),
    Volume(i32),
    ToggleMute,
    ToggleFullscreen,
    Others(Others),
    NextOthers,
    ToggleCinema,
    CinemaLevel(f32),
    OpenSettings,
    Language(Language),
    CloseSettings,
    Preview(bool),
    ResetLayout,
    /// Index und neue Position auf der Zeichenfläche.
    MoveMonitor(usize, f32, f32),
    /// Index und Einrast-Abstand.
    DropMonitor(usize, f32),
    Brightness(f32),
    ToggleSpan,
    ToggleScreen(String),
    Fit(Fit),
    CropBars(bool),
    Zoom(f32),
    Reach(f32),
    AudioTrack(i32),
    SubtitleTrack(i32),
}

pub struct View<'a> {
    pub texts: &'static Texts,
    pub player: &'a Player,
    pub show_controls: bool,
    pub has_video: bool,
    pub fullscreen: bool,
    pub others: Others,
    pub cinema: bool,
    pub cinema_level: f32,
    pub volume: i32,
    pub muted: bool,
    pub monitors: &'a [Monitor],
    /// Index des Bildschirms mit dem Video.
    pub video: Option<usize>,
    pub span_on: bool,
    pub span: &'a BTreeSet<String>,
    pub fit: Fit,
    pub crop_bars: bool,
    pub zoom: f32,
    pub error: Option<&'a str>,
    /// Name des Lieds, solange der Visualizer läuft.
    pub title: Option<&'a str>,
}

fn clock(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Zeichnet die Oberfläche und liefert die Höhe der Leiste in Punkten.
pub fn draw(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) -> f32 {
    let height = if view.show_controls { controls(ui, view, actions) } else { 0.0 };

    if let Some(title) = view.title {
        let top = ui.max_rect().center_top() + vec2(0.0, 28.0);
        let font = egui::FontId::proportional(22.0);
        let color = Color32::from_white_alpha(190);
        ui.painter().text(top, egui::Align2::CENTER_TOP, title, font, color);
    }

    let message = match view.error {
        Some(e) => Some(RichText::new(e).color(Color32::from_rgb(255, 140, 120))),
        None if !view.has_video && view.player.path().is_none() => {
            Some(RichText::new(format!("{}\n\n{}", view.texts.drop_hint, view.texts.key_hint)))
        }
        None => None,
    };
    if let Some(text) = message {
        ui.centered_and_justified(|ui| ui.label(text.size(18.0)));
    }
    height
}

fn controls(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) -> f32 {
    let frame = Frame::new()
        .fill(Color32::from_black_alpha(210))
        .inner_margin(Margin::symmetric(12, 8));
    let panel = Panel::bottom("controls").frame(frame).show_separator_line(false);
    let response = panel.show(ui, |ui| {
        seek_row(ui, view, actions);
        ui.horizontal(|ui| button_row(ui, view, actions));
    });
    response.response.rect.height()
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Stop,
    Speaker,
    Muted,
}

/// Knopf mit selbst gezeichnetem Symbol (die eingebaute Schrift hat keine).
fn icon_button(ui: &mut Ui, icon: Icon) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 20.0), Sense::click());
    let style = ui.style().interact(&response);
    let painter = ui.painter();
    painter.rect_filled(rect, style.corner_radius, style.weak_bg_fill);

    let color = style.fg_stroke.color;
    let c = rect.center();
    let at = |x: f32, y: f32| pos2(c.x + x, c.y + y);
    let fill = |points| painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    let bar = |x0, x1| {
        painter.rect_filled(Rect::from_min_max(at(x0, -5.0), at(x1, 5.0)), 0.0, color)
    };
    match icon {
        Icon::Play => {
            fill(vec![at(-4.0, -6.0), at(6.0, 0.0), at(-4.0, 6.0)]);
        }
        Icon::Pause => {
            bar(-5.0, -2.0);
            bar(2.0, 5.0);
        }
        Icon::Stop => {
            bar(-5.0, 5.0);
        }
        Icon::Speaker | Icon::Muted => {
            painter.rect_filled(Rect::from_min_max(at(-7.0, -2.5), at(-3.0, 2.5)), 0.0, color);
            fill(vec![at(-3.0, -2.5), at(1.0, -6.0), at(1.0, 6.0), at(-3.0, 2.5)]);
            let line = Stroke::new(1.5, color);
            if let Icon::Muted = icon {
                painter.line_segment([at(3.0, -3.0), at(8.0, 3.0)], line);
                painter.line_segment([at(3.0, 3.0), at(8.0, -3.0)], line);
            } else {
                painter.line_segment([at(3.5, -3.0), at(3.5, 3.0)], line);
                painter.line_segment([at(6.5, -5.0), at(6.5, 5.0)], line);
            }
        }
    }
    response
}

fn seek_row(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) {
    let length = view.player.length_ms();
    let time = view.player.time_ms().min(length);
    ui.horizontal(|ui| {
        ui.monospace(clock(time));
        ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(60.0);
        let mut position = time as f64;
        let slider = Slider::new(&mut position, 0.0..=length.max(1) as f64)
            .show_value(false)
            .trailing_fill(true);
        if ui.add_enabled(length > 0, slider).changed() {
            actions.push(Action::Seek(position as i64));
        }
        ui.monospace(clock(length));
    });
}

fn button_row(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) {
    let t = view.texts;
    if ui.button(t.open).clicked() {
        actions.push(Action::Open);
    }
    let playing = matches!(view.player.state(), State::Playing | State::Loading);
    let icon = if playing { Icon::Pause } else { Icon::Play };
    if icon_button(ui, icon).on_hover_text(t.space_key).clicked() {
        actions.push(Action::TogglePause);
    }
    if icon_button(ui, Icon::Stop).on_hover_text(t.stop).clicked() {
        actions.push(Action::Stop);
    }

    ui.separator();
    let icon = if view.muted { Icon::Muted } else { Icon::Speaker };
    if icon_button(ui, icon).on_hover_text(t.mute_hint).clicked() {
        actions.push(Action::ToggleMute);
    }
    let mut volume = view.volume;
    ui.spacing_mut().slider_width = 90.0;
    if ui.add(Slider::new(&mut volume, 0..=150).suffix(" %")).changed() {
        actions.push(Action::Volume(volume));
    }

    ui.separator();
    ui.menu_button(t.audio_track, |ui| {
        let (current, tracks) = view.player.audio_tracks();
        track_list(ui, t, current, tracks, actions, Action::AudioTrack);
    });
    ui.menu_button(t.subtitles, |ui| {
        let (current, tracks) = view.player.subtitle_tracks();
        track_list(ui, t, current, tracks, actions, Action::SubtitleTrack);
    });

    ui.separator();
    screens_menu(ui, view, actions);

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = if view.fullscreen { t.window } else { t.fullscreen };
        if ui.button(label).on_hover_text(t.fullscreen_hint).clicked() {
            actions.push(Action::ToggleFullscreen);
        }
        if ui.button(t.settings).on_hover_text(t.settings_hint).clicked() {
            actions.push(Action::OpenSettings);
        }
        // Von rechts nach links eingefügt, deshalb in umgekehrter Reihenfolge.
        for mode in Others::ALL.into_iter().rev() {
            let text = others_name(t, mode);
            let hint = format!("{}: {} {}\n{}", t.other_screens, view.monitors.len(), t.monitors, t.others_hint);
            if ui.selectable_label(view.others == mode, text).on_hover_text(hint).clicked() {
                actions.push(Action::Others(mode));
            }
        }
    });
}

pub fn others_name(t: &Texts, mode: Others) -> &'static str {
    match mode {
        Others::Ambilight => t.mode_ambilight,
        Others::Black => t.mode_black,
        Others::Off => t.mode_off,
    }
}

/// Auswahl, über welche Bildschirme der Film läuft.
fn screens_menu(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) {
    let t = view.texts;
    let spread = view
        .monitors
        .iter()
        .enumerate()
        .filter(|(i, m)| view.video != Some(*i) && view.span_on && view.span.contains(&m.id))
        .count();
    let label = if spread > 0 {
        format!("{} ({})", t.screens, spread + 1)
    } else {
        t.screens.to_owned()
    };
    // Bleibt offen, damit man mehrere ankreuzen kann.
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new(label).config(config).ui(ui, |ui| {
        ui.label(t.show_film_on);
        for (i, m) in view.monitors.iter().enumerate() {
            let is_video = view.video == Some(i);
            let mut on = is_video || (view.span_on && view.span.contains(&m.id));
            let text = format!("{} {} · {}×{}", t.monitor, m.number, m.real.w, m.real.h);
            let checkbox = egui::Checkbox::new(&mut on, text);
            if ui.add_enabled(!is_video, checkbox).changed() {
                actions.push(Action::ToggleScreen(m.id.clone()));
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            for fit in Fit::ALL {
                let label = match fit {
                    Fit::Keep => t.keep_shape,
                    Fit::Perfect => t.perfect_fit,
                    Fit::Panorama => t.panorama,
                };
                if ui.selectable_label(view.fit == fit, label).clicked() {
                    actions.push(Action::Fit(fit));
                }
            }
        });
        let mut crop_bars = view.crop_bars;
        let checkbox = ui.checkbox(&mut crop_bars, t.crop_bars);
        if checkbox.on_hover_text(t.crop_bars_hint).changed() {
            actions.push(Action::CropBars(crop_bars));
        }
        ui.spacing_mut().slider_width = 160.0;
        let mut zoom = view.zoom;
        let slider = Slider::new(&mut zoom, 0.0..=1.0).show_value(false).text(t.zoom);
        if ui.add_enabled(view.fit == Fit::Keep, slider).changed() {
            actions.push(Action::Zoom(zoom));
        }
        let hint = match view.fit {
            Fit::Keep => t.zoom_hint,
            Fit::Perfect => t.perfect_hint,
            Fit::Panorama => t.panorama_hint,
        };
        ui.label(RichText::new(hint).small().weak());
        ui.label(RichText::new(t.span_hint).small().weak());
        ui.separator();
        let mut cinema = view.cinema;
        if ui.checkbox(&mut cinema, t.cinema).on_hover_text(t.cinema_hint).changed() {
            actions.push(Action::ToggleCinema);
        }
        if let Some(level) = level_slider(ui, t, view.cinema_level, view.cinema) {
            actions.push(Action::CinemaLevel(level));
        }
    });
}

/// Regler für die Helligkeit der Balken im Cinema Mode, in Prozent angezeigt.
pub fn level_slider(ui: &mut Ui, t: &Texts, level: f32, enabled: bool) -> Option<f32> {
    let mut percent = (level * 100.0).round();
    let slider = Slider::new(&mut percent, 0.0..=100.0).integer().suffix(" %").text(t.cinema_level);
    ui.add_enabled(enabled, slider).on_hover_text(t.cinema_level_hint).changed().then_some(percent / 100.0)
}

fn track_list(
    ui: &mut Ui,
    texts: &Texts,
    current: i32,
    tracks: Vec<(i32, String)>,
    actions: &mut Vec<Action>,
    make: fn(i32) -> Action,
) {
    if tracks.is_empty() {
        ui.label(texts.no_tracks);
    }
    for (id, name) in tracks {
        if ui.radio(id == current, name).clicked() {
            actions.push(make(id));
            ui.close();
        }
    }
}
