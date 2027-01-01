//! Bedienleiste (egui).

use std::collections::BTreeSet;

use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{
    Align, Color32, Frame, Layout, Margin, Panel, PopupCloseBehavior, Rect, Response, RichText,
    Sense, Shape, Slider, Stroke, Ui, pos2, vec2,
};

use crate::hbbtv::key;
use crate::i18n::{Language, Texts};
use crate::layout::{Fit, Monitor, Others, Repeat};
use crate::vlc::{Player, State};

pub enum Action {
    Open,
    SelectMonitor(String),
    /// Bildschirm für den Fokus-Modus an- oder abwählen.
    FocusScreen(String),
    EndFocus,
    /// Lichteinstellung eines Bildschirms.
    Tune(String, crate::layout::Tuning),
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
    CheckUpdate,
    InstallUpdate,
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
    OpenAddress,
    SubmitAddress,
    CloseAddress,
    ToggleList,
    PlayEntry(usize),
    /// Die Wiederholen-Taste.
    Repeat,
    /// Um so viele Einträge in der Liste weiter.
    Step(isize),
    /// Sender und Programm einblenden.
    Info,
    /// Die HbbTV-Seite des Senders öffnen.
    Hbbtv,
    /// Taste der Fernbedienung an die offene Seite.
    Remote(u32),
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
    /// Name des Lieds oder Senders, oben eingeblendet.
    pub title: Option<&'a str>,
    pub loading: bool,
    /// Name des Geladenen, wenn es gestoppt oder zu Ende ist.
    pub stopped: Option<&'a str>,
    pub has_list: bool,
    pub list_open: bool,
    /// Stand der Wiederholen-Taste; `None`, wenn es nichts zu wiederholen gibt.
    pub repeat: Option<Repeat>,
    /// Die Liste hat mehr als einen Eintrag.
    pub several: bool,
    /// Der laufende Sender hat eine erreichbare HbbTV-Seite.
    pub hbbtv: bool,
    /// Die rote Taste in der Leiste.
    pub red_key: bool,
    /// Grün, Gelb und Blau.
    pub colour_keys: bool,
    /// Zeitleiste zeigen. Bei einer laufenden Sendung stünde sie immer am Ende, und eine
    /// offene HbbTV-Seite bringt ihre eigene mit.
    pub seek: bool,
    /// Einblendung zum laufenden Eintrag einer Liste.
    pub info: Option<Info<'a>>,
}

pub struct Info<'a> {
    pub name: &'a str,
    pub group: &'a str,
    pub logo: Option<egui::TextureHandle>,
    pub now: Option<Show<'a>>,
    pub next: Option<Show<'a>>,
}

pub struct Show<'a> {
    /// Fertig formatierte Uhrzeit.
    pub time: String,
    pub title: &'a str,
    pub progress: f32,
}

/// Senderkarte unten links, wie beim Umschalten am Fernseher.
fn banner(ui: &mut Ui, t: &Texts, info: &Info, hbbtv: bool) {
    let area = ui.available_rect_before_wrap();
    let size = vec2((area.width() - 48.0).min(680.0), 112.0);
    let card = Rect::from_min_size(area.left_bottom() + vec2(24.0, -24.0 - size.y), size);
    let painter = ui.painter().with_clip_rect(card.intersect(area));
    painter.rect_filled(card, 12.0, Color32::from_black_alpha(215));

    let logo = Rect::from_min_size(card.min + vec2(16.0, 20.0), vec2(112.0, 72.0));
    crate::playlist_ui::logo(&painter, logo, info.logo.as_ref());

    let text = painter.with_clip_rect(card.shrink2(vec2(14.0, 0.0)).intersect(area));
    let left = logo.max.x + 16.0;
    let write = |content: String, size: f32, color: Color32, y: f32| {
        let font = egui::FontId::proportional(size);
        text.text(pos2(left, card.min.y + y), egui::Align2::LEFT_CENTER, content, font, color);
    };
    write(info.name.to_owned(), 23.0, Color32::WHITE, 24.0);
    if hbbtv {
        let dot = pos2(card.max.x - 68.0, card.min.y + 24.0);
        text.circle_filled(dot, 7.0, RED);
        let font = egui::FontId::proportional(14.0);
        text.text(dot + vec2(13.0, 0.0), egui::Align2::LEFT_CENTER, "R", font, Color32::WHITE);
    }
    match &info.now {
        Some(show) => {
            let line = format!("{}  {}  {}", t.on_now, show.time, show.title);
            write(line, 16.0, Color32::from_gray(225), 54.0);
            let track = Rect::from_min_max(pos2(left, card.min.y + 70.0), pos2(card.max.x - 16.0, card.min.y + 73.0));
            painter.rect_filled(track, 1.5, Color32::from_white_alpha(40));
            let mut done = track;
            done.set_width(track.width() * show.progress);
            painter.rect_filled(done, 1.5, ACCENT);
        }
        None => write(info.group.to_owned(), 15.0, Color32::from_gray(160), 54.0),
    }
    if let Some(show) = &info.next {
        let line = format!("{}  {}  {}", t.up_next, show.time, show.title);
        write(line, 14.0, Color32::from_gray(150), 92.0);
    }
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
/// `side` kommt zwischen Leiste und Meldungen an den Rand.
pub fn draw(
    ui: &mut Ui,
    view: &View,
    actions: &mut Vec<Action>,
    side: impl FnOnce(&mut Ui, &mut Vec<Action>),
) -> f32 {
    let height = if view.show_controls { controls(ui, view, actions) } else { 0.0 };
    side(ui, actions);
    if let Some(info) = &view.info {
        banner(ui, view.texts, info, view.hbbtv);
    }

    if let Some(title) = view.title {
        let top = ui.max_rect().center_top() + vec2(0.0, 28.0);
        let font = egui::FontId::proportional(22.0);
        let color = Color32::from_white_alpha(190);
        ui.painter().text(top, egui::Align2::CENTER_TOP, title, font, color);
    }

    let message = match view.error {
        _ if view.loading => Some(RichText::new(view.texts.loading)),
        Some(e) => Some(RichText::new(e).color(Color32::from_rgb(255, 140, 120))),
        None if !view.has_video && view.player.path().is_none() => {
            Some(RichText::new(format!("{}\n\n{}", view.texts.drop_hint, view.texts.key_hint)))
        }
        None => view.stopped.filter(|_| !view.has_video).map(|name| {
            let list = if view.has_list { " · L" } else { "" };
            RichText::new(format!(
                "{name}\n\n{}\n{}{list}",
                view.texts.play_again, view.texts.load_new
            ))
        }),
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
        if view.seek {
            seek_row(ui, view, actions);
        }
        ui.horizontal(|ui| button_row(ui, view, actions));
    });
    response.response.rect.height()
}

const RED: Color32 = Color32::from_rgb(200, 35, 45);
const ACCENT: Color32 = Color32::from_rgb(255, 165, 60);

/// Leuchtet, solange wiederholt wird; in einer Liste steht eine 1 darin, wenn nur der
/// laufende Eintrag gemeint ist.
fn repeat_button(ui: &mut Ui, view: &View, repeat: Repeat, actions: &mut Vec<Action>) {
    let t = view.texts;
    let one = view.several && repeat == Repeat::One;
    let hint = match repeat {
        Repeat::Off => t.repeat_off,
        _ if !view.several => t.repeat_on,
        Repeat::All => t.repeat_all,
        Repeat::One => t.repeat_one,
    };
    let tint = (repeat != Repeat::Off).then_some(ACCENT);
    let response = tinted_button(ui, Icon::Repeat, tint);
    if one {
        let font = egui::FontId::proportional(9.0);
        ui.painter().text(response.rect.center(), egui::Align2::CENTER_CENTER, "1", font, ACCENT);
    }
    if response.on_hover_text(hint).clicked() {
        actions.push(Action::Repeat);
    }
}

/// Eine Farbtaste der Fernbedienung, wie dort ohne Aufschrift.
fn colour_button(ui: &mut Ui, fill: Color32) -> Response {
    let size = vec2(32.0, ui.spacing().interact_size.y);
    ui.add(egui::Button::new("").fill(fill).min_size(size))
}

fn colour_buttons(ui: &mut Ui, actions: &mut Vec<Action>) {
    let buttons = [
        (Color32::from_rgb(30, 140, 70), key::GREEN),
        (Color32::from_rgb(235, 195, 40), key::YELLOW),
        (Color32::from_rgb(35, 95, 200), key::BLUE),
    ];
    for (fill, code) in buttons {
        if colour_button(ui, fill).clicked() {
            actions.push(Action::Remote(code));
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Stop,
    Speaker,
    Muted,
    Previous,
    Next,
    Repeat,
}

/// Knopf mit selbst gezeichnetem Symbol (die eingebaute Schrift hat keine).
fn icon_button(ui: &mut Ui, icon: Icon) -> Response {
    tinted_button(ui, icon, None)
}

/// Wie `icon_button`, auf Wunsch mit eigener Farbe für das Symbol.
fn tinted_button(ui: &mut Ui, icon: Icon, tint: Option<Color32>) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 20.0), Sense::click());
    let style = ui.style().interact(&response);
    let painter = ui.painter();
    painter.rect_filled(rect, style.corner_radius, style.weak_bg_fill);

    let color = tint.unwrap_or(style.fg_stroke.color);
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
        Icon::Previous => {
            bar(-6.0, -4.0);
            fill(vec![at(5.0, -6.0), at(5.0, 6.0), at(-4.0, 0.0)]);
        }
        Icon::Next => {
            fill(vec![at(-5.0, -6.0), at(4.0, 0.0), at(-5.0, 6.0)]);
            bar(4.0, 6.0);
        }
        Icon::Repeat => {
            // Zwei Haken mit Pfeilspitze, die sich zu einem Kreislauf ergänzen.
            let line = Stroke::new(1.5, color);
            painter.add(Shape::line(vec![at(-7.0, 1.0), at(-7.0, -4.0), at(3.0, -4.0)], line));
            painter.add(Shape::line(vec![at(7.0, -1.0), at(7.0, 4.0), at(-3.0, 4.0)], line));
            fill(vec![at(3.0, -7.0), at(8.0, -4.0), at(3.0, -1.0)]);
            fill(vec![at(-3.0, 1.0), at(-3.0, 7.0), at(-8.0, 4.0)]);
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
    // In schmalen Fenstern rücken Lautstärke und Bildschirmwahl zusammen.
    let compact = ui.available_width() < 1300.0;
    if ui.button(t.open).clicked() {
        actions.push(Action::Open);
    }
    if ui.button(t.address).on_hover_text(t.address_hint).clicked() {
        actions.push(Action::OpenAddress);
    }
    if view.has_list {
        if ui.selectable_label(view.list_open, t.list).on_hover_text(t.list_hint).clicked() {
            actions.push(Action::ToggleList);
        }
        if icon_button(ui, Icon::Previous).on_hover_text(t.previous).clicked() {
            actions.push(Action::Step(-1));
        }
    }
    let playing = matches!(view.player.state(), State::Playing | State::Loading);
    let icon = if playing { Icon::Pause } else { Icon::Play };
    if icon_button(ui, icon).on_hover_text(t.space_key).clicked() {
        actions.push(Action::TogglePause);
    }
    if icon_button(ui, Icon::Stop).on_hover_text(t.stop).clicked() {
        actions.push(Action::Stop);
    }
    if view.has_list && icon_button(ui, Icon::Next).on_hover_text(t.next).clicked() {
        actions.push(Action::Step(1));
    }
    if let Some(repeat) = view.repeat {
        repeat_button(ui, view, repeat, actions);
    }

    ui.separator();
    let icon = if view.muted { Icon::Muted } else { Icon::Speaker };
    if icon_button(ui, icon).on_hover_text(t.mute_hint).clicked() {
        actions.push(Action::ToggleMute);
    }
    let mut volume = view.volume;
    ui.spacing_mut().slider_width = if compact { 70.0 } else { 90.0 };
    let slider = Slider::new(&mut volume, 0..=150).suffix(" %").show_value(!compact);
    if ui.add(slider).on_hover_text(format!("{volume} %")).changed() {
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
    if view.red_key && colour_button(ui, RED).on_hover_text(t.hbbtv_hint).clicked() {
        actions.push(Action::Hbbtv);
    }
    if view.colour_keys {
        colour_buttons(ui, actions);
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = if view.fullscreen { t.window } else { t.fullscreen };
        if ui.button(label).on_hover_text(t.fullscreen_hint).clicked() {
            actions.push(Action::ToggleFullscreen);
        }
        if ui.button(t.settings).on_hover_text(t.settings_hint).clicked() {
            actions.push(Action::OpenSettings);
        }
        let hint = format!("{}: {} {}\n{}", t.other_screens, view.monitors.len(), t.monitors, t.others_hint);
        if compact {
            // Ein Knopf, der durch die Arten schaltet.
            if ui.button(others_name(t, view.others)).on_hover_text(hint).clicked() {
                actions.push(Action::NextOthers);
            }
            return;
        }
        // Von rechts nach links eingefügt, deshalb in umgekehrter Reihenfolge.
        for mode in Others::ALL.into_iter().rev() {
            let text = others_name(t, mode);
            if ui.selectable_label(view.others == mode, text).on_hover_text(&hint).clicked() {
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
