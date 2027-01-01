//! Fenster, Eingaben und Ablaufsteuerung.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::platform::windows::{
    IconExtWindows, MonitorHandleExtWindows, WindowAttributesExtWindows,
};
use winit::window::{Fullscreen, Icon, Theme, Window, WindowId, WindowLevel};

use crate::ambient::{Crop, LightMap, Rect, panorama_warp, perfect_picture, span_picture};
use crate::tray::{Labels, Tray, TrayEvent};
use crate::gpu::{AmbientSlot, AmbientUniform, Gpu, Surface, begin_black_pass};
use crate::guide::{self, Guide};
use crate::hbbtv::{self, key as remote};
use crate::i18n::Texts;
use crate::layout::{self, Fit, Found, Monitor, Others, Repeat, Settings};
use crate::logos::Logos;
use crate::playlist::{self, Content, Playlist, Then};
use crate::playlist_ui::{self, Browser};
use crate::settings_ui::{self, Canvas, SettingsView};
use crate::update::{self, Release, Update};
use crate::ui::{self, Action};
use crate::visualizer::{self, Visualizer};
use crate::vlc::{Frame, Player, State};

const HIDE_AFTER: Duration = Duration::from_secs(5);
/// Die Videodateien im Dateidialog. Der Installer liest diese Zeilen mit.
const VIDEO: &[&str] = &[
    "mkv", "mp4", "avi", "mov", "webm", "m4v", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "ogv",
    "3gp", "vob",
];
/// So lange wird nach der letzten Datei aus dem Explorer auf weitere gewartet.
const GATHER: Duration = Duration::from_millis(700);
/// Erst sind die Nebenbildschirme schwarz, dann blendet das Licht ein.
const BLACK_PHASE: f32 = 0.35;
const FADE_PHASE: f32 = 1.2;
/// So lange steht nach dem Umschalten der Name im Bild.
const TITLE_FOR: Duration = Duration::from_secs(6);
/// Ein älterer Programmführer wird neu geholt.
const GUIDE_AGE: Duration = Duration::from_secs(3 * 3600);
/// So oft wird nach seinem Alter gesehen.
const GUIDE_CHECK: Duration = Duration::from_secs(1800);
/// Pause, bevor eine Adresse noch einmal versucht wird.
const RETRY_AFTER: Duration = Duration::from_millis(1500);
const RETRIES: u32 = 3;
/// So lange nach dem Stopp eines Videos aus der Seite kommt der Sender zurück, außer die
/// Seite startet vorher das nächste.
const BACK_AFTER: Duration = Duration::from_millis(800);
/// So oft erfährt die Seite, wo das Video steht.
const REPORT_EVERY: Duration = Duration::from_millis(500);

pub enum UserEvent {
    Frame,
    /// Ein Bild der HbbTV-Seite, während sie selbst ein Video zeigt.
    PageFrame(Frame),
    /// Von einem weiteren Start, siehe `platform::Inbox`.
    Received(Vec<PathBuf>),
    /// Aus dem Dateidialog; leer, wenn er abgebrochen wurde.
    Picked(Vec<PathBuf>),
    /// Eine Liste ist gelesen: ihr Ort und was darin steht.
    Loaded(String, Result<Content, String>),
    /// Der Programmführer von dieser Adresse.
    Guide(String, Result<Guide, String>),
    Logo(String, Option<egui::ColorImage>),
    /// Was VLC für den Start mit dieser Nummer abspielen soll.
    /// Quelle für VLC, und ob sie eine laufende Sendung ist.
    Prepared(u64, String, bool),
    /// Aus dem Menü der Taskleiste.
    ToggleFocus,
    /// Vom Symbol neben der Uhr.
    Tray(TrayEvent),
    /// Die HbbTV-Seite zum Start mit dieser Nummer antwortet oder nicht.
    HbbtvChecked(u64, String, bool),
    /// Die HbbTV-Seite bittet den Player um etwas.
    Hbbtv(hbbtv::Request),
    /// Antwort auf die Suche nach einer neueren Version.
    UpdateChecked(Result<Option<Release>, String>),
    /// Das geladene und geprüfte Setup.
    UpdateLoaded(Result<PathBuf, String>),
}

#[derive(Default)]
pub struct Options {
    pub files: Vec<PathBuf>,
    /// Aus dem Explorer geöffnet: Weitere Dateien derselben Auswahl kommen noch.
    pub gather: bool,
    pub fullscreen: bool,
    pub muted: bool,
    pub settings: bool,
    /// Gleich im Fokus-Modus starten.
    pub focus: bool,
}

struct Main {
    surface: Surface,
    egui: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
}

/// Verteilter Film.
struct Span {
    /// Ganzes Bild in echter Größe; reicht beim Füllen über die Bildschirme hinaus.
    picture: Rect,
    /// Die beteiligten Bildschirme in echter Größe.
    boxes: Vec<Rect>,
    fit: Fit,
    /// Gezeigter Teil des Videobilds.
    crop: Crop,
    /// Für das Panorama, siehe `AmbientUniform::warp`.
    warp: [f32; 4],
    /// Umriss der beteiligten Bildschirme in echter Größe.
    area: Rect,
    /// Umriss derselben Bildschirme in der Anordnung.
    screens: Rect,
}

/// Was ein Nebenbildschirm zeigt.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Light,
    Black,
    /// Einen Teil des Films.
    Film,
    /// Schwarz im Fokus-Modus, auch ohne Vollbild.
    Focus,
}

/// Das in die EXE eingebettete Icon (Nummer 1, siehe build.rs).
fn app_icon(size: u32) -> Option<Icon> {
    Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok()
}

struct Overlay {
    surface: Surface,
    slot: AmbientSlot,
    id: String,
    real: Rect,
    kind: Kind,
}

/// Ein Video aus der HbbTV-Seite läuft anstelle des Senders.
struct Vod {
    /// Sender, zu dem es danach zurückgeht.
    location: String,
    title: Option<String>,
    back_at: Option<Instant>,
    report_at: Instant,
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    options: Options,

    // Reihenfolge = Freigabereihenfolge.
    /// Geöffnete HbbTV-Seite.
    hbbtv: Option<hbbtv::Page>,
    /// Die Ebene dafür, angelegt beim ersten Öffnen.
    hbbtv_layer: Option<Rc<hbbtv::Layer>>,
    vod: Option<Vod>,
    /// Die Seite spielt selbst Ton.
    page_loud: bool,
    /// Der Sender steht deswegen.
    hushed: bool,
    /// Das Bild fürs Ambilight kommt gerade von der Seite.
    page_picture: bool,
    /// Zu diesem Start wurde die Seite schon abgefragt.
    hbbtv_asked: u64,
    /// Start, für den die Seite schon von selbst geöffnet wurde. Schließt man sie, bleibt
    /// sie bis zum nächsten Senderwechsel zu.
    autostarted: u64,
    /// Die offene Seite wurde aufgerufen. Bis dahin gehören die Tasten dem Player.
    page_called: bool,
    /// Die offene Seite ist geladen.
    page_ready: bool,
    /// Tastengruppen, die sie angemeldet hat.
    page_keys: u32,
    /// Start und Adresse, für die eine Seite geantwortet hat.
    hbbtv_ready: Option<(u64, String)>,
    overlays: Vec<Overlay>,
    main: Option<Main>,
    gpu: Option<Gpu>,
    player: Player,

    light: LightMap,
    /// Bei Liedern zeichnet der Visualizer das Bild.
    visualizer: Visualizer,
    visual_on: bool,
    visual_frame: Frame,
    /// Größe eines stillstehenden Bilds, das nicht neu gezeichnet werden muss.
    visual_still: Option<(u32, u32)>,
    visual_time: Instant,
    /// Von dieser Datei kam schon ein Videobild.
    video_seen: bool,
    playlist: Option<Playlist>,
    browser: Browser,
    /// Inhalt des Adressfelds, solange es offen ist.
    address: Option<String>,
    focus_address: bool,
    /// Die Liste, auf die gerade gewartet wird.
    loading: Option<String>,
    /// Name aus der Liste oder Adresse; bei einfachen Dateien leer.
    title: Option<String>,
    title_until: Option<Instant>,
    /// Längste gemeldete Dauer des laufenden Stücks.
    length: i64,
    /// Neue Versuche, eine Adresse zu öffnen.
    retries: u32,
    retry_at: Option<Instant>,
    /// Was zuletzt geöffnet wurde.
    location: String,
    /// Zählt die Starts, damit Überholtes verworfen wird.
    started: u64,
    preparing: bool,
    /// Laufende Sendung: Ihre Zeitleiste steht immer am Ende.
    live: bool,
    /// Mit der Stopptaste angehalten.
    stopped: bool,
    logos: Logos,
    guide: Option<Guide>,
    /// Adresse des Programmführers und wann er wieder geholt wird.
    guide_from: Option<(String, Instant)>,
    settings: Settings,
    monitors: Vec<Monitor>,
    settings_open: bool,
    update: Update,
    /// Nummern und Testlicht zeigen, solange die Einstellungen offen sind.
    preview: bool,
    test_light: LightMap,
    canvas: Option<Canvas>,
    /// Symbol neben der Uhr.
    tray: Option<Tray>,
    /// Fokus-Modus: welche Bildschirme gerade schwarz sind.
    focus: Option<BTreeSet<String>>,
    /// Im Einstellungsbildschirm ausgewählter Bildschirm.
    selected: Option<String>,
    /// Ausschnitt des verteilten Bilds im Hauptfenster.
    main_slot: Option<AmbientSlot>,
    volume: i32,
    /// Bis dahin wird die Lautstärke nachgesetzt, falls die Tonausgabe eine eigene mitbringt.
    enforce_volume_until: Instant,
    muted: bool,
    error: Option<String>,

    fullscreen: bool,
    overlays_since: Instant,
    /// Ein anderes Programm ist im Vordergrund: Nebenbildschirme freigeben.
    suspended: bool,
    focus_check: Option<Instant>,
    monitor_check: Instant,

    last_mouse: Instant,
    /// Zeigerposition im Hauptfenster.
    cursor: (f64, f64),
    /// Zeigerposition auf dem Desktop, um echte Bewegungen zu erkennen.
    desktop_cursor: (f64, f64),
    /// Eigenes Fenster, in dem der Zeiger gerade steht.
    cursor_window: Option<WindowId>,
    cursor_shown: bool,
    last_click: Instant,
    bar_height: f32,
    dialog_open: bool,
    /// Hineingezogene oder nachgereichte Dateien, die gemeinsam geöffnet werden, und wann.
    /// Windows meldet jede einzeln.
    dropped: Vec<PathBuf>,
    open_at: Instant,

    last_smooth: Instant,
    light_moving: bool,
    last_state: State,
    ui_repaint: Option<Instant>,
    next_tick: Instant,
}

fn show(programme: &guide::Programme, now: i64, offset: i64) -> ui::Show<'_> {
    let (from, to) = (guide::clock(programme.start, offset), guide::clock(programme.stop, offset));
    ui::Show { time: format!("{from}–{to}"), title: &programme.title, progress: programme.progress(now) }
}

fn monitor_rect(m: &MonitorHandle) -> Rect {
    let (p, s) = (m.position(), m.size());
    Rect { x: p.x as f32, y: p.y as f32, w: s.width as f32, h: s.height as f32 }
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        options: Options,
        player: Player,
        settings: Settings,
    ) -> Self {
        let now = Instant::now();
        let muted = options.muted;
        let pictures = proxy.clone();
        let logos = Logos::new(move |location, picture| {
            let _ = pictures.send_event(UserEvent::Logo(location, picture));
        });
        Self {
            proxy,
            options,
            hbbtv: None,
            hbbtv_layer: None,
            vod: None,
            page_loud: false,
            hushed: false,
            page_picture: false,
            hbbtv_asked: 0,
            autostarted: 0,
            page_called: false,
            page_ready: false,
            page_keys: 0,
            hbbtv_ready: None,
            overlays: Vec::new(),
            main: None,
            gpu: None,
            player,
            light: LightMap::default(),
            visualizer: Visualizer::default(),
            visual_on: false,
            visual_frame: Frame::default(),
            visual_still: None,
            visual_time: now,
            video_seen: false,
            playlist: None,
            browser: Browser::default(),
            address: None,
            focus_address: false,
            loading: None,
            title: None,
            title_until: None,
            length: 0,
            retries: 0,
            retry_at: None,
            location: String::new(),
            started: 0,
            preparing: false,
            live: false,
            stopped: false,
            logos,
            guide: None,
            guide_from: None,
            settings,
            monitors: Vec::new(),
            settings_open: false,
            update: Update::default(),
            preview: true,
            test_light: LightMap::test_pattern(),
            canvas: None,
            selected: None,
            tray: None,
            focus: None,
            main_slot: None,
            volume: 100,
            enforce_volume_until: now,
            muted,
            error: None,
            fullscreen: false,
            overlays_since: now,
            suspended: false,
            focus_check: None,
            monitor_check: now,
            last_mouse: now,
            cursor: (0.0, 0.0),
            desktop_cursor: (0.0, 0.0),
            cursor_window: None,
            cursor_shown: true,
            last_click: now - Duration::from_secs(5),
            bar_height: 0.0,
            dialog_open: false,
            dropped: Vec::new(),
            open_at: now,
            last_smooth: now,
            light_moving: false,
            last_state: State::Idle,
            ui_repaint: None,
            next_tick: now,
        }
    }

    fn texts(&self) -> &'static Texts {
        self.settings.language.texts()
    }

    fn window(&self) -> Option<&Arc<Window>> {
        self.main.as_ref().map(|m| &m.surface.window)
    }

    fn redraw_main(&self) {
        if let Some(w) = self.window() {
            w.request_redraw();
        }
    }

    fn redraw_overlays(&self) {
        for o in &self.overlays {
            o.surface.window.request_redraw();
        }
    }

    /// Datei, Liste oder Adresse öffnen.
    fn open(&mut self, path: PathBuf) {
        let text = path.to_string_lossy().into_owned();
        if playlist::is_url(&text) || playlist::is_list_file(&path) {
            self.load(text);
        } else {
            self.playlist = None;
            self.browser = Browser::default();
            self.loading = None;
            self.play(&text, None);
        }
    }

    /// Mehrere Dateien wandern zusammen in die Liste.
    fn open_all(&mut self, mut files: Vec<PathBuf>) {
        if files.len() < 2 {
            if let Some(file) = files.pop() {
                self.open(file);
            }
            return;
        }
        let entries = playlist::from_files(files);
        if entries.is_empty() {
            self.error = Some(self.texts().empty_list.into());
            return self.redraw_main();
        }
        let mut list = Playlist::new(entries);
        list.from_files = true;
        self.loading = None;
        self.guide = None;
        self.guide_from = None;
        self.browser = Browser::default();
        self.browser.show(&list);
        // Niemand will gleich suchen, und die Tasten sollen beim Player bleiben.
        self.browser.focus = false;
        self.playlist = Some(list);
        self.play_entry(0);
    }

    /// Liest eine Liste im Hintergrund.
    fn load(&mut self, location: String) {
        self.error = None;
        self.loading = Some(location.clone());
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let content = playlist::load(&location);
            let _ = proxy.send_event(UserEvent::Loaded(location, content));
        });
        self.redraw_main();
    }

    fn loaded(&mut self, location: String, content: Result<Content, String>) {
        // Inzwischen wurde etwas anderes geöffnet.
        if self.loading.as_ref() != Some(&location) {
            return;
        }
        self.loading = None;
        let t = self.texts();
        if playlist::is_url(&location) && content.is_ok() {
            self.settings.address = location.clone();
            self.settings.save();
        }
        match content {
            Err(e) => self.error = Some(format!("{}: {e}", t.cannot_load)),
            Ok(Content::Stream) => {
                self.playlist = None;
                self.browser = Browser::default();
                let path = location.split(['?', '#']).next().unwrap_or(&location);
                let name = path.trim_end_matches('/').rsplit(['/', '\\']).next();
                let name = name.unwrap_or(&location).to_owned();
                self.play(&location, Some(name));
            }
            Ok(Content::List { entries, .. }) if entries.is_empty() => {
                self.error = Some(t.empty_list.into());
            }
            Ok(Content::List { entries, guide }) => {
                self.guide = None;
                self.guide_from = guide.map(|address| (address, Instant::now()));
                let mut list = Playlist::new(entries);
                // Wie beim Fernseher geht es mit dem zuletzt gesehenen Sender weiter.
                let last = list.entries.iter().position(|e| e.title == self.settings.channel);
                list.current = last.unwrap_or(0);
                let first = list.current;
                self.browser = Browser::default();
                if list.entries.len() > 1 {
                    self.browser.show(&list);
                }
                self.playlist = Some(list);
                self.play_entry(first);
            }
        }
        self.redraw_main();
    }

    /// Holt den Programmführer im Hintergrund; ein gespeicherter Stand steht sofort bereit.
    fn load_guide(&mut self) {
        let Some((address, due)) = &mut self.guide_from else { return };
        *due = Instant::now() + GUIDE_CHECK;
        let (address, proxy) = (address.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let send = |guide| proxy.send_event(UserEvent::Guide(address.clone(), guide));
            if let Some((saved, age)) = guide::cached(&address) {
                let _ = send(Ok(saved));
                if age < GUIDE_AGE {
                    return;
                }
            }
            let _ = send(guide::load(&address));
        });
    }

    fn play_entry(&mut self, index: usize) {
        let Some(list) = &mut self.playlist else { return };
        let Some(entry) = list.entries.get(index) else { return };
        list.current = index;
        let (location, title) = (entry.location.clone(), entry.title.clone());
        // Ein Lied soll nicht den zuletzt gesehenen Sender verdrängen.
        if !list.from_files {
            self.settings.channel = title.clone();
            self.settings.save();
        }
        self.loading = None;
        self.play(&location, Some(title));
    }

    fn play(&mut self, location: &str, title: Option<String>) {
        self.vod = None;
        self.close_hbbtv();
        self.switch(location, title);
    }

    /// Wechselt die Quelle, ohne eine offene HbbTV-Seite anzurühren.
    fn switch(&mut self, location: &str, title: Option<String>) {
        self.hushed = false;
        self.error = None;
        self.video_seen = false;
        self.length = 0;
        self.live = false;
        self.retries = 0;
        self.retry_at = None;
        self.stop_visual();
        self.location = location.to_owned();
        if let Some(w) = self.window() {
            let file = std::path::Path::new(location).file_name();
            let file = file.unwrap_or_default().to_string_lossy();
            let name = title.as_deref().map_or(file, Into::into);
            w.set_title(&format!("{name} – AmbiPlayer"));
        }
        self.title_until = title.is_some().then(|| Instant::now() + TITLE_FOR);
        self.title = title;
        self.start();
    }

    /// Startet `location`. Die Beschreibung eines Streams wird vorher angesehen.
    fn start(&mut self) {
        self.started += 1;
        self.stopped = false;
        let location = self.location.clone();
        let path = location.split(['?', '#']).next().unwrap_or_default();
        if playlist::is_url(&location) && path.to_ascii_lowercase().ends_with(".m3u8") {
            self.preparing = true;
            self.player.stop();
            self.clear_picture();
            let (started, proxy) = (self.started, self.proxy.clone());
            let height = self.monitors.iter().map(|m| m.real.h as u32).max().unwrap_or(1080);
            std::thread::spawn(move || {
                let (source, live) = playlist::prepare(&location, height);
                let _ = proxy.send_event(UserEvent::Prepared(started, source, live));
            });
            self.redraw_main();
        } else {
            self.hand_over(&location);
        }
    }

    /// Gibt Datei oder Adresse an VLC.
    fn hand_over(&mut self, source: &str) {
        self.preparing = false;
        let texts = self.texts();
        let result = if playlist::is_url(source) {
            self.player.open_url(source, texts)
        } else {
            self.player.open(source.as_ref(), texts)
        };
        match result {
            Ok(()) => {
                self.clear_picture();
                // Auch beim Umschalten soll der neue Stand erkannt werden.
                self.last_state = State::Idle;
            }
            Err(e) => self.error = Some(e),
        }
        self.redraw_main();
    }

    /// Adresse der HbbTV-Seite, sobald der Sender läuft und sie geantwortet hat.
    fn hbbtv_url(&self) -> Option<&str> {
        let (started, url) = self.hbbtv_ready.as_ref()?;
        let running = matches!(self.player.state(), State::Playing | State::Paused);
        (*started == self.started && running).then_some(url.as_str())
    }

    /// Fragt die Seite eines laufenden Senders einmal im Hintergrund ab.
    fn ask_hbbtv(&mut self) {
        if self.hbbtv_asked == self.started
            || self.preparing
            || self.player.state() != State::Playing
        {
            return;
        }
        self.hbbtv_asked = self.started;
        let entry = self.playlist.as_ref().and_then(|l| l.entries.get(l.current));
        let Some(entry) = entry.filter(|e| e.location == self.location && !e.hbbtv.is_empty()) else {
            return;
        };
        let (url, started, proxy) = (entry.hbbtv.clone(), self.started, self.proxy.clone());
        std::thread::spawn(move || {
            let found = hbbtv::available(&url);
            let _ = proxy.send_event(UserEvent::HbbtvChecked(started, url, found));
        });
    }

    /// Wie der Fernseher die Seite eines Senders von selbst starten, sobald weder Liste noch
    /// Senderkarte zu sehen sind, unter denen sie sonst läge.
    fn autostart_hbbtv(&mut self) {
        if !self.settings.autostart || self.autostarted == self.started || self.hbbtv.is_some() {
            return;
        }
        let hidden = self.title_until.is_some() || self.browser.open || self.address.is_some();
        let waiting = hidden || self.settings_open || self.vod.is_some();
        if waiting || self.hbbtv_url().is_none() {
            return;
        }
        self.autostarted = self.started;
        self.open_hbbtv(false);
    }

    /// `by_hand`: mit dem Knopf geöffnet, dann zeigt die Seite gleich ihr Menü.
    fn open_hbbtv(&mut self, by_hand: bool) {
        let Some(url) = self.hbbtv_url().map(str::to_owned) else { return };
        let Some((window, place)) = self.hbbtv_place() else { return };
        if self.settings_open {
            return;
        }
        let layer = match &self.hbbtv_layer {
            Some(layer) => Ok(layer.clone()),
            None => hbbtv::Layer::new(window).map(Rc::new).map_err(|e| format!("HbbTV: {e}")),
        };
        let name = self.title.as_deref().unwrap_or_default();
        let entry = self.playlist.as_ref().and_then(|l| l.entries.get(l.current));
        let triplet = entry.map_or("", |e| e.triplet.as_str());
        let channel = hbbtv::Channel { name, triplet };
        let page = layer.and_then(|layer| {
            self.hbbtv_layer = Some(layer.clone());
            let settings = &self.settings;
            hbbtv::Page::open(layer, window, place, &url, channel, settings, self.proxy.clone())
        });
        match page {
            Ok(page) => {
                if by_hand {
                    page.show_menu();
                    self.title_until = None;
                    self.browser.open = false;
                }
                self.hbbtv = Some(page);
                self.page_called = by_hand;
                self.page_ready = false;
                self.page_keys = 0;
                self.mute_page();
            }
            Err(e) => self.error = Some(e),
        }
        self.redraw_main();
    }

    fn mute_page(&self) {
        if let Some(page) = &self.hbbtv {
            page.mute(self.muted || self.volume == 0);
        }
    }

    /// Handle des Hauptfensters und der Platz der Seite darin.
    fn hbbtv_place(&self) -> Option<(isize, hbbtv::Place)> {
        let window = self.window()?;
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else { return None };
        let size = window.inner_size();
        // Die Seite steht über der Leiste, nicht darauf.
        let height = (size.height as f32 - self.bar_height).max(1.0) as u32;
        Some((handle.hwnd.get(), hbbtv::Place::new(size.width, height, window.scale_factor())))
    }

    /// Passt die offene Seite an die Leiste an und räumt sie weg, solange eine Liste, ein
    /// Feld oder ein Menü des Players offen ist.
    fn arrange_page(&self) {
        let Some(page) = &self.hbbtv else { return };
        if let Some((_, place)) = self.hbbtv_place() {
            page.layout(place);
        }
        let popup = self.main.as_ref().is_some_and(|m| egui::Popup::is_any_open(&m.egui));
        page.cover(popup || self.browser.open || self.address.is_some() || self.settings_open);
    }

    fn close_hbbtv(&mut self) {
        self.page_loud = false;
        self.page_picture = false;
        self.hush();
        self.page_ready = false;
        self.page_keys = 0;
        if self.hbbtv.take().is_some() {
            self.redraw_main();
        }
    }

    /// Hält den Sender an, solange die Seite selbst zu hören ist. Läuft er noch nicht, holt
    /// `tick` das nach, sobald er anfängt.
    fn hush(&mut self) {
        if !self.page_loud {
            if std::mem::take(&mut self.hushed) {
                self.player.set_pause(false);
            }
        } else if self.vod.is_none() && self.player.state() == State::Playing {
            self.player.set_pause(true);
            self.hushed = true;
        }
    }

    /// Schließt die Seite und kehrt von ihrem Video zum Sender zurück.
    fn leave_hbbtv(&mut self) {
        self.close_hbbtv();
        self.return_to_channel();
    }

    fn return_to_channel(&mut self) {
        let Some(vod) = self.vod.take() else { return };
        self.switch(&vod.location, vod.title);
        self.title_until = None;
        // Die Seite dieses Senders hat schon geantwortet.
        if let Some((started, _)) = &mut self.hbbtv_ready {
            *started = self.started;
            self.hbbtv_asked = self.started;
            self.autostarted = self.started;
        }
    }

    fn hbbtv_request(&mut self, request: hbbtv::Request) {
        use hbbtv::Request;
        if request == Request::Close {
            return self.leave_hbbtv();
        }
        if self.hbbtv.is_none() {
            return;
        }
        if let Request::Keys(mask) = request {
            self.page_keys = mask;
            return;
        }
        if request == Request::Ready {
            self.page_ready = true;
            return self.redraw_main();
        }
        if let Request::Play(url) = request {
            return self.play_from_page(url);
        }
        if let Request::Picture(on) = request {
            self.page_picture = on;
            if let Some(page) = &self.hbbtv {
                page.picture(on);
            }
            return;
        }
        if let Request::Quiet(on) = request {
            self.page_loud = on;
            return self.hush();
        }
        let Some(vod) = &mut self.vod else { return };
        match request {
            Request::Resume => {
                vod.back_at = None;
                self.player.set_pause(false);
            }
            Request::Pause => self.player.set_pause(true),
            Request::Seek(ms) => self.player.seek_to(ms),
            Request::Stop => {
                vod.back_at = Some(Instant::now() + BACK_AFTER);
                self.player.set_pause(true);
            }
            Request::Close | Request::Ready | Request::Keys(_) | Request::Play(_) => {}
            Request::Quiet(_) | Request::Picture(_) => {}
        }
        self.redraw_main();
    }

    fn play_from_page(&mut self, url: String) {
        let (location, title) = match self.vod.take() {
            Some(vod) => (vod.location, vod.title),
            None => (self.location.clone(), self.title.clone()),
        };
        let now = Instant::now();
        self.vod = Some(Vod { location, title: title.clone(), back_at: None, report_at: now });
        self.switch(&url, title);
        self.title_until = None;
    }

    /// Meldet der Seite den Stand ihres Videos und holt nach dessen Stopp den Sender zurück.
    fn report_vod(&mut self, now: Instant) {
        let Some(vod) = &mut self.vod else { return };
        if vod.back_at.is_some_and(|at| now >= at) {
            return self.return_to_channel();
        }
        if vod.back_at.is_some() || now < vod.report_at {
            return;
        }
        vod.report_at = now + REPORT_EVERY;
        let state = match self.player.state() {
            _ if self.preparing || self.retry_at.is_some() => 3,
            State::Playing => 1,
            State::Paused => 2,
            State::Ended => 5,
            State::Error => 6,
            _ => 3,
        };
        if let Some(page) = &self.hbbtv {
            page.media(state, self.player.time_ms(), self.player.length_ms());
        }
    }

    /// Bei offener Seite ersetzt die Tastatur die Fernbedienung. `false`: Die Taste
    /// gehört weiter dem Player.
    fn remote_key(&mut self, key: &Key) -> bool {
        if self.hbbtv.is_none() {
            return false;
        }
        let code = match key {
            Key::Named(NamedKey::Escape) => {
                // Eine wartende Seite merkt man nicht, Esc gilt dann dem Player.
                if !self.page_called && self.vod.is_none() {
                    return false;
                }
                self.leave_hbbtv();
                // Wie am Fernseher ist die Seite danach wieder da und wartet unsichtbar.
                self.autostarted = 0;
                return true;
            }
            Key::Named(NamedKey::ArrowLeft) => remote::LEFT,
            Key::Named(NamedKey::ArrowRight) => remote::RIGHT,
            Key::Named(NamedKey::ArrowUp) => remote::UP,
            Key::Named(NamedKey::ArrowDown) => remote::DOWN,
            Key::Named(NamedKey::Enter) => remote::ENTER,
            Key::Named(NamedKey::Backspace) => remote::BACK,
            // Umschalten und Lautstärke bleiben beim Player.
            Key::Named(_) => return false,
            Key::Character(c) => match c.to_lowercase().as_str() {
                "r" => remote::RED,
                "g" => remote::GREEN,
                "y" => remote::YELLOW,
                "b" => remote::BLUE,
                digit @ ("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9") => {
                    48 + u32::from(digit.as_bytes()[0] - b'0')
                }
                // Die übrigen Kürzel des Players gelten auch bei offener Seite.
                _ => return false,
            },
            _ => return true,
        };
        // Wie am Fernseher bekommt eine von selbst gestartete Seite die Tasten, die sie
        // angemeldet hat, und immer die Farbtasten.
        let coloured = [remote::RED, remote::GREEN, remote::YELLOW, remote::BLUE].contains(&code);
        if !self.page_called && !coloured && self.page_keys & remote::group(code) == 0 {
            return false;
        }
        self.press_page(code);
        true
    }

    /// Taste an die offene Seite. Die erste ruft sie auf, also muss sie auch zu sehen sein.
    fn press_page(&mut self, code: u32) {
        if !std::mem::replace(&mut self.page_called, true) {
            self.title_until = None;
            self.browser.open = false;
            self.redraw_main();
        }
        if let Some(page) = &self.hbbtv {
            page.press(code);
        }
    }

    fn clear_picture(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.clear_video();
        }
        self.light.clear();
        self.light_moving = true;
    }

    /// Reagiert auf das Ende eines Stücks und auf Fehler.
    fn ended(&mut self, state: State) {
        if !matches!(state, State::Ended | State::Error) {
            return;
        }
        let location = self.location.clone();
        let remote = playlist::is_url(&location);
        // Ohne Bild und Ton endet auch eine Adresse, die nichts liefert.
        if state == State::Error || (!self.video_seen && !self.visual_on) {
            // Server haben gelegentlich Aussetzer, deshalb nach kurzer Pause noch einmal.
            if remote && !self.video_seen && self.retries < RETRIES {
                self.retries += 1;
                self.retry_at = Some(Instant::now() + RETRY_AFTER);
            } else {
                self.error = Some(self.texts().cannot_play.into());
            }
            return;
        }
        // Livestreams laufen nicht zu Ende; dort wird nicht von selbst umgeschaltet.
        let stream = location.split(['?', '#']).next().is_some_and(|p| {
            let p = p.to_ascii_lowercase();
            remote && (p.ends_with(".m3u8") || p.ends_with(".ts"))
        });
        if self.length == 0 || self.vod.is_some() {
            return;
        }
        let list = self.playlist.as_ref().map(|l| (l.current, l.entries.len()));
        let repeat = if self.live { Repeat::Off } else { self.settings.repeat };
        match playlist::then(repeat, list, stream) {
            Then::Stop => {}
            Then::Again => self.player.restart(),
            Then::Entry(index) => self.play_entry(index),
        }
    }

    /// Ob es etwas gibt, das zu Ende geht und sich wiederholen lässt: keine laufende Sendung
    /// und nichts, was einer HbbTV-Seite gehört.
    fn repeatable(&self) -> bool {
        let file = !self.location.is_empty() && !playlist::is_url(&self.location);
        !self.live && self.vod.is_none() && self.hbbtv.is_none() && (file || self.length > 0)
    }

    /// Ob die Liste mehr als einen Eintrag hat.
    fn several(&self) -> bool {
        self.playlist.as_ref().is_some_and(|l| l.entries.len() > 1)
    }

    fn pick_file(&mut self) {
        if std::mem::replace(&mut self.dialog_open, true) {
            return;
        }
        let proxy = self.proxy.clone();
        let t = self.texts();
        std::thread::spawn(move || {
            let mut media = VIDEO.to_vec();
            media.extend(visualizer::audio_extensions());
            media.extend(["m3u", "m3u8"]);
            let files = rfd::FileDialog::new()
                .set_title(t.open_video)
                .add_filter(t.videos, &media)
                .add_filter(t.all_files, &["*"])
                .pick_files();
            let _ = proxy.send_event(UserEvent::Picked(files.unwrap_or_default()));
        });
    }

    fn set_fullscreen(&mut self, on: bool) {
        let Some(window) = self.window() else { return };
        window.set_fullscreen(on.then(|| Fullscreen::Borderless(window.current_monitor())));
        self.fullscreen = on;
        self.suspended = false;
        self.last_mouse = Instant::now();
        self.monitor_check = Instant::now();
        self.next_tick = Instant::now();
        self.redraw_main();
    }

    fn refresh_monitors(&mut self, event_loop: &ActiveEventLoop) -> Vec<MonitorHandle> {
        let handles: Vec<MonitorHandle> = event_loop.available_monitors().collect();
        let found = handles
            .iter()
            .map(|m| {
                let name = m.name().unwrap_or_default();
                let id = crate::platform::monitor_id(&name).unwrap_or_else(|| name.clone());
                let real = monitor_rect(m);
                let size_mm = crate::platform::monitor_size_mm(m.hmonitor(), real.w, real.h);
                Found { name, id, real, size_mm }
            })
            .collect();
        let count = self.monitors.len();
        self.monitors = self.settings.arrange(found);
        if self.monitors.len() != count {
            self.canvas = None;
            self.redraw_main();
        }
        handles
    }

    /// Index des Bildschirms, auf dem das Hauptfenster liegt.
    fn video_monitor(&self) -> Option<usize> {
        let current = monitor_rect(&self.window()?.current_monitor()?);
        self.monitors.iter().position(|m| m.real == current)
    }

    /// Legt für jeden anderen Bildschirm ein schwarzes Fenster an bzw. räumt sie weg.
    fn sync_overlays(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window().cloned() else { return };
        let handles = self.refresh_monitors(event_loop);

        let video = window.current_monitor().map(|m| m.position());
        let wanted: Vec<(&MonitorHandle, Kind)> = handles
            .iter()
            .filter_map(|h| {
                let real = monitor_rect(h);
                let monitor = self.monitors.iter().find(|m| m.real == real)?;
                // Gespiegelte Bildschirme liegen an derselben Position.
                let is_video = video == Some(h.position());
                // Der Fokus-Modus gilt auch, wenn ein anderes Programm vorne ist.
                let dark = self.focus.as_ref().is_some_and(|f| f.contains(&monitor.id));
                if dark {
                    return Some((h, Kind::Focus));
                }
                // Mit dem Fenster ist im Fokus-Modus auch dessen Licht weg.
                if is_video || video.is_none() || self.suspended || self.focus.is_some() {
                    return None;
                }
                let kind = if self.settings_open {
                    self.preview.then_some(Kind::Light)
                } else if !self.fullscreen {
                    None
                } else if self.spanned(&monitor.id) {
                    Some(Kind::Film)
                } else {
                    match self.settings.others {
                        Others::Ambilight => Some(Kind::Light),
                        Others::Black => Some(Kind::Black),
                        Others::Off => None,
                    }
                };
                kind.map(|kind| (h, kind))
            })
            .collect();

        let before = self.overlays.len();
        self.overlays.retain(|o| {
            let keep = wanted.iter().any(|(h, _)| monitor_rect(h) == o.real);
            // Erst verstecken: Beim Abbauen wäre das Fenster sonst kurz weiß.
            if !keep {
                o.surface.window.set_visible(false);
            }
            keep
        });
        let mut changed = self.overlays.len() != before;
        let mut missing = Vec::new();
        for (handle, kind) in wanted {
            let real = monitor_rect(handle);
            match self.overlays.iter_mut().find(|o| o.real == real) {
                // Nur die Art wechselt: Fenster behalten, neu zeichnen.
                Some(o) => {
                    changed |= o.kind != kind;
                    o.kind = kind;
                }
                None => missing.push((handle, kind)),
            }
        }
        if changed {
            self.redraw_overlays();
            self.redraw_main();
        }
        if missing.is_empty() {
            return;
        }

        // Neues Licht blendet aus dem Schwarzen ein.
        if missing.iter().any(|(_, kind)| *kind != Kind::Focus) {
            self.overlays_since = Instant::now();
        }
        let first_new = self.overlays.len();
        let typing_in = crate::platform::foreground_window();
        let Some(gpu) = &self.gpu else { return };
        for (handle, kind) in missing {
            let real = monitor_rect(handle);
            let Some(monitor) = self.monitors.iter().find(|m| m.real == real) else { continue };
            let attributes = Window::default_attributes()
                .with_title("AmbiPlayer Ambilight")
                .with_decorations(false)
                .with_position(handle.position())
                .with_inner_size(handle.size())
                .with_fullscreen(Some(Fullscreen::Borderless(Some(handle.clone()))))
                .with_skip_taskbar(true)
                .with_active(false)
                // Wie beim Hauptfenster: erst gezeichnet zeigen, sonst blitzt es weiß auf.
                .with_visible(false);
            let surface = event_loop
                .create_window(attributes)
                .map_err(|e| e.to_string())
                .and_then(|w| gpu.create_surface(Arc::new(w)));
            match surface {
                Ok(surface) => {
                    // Erst jetzt nach vorne holen: Vollbild + „immer oben“ schon beim
                    // Erzeugen lässt DirectX die Swapchain ablehnen.
                    surface.window.set_window_level(WindowLevel::AlwaysOnTop);
                    eprintln!("window on monitor {}: {real:?}", monitor.number);
                    self.overlays.push(Overlay {
                        surface,
                        slot: gpu.create_ambient_slot(),
                        id: monitor.id.clone(),
                        real,
                        kind,
                    });
                }
                Err(e) => eprintln!("ambilight window failed: {e}"),
            }
        }
        self.apply_cursor();
        for i in first_new..self.overlays.len() {
            self.render_overlay(i);
            self.overlays[i].surface.window.set_visible(true);
        }
        // Die neuen Fenster nehmen sich sonst die Tastatur.
        if self.fullscreen || self.settings_open {
            window.focus_window();
        } else {
            // Im Fokus-Modus arbeitet man in einem anderen Programm, dem bleibt sie.
            crate::platform::give_focus(typing_in);
        }
    }

    /// Läuft etwas oder kommt gleich? Angehalten zählt dazu, gestoppt und zu Ende nicht.
    fn playing(&self) -> bool {
        self.preparing
            || self.retry_at.is_some()
            || self.loading.is_some()
            || matches!(self.player.state(), State::Loading | State::Playing | State::Paused)
    }

    /// Den Fokus-Modus gibt es nur, solange nichts läuft. Dann verschwindet das Fenster auch aus
    /// der Taskleiste, und wer es wieder öffnet, beendet den Modus.
    fn toggle_focus(&mut self) {
        if self.focus.is_some() {
            self.focus = None;
            self.show_player();
        } else if self.playing() || self.dialog_open {
            self.show_player();
            return;
        } else {
            if self.settings_open {
                self.open_settings(false);
            }
            self.close_hbbtv();
            self.focus = Some(self.focus_screens());
            // Ohne Symbol neben der Uhr käme das Fenster nie zurück.
            if let (Some(window), Some(_)) = (self.window(), &self.tray) {
                window.set_visible(false);
            }
        }
        if let Some(tray) = &self.tray {
            tray.set_focus(self.focus.is_some());
        }
        self.monitor_check = Instant::now();
        self.next_tick = Instant::now();
    }

    fn show_player(&mut self) {
        let Some(window) = self.window() else { return };
        window.set_visible(true);
        window.set_minimized(false);
        window.focus_window();
    }

    fn focus_screens(&self) -> BTreeSet<String> {
        let player = self.video_monitor().and_then(|i| self.monitors.get(i)).map(|m| m.id.as_str());
        self.settings.focus_screens(&self.monitors, player)
    }

    fn tray_labels(&self) -> Labels {
        let t = self.texts();
        Labels { tip: t.tray_tip, focus: t.focus_mode, show: t.show_player, quit: t.quit }
    }

    fn add_tray(&mut self) {
        let proxy = self.proxy.clone();
        self.tray = Tray::new(self.tray_labels(), move |event| {
            let _ = proxy.send_event(UserEvent::Tray(event));
        });
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        // Zuerst verstecken: Beim Abbauen wären die Fenster sonst kurz weiß.
        for o in &self.overlays {
            o.surface.window.set_visible(false);
        }
        if let Some(window) = self.window() {
            window.set_visible(false);
        }
        self.hbbtv = None;
        self.hbbtv_layer = None;
        self.player.stop();
        self.overlays.clear();
        event_loop.exit();
    }

    /// Schreibt den Eintrag im Menü der Taskleiste in der eingestellten Sprache.
    fn set_taskbar_menu(&self) {
        crate::taskbar::set_task(self.texts().focus_task, "--focus");
    }

    fn open_settings(&mut self, open: bool) {
        if self.settings_open == open {
            return;
        }
        self.settings_open = open;
        self.canvas = None;
        self.preview = true;
        self.bar_height = 0.0;
        self.suspended = false;
        if !open {
            self.settings.save();
        }
        self.monitor_check = Instant::now();
        self.redraw_overlays();
        self.apply_cursor();
    }

    fn move_monitor(&mut self, index: usize, x: f32, y: f32) {
        let Some(monitor) = self.monitors.get_mut(index) else { return };
        (monitor.placed.x, monitor.placed.y) = (x, y);
        // Die ganze aktuelle Anordnung merken, damit nichts mit Windows-Positionen vermischt wird.
        for m in &self.monitors {
            self.settings.positions.insert(m.id.clone(), (m.placed.x, m.placed.y));
        }
        self.redraw_overlays();
    }

    fn drop_monitor(&mut self, index: usize, threshold: f32) {
        let Some(moved) = self.monitors.get(index).map(|m| m.placed) else { return };
        let others: Vec<Rect> = self
            .monitors
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, m)| m.placed)
            .collect();
        let (x, y) = layout::snap(moved, &others, threshold);
        self.move_monitor(index, x, y);
        self.settings.save();
    }

    fn reset_layout(&mut self) {
        for m in &mut self.monitors {
            self.settings.positions.remove(&m.id);
            m.placed = m.real;
        }
        self.canvas = None;
        self.settings.save();
        self.redraw_overlays();
    }

    fn fade(&self) -> f32 {
        let t = (self.overlays_since.elapsed().as_secs_f32() - BLACK_PHASE) / FADE_PHASE;
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Gehört der Bildschirm zu denen, über die der Film verteilt wird?
    fn spanned(&self, id: &str) -> bool {
        self.settings.span_on && self.settings.span.contains(id)
    }

    /// Lage des verteilten Films, falls er gerade über mehrere Bildschirme läuft.
    fn span(&self) -> Option<Span> {
        if !self.fullscreen || self.settings_open || !self.settings.span_on {
            return None;
        }
        let video = self.monitors.get(self.video_monitor()?)?;
        let mut area = video.physical;
        let mut screens = video.placed;
        let mut boxes = vec![video.physical];
        for m in &self.monitors {
            if m.real != video.real && self.spanned(&m.id) {
                area = area.union(m.physical);
                screens = screens.union(m.placed);
                boxes.push(m.physical);
            }
        }
        let crop = if self.settings.crop_bars { self.light.bars.crop() } else { Crop::default() };
        let aspect = self.gpu.as_ref()?.video_aspect()? * (crop.right - crop.left)
            / (crop.bottom - crop.top);
        // Der Visualizer hat kein Seitenverhältnis zu wahren: Jeder Bildschirm zeigt die volle
        // Höhe, damit die Balken überall unten anfangen.
        let fit = if self.visual_on { Fit::Perfect } else { self.settings.fit };
        let mut warp = [0.0; 4];
        if fit == Fit::Panorama {
            // Die Bildmitte liegt auf dem Videobildschirm, nicht auf einer Fuge.
            let center = video.physical.x + video.physical.w * 0.5;
            let natural = perfect_picture(&boxes, video.physical).h * aspect * 0.5;
            let (left, right) =
                panorama_warp(center - area.x, area.x + area.w - center, natural);
            warp = [center, left, right, 1.0];
        }
        (boxes.len() > 1).then(|| Span {
            picture: if fit == Fit::Keep {
                span_picture(area, video.physical, aspect, self.settings.zoom)
            } else {
                area
            },
            boxes,
            fit,
            crop,
            warp,
            area,
            screens,
        })
    }

    fn wall_uniform(&self, monitor: &Monitor, span: &Span) -> AmbientUniform {
        let m = monitor.physical;
        let p = match span.fit {
            Fit::Keep => span.picture,
            Fit::Perfect | Fit::Panorama => perfect_picture(&span.boxes, m),
        };
        AmbientUniform {
            origin: [m.x, m.y],
            size: [m.w, m.h],
            src_min: [p.x, p.y],
            src_max: [p.x + p.w, p.y + p.h],
            fade: if self.overlays.is_empty() { 1.0 } else { self.fade() },
            scale: [m.w / monitor.real.w, m.h / monitor.real.h],
            warp: span.warp,
            crop: [span.crop.left, span.crop.top, span.crop.right, span.crop.bottom],
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// Leuchtendes Bild (ohne schwarze Balken) in der Anordnung und der Teil der Farbkarte,
    /// der darin zu sehen ist.
    fn light_source(&self, light: &LightMap) -> Option<(Rect, Rect)> {
        let unit = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        let map = light.crop.apply(unit);
        if let Some(span) = self.span() {
            // Es leuchten die Bildschirme mit dem Film, mit dem darauf sichtbaren Ausschnitt.
            let visible = span.area.intersect(span.picture).relative_to(span.picture);
            let visible = span.crop.apply(visible);
            return Some((span.screens, visible.intersect(map).relative_to(map)));
        }
        let screen = self.monitors.get(self.video_monitor()?)?.placed;
        // Das Testlicht füllt immer den ganzen Bildschirm.
        let aspect = match self.gpu.as_ref()?.video_aspect() {
            Some(aspect) if !self.settings_open => aspect,
            _ => screen.w / screen.h,
        };
        Some((light.crop.apply(screen.fit(aspect)), unit))
    }

    /// Weiter entfernte Bildschirme bekommen etwas weniger Licht ab.
    fn strength(&self, gap: f32) -> f32 {
        self.settings.brightness / (1.0 + gap / 3000.0)
    }

    /// Wo ein Bildschirm für das Licht steht.
    fn light_place(&self, monitor: &Monitor, src: Rect) -> Rect {
        self.settings.tuning(&monitor.id).from.place(monitor.placed, src)
    }

    /// Je Seite des Videobildschirms: wie hell der dort beleuchtete Bildschirm ist, sonst 0.
    fn lit_neighbours(&self) -> [f32; 4] {
        let mut sides = [0.0f32; 4];
        let Some(video) = self.video_monitor().and_then(|i| self.monitors.get(i)) else {
            return sides;
        };
        let Some((src, _)) = self.light_source(&self.light) else { return sides };
        for o in self.overlays.iter().filter(|o| o.kind == Kind::Light) {
            let Some(monitor) = self.monitors.iter().find(|m| m.id == o.id) else { continue };
            let strength = self.screen_strength(monitor, src);
            for (side, there) in sides.iter_mut().zip(video.placed.sides_towards(monitor.placed)) {
                if there {
                    *side = side.max(strength);
                }
            }
        }
        sides
    }

    /// Cinema Mode greift nur im Vollbild und ohne verteilten Film.
    fn cinema_on(&self) -> bool {
        // Der Visualizer füllt seinen Bildschirm selbst, da gibt es keine Balken.
        self.settings.cinema
            && !self.visual_on
            && self.fullscreen
            && !self.settings_open
            && self.span().is_none()
    }

    /// Videobildschirm und sichtbares Bild darauf, in Pixeln des Hauptfensters.
    fn cinema_picture(&self) -> Option<(Rect, Rect)> {
        if !self.cinema_on() {
            return None;
        }
        let config = &self.main.as_ref()?.surface.config;
        let screen = Rect { x: 0.0, y: 0.0, w: config.width as f32, h: config.height as f32 };
        let aspect = self.gpu.as_ref()?.video_aspect()?;
        // Auch Balken, die im Film selbst stecken, leuchten.
        Some((screen, self.light.cinema_bars.crop().apply(screen.fit(aspect))))
    }

    /// Merkt sich, wo Balken sind. Liefert `true`, wenn eine Seite dazugekommen ist.
    fn note_bars(&mut self) -> bool {
        let Some((screen, src)) = self.cinema_picture() else { return false };
        let mut new = false;
        for (seen, here) in self.light.barred.iter_mut().zip(screen.bars_around(src)) {
            new |= here && !*seen;
            *seen |= here;
        }
        new
    }

    /// Auf welchen Seiten des Videobildschirms im Vollbild ein Balken zu sehen ist.
    fn black_sides(&self) -> [bool; 4] {
        let none = [false; 4];
        let Some(gpu) = &self.gpu else { return none };
        let Some(aspect) = gpu.video_aspect() else { return none };
        if !self.fullscreen || self.settings_open || self.visual_on {
            return none;
        }
        // Balken, die im Film selbst stecken.
        let inside = self.light.cinema_bars.crop();
        if let Some(span) = self.span() {
            let Some(video) = self.video_monitor().and_then(|i| self.monitors.get(i)) else {
                return none;
            };
            let picture = match span.fit {
                Fit::Keep => span.picture,
                Fit::Perfect | Fit::Panorama => perfect_picture(&span.boxes, video.physical),
            };
            // Beim Verteilen lassen sie sich abschneiden, dann reicht der Film an ihre Stelle.
            let shown = if self.settings.crop_bars { picture } else { inside.apply(picture) };
            return video.physical.bars_around(shown);
        }
        let Some(main) = &self.main else { return none };
        let config = &main.surface.config;
        let screen = Rect { x: 0.0, y: 0.0, w: config.width as f32, h: config.height as f32 };
        screen.bars_around(inside.apply(screen.fit(aspect)))
    }

    /// Was von einem Nebenbildschirm neben einem Balken bleibt. Ohne Cinema Mode ist er
    /// aus. Mit leuchtet er wie der Balken und geht bei Untertiteln mit ihm aus.
    fn beside_bar(&self, monitor: &Monitor) -> f32 {
        let video = self.video_monitor().and_then(|i| self.monitors.get(i));
        let Some(video) = video else { return 1.0 };
        let sides = video.placed.sides_towards(monitor.placed);
        if !self.cinema_on() {
            let dark = sides.iter().zip(self.black_sides()).any(|(&there, bar)| there && bar);
            return if dark { 0.0 } else { 1.0 };
        }
        (0..4)
            .filter(|&i| sides[i] && self.light.barred[i])
            .fold(1.0, |level, i| level.min(self.light.lit[i]))
    }

    /// Helligkeit eines Nebenbildschirms. Schließt er an einen Balken an, folgt er dem
    /// Regler dafür, damit das Licht ohne Stufe durchläuft.
    fn screen_strength(&self, monitor: &Monitor, src: Rect) -> f32 {
        let strength = self.strength(self.light_place(monitor, src).distance(src))
            * self.settings.tuning(&monitor.id).strength;
        let video = self.video_monitor().and_then(|i| self.monitors.get(i));
        let at_bar = self.cinema_on()
            && video.is_some_and(|v| {
                let sides = v.placed.sides_towards(monitor.placed);
                sides.iter().zip(self.light.barred).any(|(&there, barred)| there && barred)
            });
        if at_bar { strength * self.settings.cinema_level } else { strength }
    }

    /// Cinema Mode: Licht in den schwarzen Balken des Videobildschirms.
    fn cinema_light(&self) -> Option<(AmbientUniform, Vec<u8>)> {
        let (screen, src) = self.cinema_picture()?;
        let bar = src.x.max(src.y).max(screen.w - src.x - src.w).max(screen.h - src.y - src.h);
        if bar < 1.0 {
            return None;
        }
        let unit = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        let uniform = AmbientUniform {
            size: [screen.w, screen.h],
            src_min: [src.x, src.y],
            src_max: [src.x + src.w, src.y + src.h],
            // Zum Bildschirmrand hin fast ausgelaufen, damit das Bild im Mittelpunkt bleibt.
            reach: bar * 2.0,
            strength: self.settings.brightness * (self.settings.cinema_level * 1.6).min(1.0),
            fade: if self.overlays.is_empty() { 1.0 } else { self.fade() },
            scale: [1.0, 1.0],
            warp: self.light.lit,
            crop: self.lit_neighbours(),
            frame: {
                let whole = screen.fit(self.gpu.as_ref()?.video_aspect()?);
                [whole.x, whole.y, whole.w, whole.h]
            },
            ..bytemuck::Zeroable::zeroed()
        };
        Some((uniform, self.light.field(src, unit, screen)))
    }

    fn render_overlay(&self, index: usize) {
        let Some(gpu) = &self.gpu else { return };
        let o = &self.overlays[index];
        let Some(monitor) = self.monitors.iter().find(|m| m.id == o.id) else { return };
        if !self.settings_open && o.kind != Kind::Light {
            let film = (o.kind == Kind::Film).then(|| self.span()).flatten();
            let uniform = film.map(|span| self.wall_uniform(monitor, &span));
            // Ohne Film bleibt der Bildschirm einfach schwarz.
            gpu.render_wall(&o.surface, &o.slot, uniform.as_ref());
            return;
        }

        let light = if self.settings_open { &self.test_light } else { &self.light };
        let Some((src, window)) = self.light_source(light) else { return };
        let m = self.light_place(monitor, src);
        let gap = m.distance(src);
        let uniform = AmbientUniform {
            origin: [m.x, m.y],
            size: [m.w, m.h],
            src_min: [src.x, src.y],
            src_max: [src.x + src.w, src.y + src.h],
            gap,
            reach: self.settings.reach * m.w.max(m.h),
            strength: self.screen_strength(monitor, src) * self.beside_bar(monitor),
            fade: self.fade(),
            digit: if self.settings_open { monitor.number } else { 0 },
            padding: 0,
            scale: [1.0, 1.0],
            warp: [0.0; 4],
            crop: [0.0, 0.0, 1.0, 1.0],
            frame: [0.0; 4],
        };
        gpu.render_ambient(&o.surface, &o.slot, &uniform, &light.field(src, window, m));
    }

    fn toggle_screen(&mut self, id: String) {
        let settings = &mut self.settings;
        // Ist die Verteilung aus, beginnt die Auswahl neu.
        if !settings.span_on {
            settings.span.clear();
        }
        if !settings.span.remove(&id) {
            settings.span.insert(id);
        }
        settings.span_on = !settings.span.is_empty();
    }

    /// Schaltet die Verteilung um; ohne frühere Auswahl auf alle Bildschirme daneben.
    fn toggle_span(&mut self) {
        let Some(video) = self.video_monitor().and_then(|i| self.monitors.get(i)) else { return };
        let others: Vec<&Monitor> =
            self.monitors.iter().filter(|m| m.real != video.real).collect();
        let chosen = others.iter().any(|m| self.settings.span.contains(&m.id));
        let fallback: Vec<String> = others
            .iter()
            .filter(|m| {
                let (a, b) = (m.placed, video.placed);
                let shared = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                shared > a.h * 0.5
            })
            .map(|m| m.id.clone())
            .collect();
        let all: Vec<String> = others.iter().map(|m| m.id.clone()).collect();
        if !self.settings.span_on && !chosen {
            let ids = if fallback.is_empty() { all } else { fallback };
            self.settings.span = ids.into_iter().collect();
        }
        self.settings.span_on = !self.settings.span_on && !self.settings.span.is_empty();
    }

    fn stop_visual(&mut self) {
        self.visual_on = false;
        self.visual_still = None;
        self.visualizer.stop();
    }

    /// Hat die Datei nur Ton, übernimmt der Visualizer.
    fn check_sound_only(&mut self, state: State) {
        if self.visual_on || self.video_seen {
            return;
        }
        if !matches!(state, State::Loading | State::Playing | State::Paused | State::Ended) {
            return;
        }
        let Some(path) = self.player.path() else { return };
        // Unbekannte Endung: kurz abwarten, ob VLC eine Videospur findet.
        let sound_only = visualizer::is_audio_file(path)
            || (state == State::Playing
                && self.player.time_ms() > 700
                && self.player.video_tracks() <= 0);
        if sound_only {
            self.visual_on = true;
            self.visual_time = Instant::now();
            self.visualizer.start();
            self.light.clear();
        }
    }

    /// Größe des Visualizer-Bilds: so geformt wie die Fläche, auf der es zu sehen ist.
    fn visual_size(&self) -> Option<(u32, u32)> {
        let aspect = match self.span() {
            Some(span) => span.area.w / span.area.h,
            None => {
                let config = &self.main.as_ref()?.surface.config;
                // Im Fenster liegt die Leiste unter dem Bild.
                let reserved = if self.fullscreen { 0.0 } else { self.bar_height };
                config.width as f32 / (config.height as f32 - reserved).max(1.0)
            }
        };
        let width = (720.0 * aspect).clamp(640.0, 2048.0).round();
        Some((width as u32, (width / aspect).round().max(2.0) as u32))
    }

    fn draw_visual(&mut self) {
        let now = Instant::now();
        let dt = (now - self.visual_time).as_secs_f32().min(0.1);
        self.visual_time = now;
        let moving = self.visualizer.update(dt);
        let Some((width, height)) = self.visual_size() else { return };
        if !moving && self.visual_still == Some((width, height)) {
            return;
        }
        self.visual_still = (!moving).then_some((width, height));
        let Some(gpu) = &mut self.gpu else { return };
        self.visualizer.draw(&mut self.visual_frame, width, height);
        gpu.upload_frame(&self.visual_frame);
        self.light.analyze_full(&self.visual_frame);
        self.advance_light();
        self.redraw_main();
        self.redraw_overlays();
    }

    /// Führt die Lichtfarben weiter.
    fn advance_light(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_smooth).as_secs_f32().min(0.1);
        self.last_smooth = now;
        self.light_moving = self.light.smooth(dt);
    }

    fn controls_visible(&self) -> bool {
        if self.settings_open || !self.fullscreen || self.player.path().is_none() || self.error.is_some() {
            return true;
        }
        if self.browser.open || self.address.is_some() || self.loading.is_some() {
            return true;
        }
        let over_bar = self.window().is_some_and(|w| {
            self.cursor_window == Some(w.id())
                && self.bar_height > 0.0
                && self.cursor.1 >= (w.inner_size().height as f32 - self.bar_height) as f64
        });
        let popup = self.main.as_ref().is_some_and(|m| egui::Popup::is_any_open(&m.egui));
        over_bar || popup || self.last_mouse.elapsed() < HIDE_AFTER
    }

    fn apply_cursor(&mut self) {
        let show = !self.fullscreen || self.controls_visible();
        self.cursor_shown = show;
        // winit teilt sich den Ein/Aus-Zustand zwischen allen Fenstern, und jedes Fenster
        // ohne Zeiger blendet ihn wieder ein. Das Fenster mit dem Zeiger kommt deshalb zuletzt.
        let mut windows: Vec<&Arc<Window>> = self
            .window()
            .into_iter()
            .chain(self.overlays.iter().map(|o| &o.surface.window))
            .collect();
        windows.sort_by_key(|w| self.cursor_window == Some(w.id()));
        for w in windows {
            w.set_cursor_visible(show);
        }
    }

    fn render_main(&mut self, event_loop: &ActiveEventLoop) {
        if self.note_bars() {
            self.redraw_overlays();
        }
        let hbbtv = self.hbbtv_url().is_some();
        let show_controls = self.controls_visible();
        let video_monitor = self.video_monitor();
        let texts = self.texts();
        // Unter der HbbTV-Seite haben Einblendungen des Players nichts zu suchen.
        let page = self.hbbtv.is_some();
        let announce = !page
            && (self.title_until.is_some()
                || self.retry_at.is_some()
                || self.preparing
                || self.player.state() == State::Loading);
        // Einträge einer Liste bekommen die ausführliche Karte.
        // Ausgewählte Dateien sind keine Sender, für sie genügt der Name.
        let channels = self.playlist.as_ref().filter(|l| !l.from_files);
        let entry = channels.and_then(|l| l.entries.get(l.current));
        let info = entry.filter(|_| announce && !self.browser.open).map(|entry| {
            let (time, offset) = (guide::now(), crate::platform::utc_offset());
            let (current, next) = self
                .guide
                .as_ref()
                .map_or((None, None), |g| g.at(&entry.id, &entry.title, time));
            ui::Info {
                name: &entry.title,
                group: &entry.group,
                logo: self.logos.get(&entry.logo),
                now: current.map(|p| show(p, time, offset)),
                next: next.map(|p| show(p, time, offset)),
            }
        });
        let title = match &self.title {
            Some(title) => (info.is_none() && (self.visual_on || announce)).then(|| title.clone()),
            None => self
                .visual_on
                .then(|| self.player.path()?.file_stem()?.to_str().map(str::to_owned))
                .flatten(),
        };
        let wall = self.span().and_then(|span| {
            let monitor = self.monitors.get(video_monitor?)?;
            Some(self.wall_uniform(monitor, &span))
        });
        let cinema = self.cinema_light();
        let repeat = self.repeatable().then_some(self.settings.repeat);
        let several = self.several();
        let (Some(main), Some(gpu)) = (&mut self.main, &self.gpu) else { return };
        let window = main.surface.window.clone();

        let input = main.state.take_egui_input(&window);
        let waiting = self.preparing || self.retry_at.is_some();
        let done = self.stopped || (self.player.state() == State::Ended && !waiting && !page);
        let stopped = done.then(|| {
            let file = std::path::Path::new(&self.location).file_name().unwrap_or_default();
            self.title.clone().unwrap_or_else(|| file.to_string_lossy().into_owned())
        });
        // Farbtasten gibt es erst, wenn wirklich eine Seite da ist, und nie neben Liste oder
        // Adressfeld. Die rote bleibt zum Öffnen, wenn die Seite nicht von selbst kommt.
        let browsing = self.browser.open || self.address.is_some();
        let colour_keys = !browsing && page && self.page_ready;
        let closed = !page && (!self.settings.autostart || self.autostarted == self.started);
        let red_key = colour_keys || (!browsing && hbbtv && closed);
        let view = ui::View {
            repeat,
            several,
            texts,
            hbbtv,
            red_key,
            colour_keys,
            seek: !page && !self.live,
            player: &self.player,
            show_controls,
            has_video: gpu.video_aspect().is_some(),
            fullscreen: self.fullscreen,
            others: self.settings.others,
            cinema: self.settings.cinema,
            cinema_level: self.settings.cinema_level,
            volume: self.volume,
            muted: self.muted,
            monitors: &self.monitors,
            video: video_monitor,
            span_on: self.settings.span_on,
            span: &self.settings.span,
            fit: self.settings.fit,
            crop_bars: self.settings.crop_bars,
            zoom: self.settings.zoom,
            error: self.error.as_deref(),
            title: title.as_deref(),
            loading: self.loading.is_some(),
            stopped: stopped.as_deref(),
            has_list: self.playlist.is_some(),
            list_open: self.browser.open,
            info,
        };
        let settings_view = self.settings_open.then(|| SettingsView {
            language: self.settings.language,
            monitors: &self.monitors,
            video: video_monitor,
            preview: self.preview,
            others: self.settings.others,
            cinema: self.settings.cinema,
            cinema_level: self.settings.cinema_level,
            brightness: self.settings.brightness,
            reach: self.settings.reach,
            selected: self.selected.as_deref(),
            tuning: &self.settings.tuning,
            focus: &self.settings.focus,
            update: &self.update,
        });
        let canvas = &mut self.canvas;
        let (list, browser) = (self.playlist.as_ref(), &mut self.browser);
        let (address, focus_address) = (&mut self.address, &mut self.focus_address);
        let (logos, programmes) = (&mut self.logos, self.guide.as_ref());
        let mut actions = Vec::new();
        let mut bar_points = 0.0;
        let mut output = main.egui.run_ui(input, |ui| {
            actions.clear();
            match &settings_view {
                Some(settings) => settings_ui::draw(ui, settings, canvas, &mut actions),
                None => {
                    let side = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
                        if let Some(list) = list.filter(|_| browser.open) {
                            let extras = playlist_ui::Extras {
                                logos: &mut *logos,
                                guide: programmes,
                                now: guide::now(),
                                offset: crate::platform::utc_offset(),
                            };
                            playlist_ui::panel(ui, texts, list, browser, extras, actions);
                        }
                    };
                    bar_points = ui::draw(ui, &view, &mut actions, side);
                    if let Some(address) = address {
                        playlist_ui::address(ui, texts, address, focus_address, &mut actions);
                    }
                }
            }
        });
        main.state.handle_platform_output(&window, std::mem::take(&mut output.platform_output));
        if !self.cursor_shown && self.cursor_window == Some(window.id()) {
            window.set_cursor_visible(false);
        }
        let ppp = output.pixels_per_point;
        self.bar_height = bar_points * ppp;
        self.ui_repaint = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| Instant::now().checked_add(v.repaint_delay.max(Duration::from_millis(16))));

        let jobs = main.egui.tessellate(std::mem::take(&mut output.shapes), ppp);
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                main.renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let freed: Vec<_> = output.textures_delta.free.iter().copied().collect();
        output.textures_delta.clear();

        if let Some(frame) = gpu.acquire(&main.surface) {
            let target = frame.texture.create_view(&Default::default());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let (width, height) = (main.surface.config.width, main.surface.config.height);
            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [width, height],
                pixels_per_point: ppp,
            };
            let extra = main.renderer.update_buffers(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &jobs,
                &screen,
            );
            {
                let mut pass = begin_black_pass(&mut encoder, &target).forget_lifetime();
                if let (Some(wall), Some(slot)) = (&wall, &self.main_slot) {
                    gpu.draw_wall(&mut pass, slot, wall);
                } else if let Some(aspect) = gpu.video_aspect().filter(|_| !self.settings_open) {
                    // Im Fenster liegt die Leiste unter dem Bild, im Vollbild darüber. Das Video
                    // einer HbbTV-Seite muss aber immer so liegen wie die Seite selbst.
                    let over = self.fullscreen && !page;
                    let reserved = if over { 0.0 } else { self.bar_height };
                    let area = Rect {
                        x: 0.0,
                        y: 0.0,
                        w: width as f32,
                        h: (height as f32 - reserved).max(1.0),
                    };
                    let r = area.fit(aspect);
                    gpu.draw_video(&mut pass, r.x, r.y, r.w, r.h);
                    if let (Some((uniform, field)), Some(slot)) = (&cinema, &self.main_slot) {
                        gpu.draw_cinema(&mut pass, slot, uniform, field);
                    }
                }
                main.renderer.render(&mut pass, &jobs, &screen);
            }
            gpu.queue.submit(extra.into_iter().chain([encoder.finish()]));
            window.pre_present_notify();
            gpu.queue.present(frame);
        }
        for id in freed {
            main.renderer.free_texture(&id);
        }
        self.arrange_page();

        for action in actions {
            self.apply(event_loop, action);
        }
    }

    fn set_others(&mut self, mode: Others) {
        self.settings.others = mode;
        self.settings.save();
        self.monitor_check = Instant::now();
    }

    fn check_update(&mut self) {
        if matches!(self.update, Update::Checking | Update::Loading) {
            return;
        }
        self.update = Update::Checking;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::UpdateChecked(update::check()));
        });
        self.redraw_main();
    }

    /// Lädt das Setup; wo das nicht geht, öffnet sich die Download-Seite.
    fn install_update(&mut self) {
        let Update::Found(release) = &self.update else { return };
        let Some(setup) = release.setup.clone() else {
            crate::platform::open_page(update::PAGE);
            return;
        };
        let version = release.version.clone();
        self.update = Update::Loading;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let loaded = update::download(&setup, &version);
            let _ = proxy.send_event(UserEvent::UpdateLoaded(loaded));
        });
        self.redraw_main();
    }

    fn apply_span(&mut self, change: impl FnOnce(&mut Self)) {
        change(self);
        self.settings.save();
        self.monitor_check = Instant::now();
        self.redraw_overlays();
    }

    fn apply(&mut self, _event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::Open => self.pick_file(),
            // Nach dem Stoppen wird neu geöffnet: Die Senderbeschreibung kann veraltet sein.
            Action::TogglePause if self.stopped => {
                let (location, title) = (self.location.clone(), self.title.clone());
                self.play(&location, title);
            }
            Action::TogglePause => self.player.toggle_pause(),
            Action::Stop => {
                self.close_hbbtv();
                // „Abspielen“ startet danach wieder den Sender, nicht das Video der Seite.
                if let Some(vod) = self.vod.take() {
                    self.location = vod.location;
                    self.title = vod.title;
                }
                self.loading = None;
                self.title_until = None;
                self.retry_at = None;
                self.started += 1;
                self.preparing = false;
                self.stopped = !self.location.is_empty();
                self.player.stop();
                self.stop_visual();
                if let Some(gpu) = &mut self.gpu {
                    gpu.clear_video();
                }
                self.light.clear();
                self.light_moving = true;
            }
            Action::Seek(ms) => self.player.seek_to(ms),
            Action::Volume(v) => {
                self.volume = v.clamp(0, 150);
                self.muted = false;
                self.player.apply_volume(self.volume, self.muted);
                self.mute_page();
            }
            Action::ToggleMute => {
                self.muted = !self.muted;
                self.player.apply_volume(self.volume, self.muted);
                self.mute_page();
            }
            Action::ToggleFullscreen => self.set_fullscreen(!self.fullscreen),
            Action::Others(mode) => self.set_others(mode),
            Action::NextOthers => self.set_others(self.settings.others.next()),
            // Bei offener Seite ist der Knopf die rote Taste der Fernbedienung.
            Action::Hbbtv => match self.hbbtv {
                Some(_) => self.press_page(remote::RED),
                None => self.open_hbbtv(true),
            },
            Action::Remote(code) => self.press_page(code),
            Action::Repeat => {
                self.settings.repeat = self.settings.repeat.next(self.several());
                self.settings.save();
                // Auch mit der Taste soll man im Vollbild sehen, was jetzt gilt.
                self.last_mouse = Instant::now();
            }
            Action::ToggleCinema => {
                self.settings.cinema = !self.settings.cinema;
                self.settings.save();
                self.redraw_main();
                self.redraw_overlays();
            }
            Action::CinemaLevel(v) => {
                self.settings.cinema_level = v;
                self.redraw_main();
                self.redraw_overlays();
            }
            Action::Brightness(v) => {
                self.settings.brightness = v;
                self.redraw_overlays();
            }
            Action::Reach(v) => {
                self.settings.reach = v;
                self.redraw_overlays();
            }
            Action::OpenSettings => self.open_settings(true),
            Action::Language(language) => {
                self.settings.language = language;
                self.settings.save();
                self.set_taskbar_menu();
                if let Some(tray) = &self.tray {
                    tray.set_labels(self.tray_labels());
                }
                // A message in the old language would be confusing.
                self.error = None;
            }
            Action::CloseSettings => self.open_settings(false),
            Action::CheckUpdate => self.check_update(),
            Action::InstallUpdate => self.install_update(),
            Action::Preview(on) => {
                self.preview = on;
                self.monitor_check = Instant::now();
            }
            Action::ToggleSpan => self.apply_span(Self::toggle_span),
            Action::ToggleScreen(id) => self.apply_span(|app| app.toggle_screen(id)),
            Action::Fit(fit) => self.apply_span(|app| app.settings.fit = fit),
            Action::CropBars(on) => self.apply_span(|app| app.settings.crop_bars = on),
            Action::Zoom(v) => {
                self.settings.zoom = v;
                self.redraw_overlays();
            }
            Action::ResetLayout => self.reset_layout(),
            Action::SelectMonitor(id) => self.selected = Some(id),
            Action::EndFocus => {
                if self.focus.is_some() {
                    self.toggle_focus();
                }
            }
            Action::FocusScreen(id) => {
                if !self.settings.focus.remove(&id) {
                    self.settings.focus.insert(id);
                }
                self.settings.save();
            }
            Action::Tune(id, tuning) => {
                self.settings.set_tuning(&id, tuning);
                self.redraw_overlays();
            }
            Action::MoveMonitor(i, x, y) => self.move_monitor(i, x, y),
            Action::DropMonitor(i, threshold) => self.drop_monitor(i, threshold),
            Action::AudioTrack(id) => self.player.set_audio_track(id),
            Action::SubtitleTrack(id) => self.player.set_subtitle_track(id),
            Action::OpenAddress => {
                self.address = Some(self.settings.address.clone());
                self.focus_address = true;
                self.browser.open = false;
                // Sonst tippt man ins Leere.
                if let Some(w) = self.window() {
                    w.focus_window();
                }
            }
            Action::SubmitAddress => {
                let text = self.address.take().unwrap_or_default();
                let text = text.trim().trim_matches('"');
                if !text.is_empty() {
                    self.open(text.into());
                }
            }
            Action::CloseAddress => self.address = None,
            Action::ToggleList => {
                if let Some(list) = &self.playlist {
                    if self.browser.open {
                        self.browser.open = false;
                    } else {
                        self.browser.show(list);
                    }
                }
            }
            Action::PlayEntry(index) => {
                self.browser.open = false;
                self.play_entry(index);
            }
            Action::Info => {
                self.title_until = match self.title_until {
                    Some(_) => None,
                    None => Some(Instant::now() + TITLE_FOR),
                };
            }
            Action::Step(delta) => {
                if let Some(index) = self.playlist.as_ref().map(|l| l.neighbour(delta)) {
                    self.play_entry(index);
                }
            }
        }
        self.next_tick = Instant::now();
        self.redraw_main();
    }

    /// Wird gerade in ein Textfeld getippt?
    fn typing(&self) -> bool {
        self.main.as_ref().is_some_and(|m| m.egui.text_edit_focused())
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key, repeat: bool) {
        // Im Fokus-Modus ist das Fenster weg; eine Taste auf Schwarz soll nichts Unsichtbares tun.
        if self.focus.is_some() {
            if matches!(key, Key::Named(NamedKey::Escape)) {
                self.apply(event_loop, Action::EndFocus);
            }
            return;
        }
        if self.address.is_some() {
            if matches!(key, Key::Named(NamedKey::Escape)) {
                self.apply(event_loop, Action::CloseAddress);
            }
            return;
        }
        if let Some(list) = self.playlist.as_ref().filter(|_| self.browser.open) {
            let step = match key {
                Key::Named(NamedKey::ArrowUp) => Some(-1),
                Key::Named(NamedKey::ArrowDown) => Some(1),
                _ => None,
            };
            if let Some(step) = step {
                self.browser.move_selection(list, step);
                self.redraw_main();
                return;
            }
            match key {
                Key::Named(NamedKey::Escape) => return self.apply(event_loop, Action::ToggleList),
                Key::Named(NamedKey::Enter) => {
                    if let Some(index) = self.browser.chosen(list) {
                        self.apply(event_loop, Action::PlayEntry(index));
                    }
                    return;
                }
                _ => {}
            }
        }
        if !self.typing() && self.remote_key(key) {
            return;
        }
        // Buchstaben, Leertaste und Pfeile gehören dann dem Textfeld.
        if self.typing() && !matches!(key, Key::Named(NamedKey::PageUp | NamedKey::PageDown)) {
            return;
        }
        let listed = self.playlist.is_some();
        let action = match key {
            Key::Named(NamedKey::Space) if !repeat => Action::TogglePause,
            Key::Named(NamedKey::Escape) if self.settings_open => Action::CloseSettings,
            Key::Named(NamedKey::Escape) if self.fullscreen => Action::ToggleFullscreen,
            Key::Named(NamedKey::ArrowLeft) => Action::Seek(self.player.time_ms() - 5_000),
            Key::Named(NamedKey::ArrowRight) => Action::Seek(self.player.time_ms() + 5_000),
            // Mit einer Liste wird wie beim Fernseher umgeschaltet.
            Key::Named(NamedKey::PageDown | NamedKey::MediaTrackNext) if listed => Action::Step(1),
            Key::Named(NamedKey::PageUp | NamedKey::MediaTrackPrevious) if listed => Action::Step(-1),
            Key::Named(NamedKey::MediaPlayPause) if !repeat => Action::TogglePause,
            Key::Named(NamedKey::PageDown) => Action::Seek(self.player.time_ms() - 60_000),
            Key::Named(NamedKey::PageUp) => Action::Seek(self.player.time_ms() + 60_000),
            Key::Named(NamedKey::ArrowUp) => Action::Volume(self.volume + 5),
            Key::Named(NamedKey::ArrowDown) => Action::Volume(self.volume - 5),
            Key::Character(c) if !repeat => match c.to_lowercase().as_str() {
                "f" => Action::ToggleFullscreen,
                "a" => Action::NextOthers,
                "c" => Action::ToggleCinema,
                "s" if !self.settings_open => Action::ToggleSpan,
                "m" => Action::ToggleMute,
                "w" if !self.settings_open && self.repeatable() => Action::Repeat,
                "o" => Action::Open,
                "u" if !self.settings_open => Action::OpenAddress,
                "l" if !self.settings_open => Action::ToggleList,
                "i" if !self.settings_open => Action::Info,
                "e" if self.settings_open => Action::CloseSettings,
                "e" => Action::OpenSettings,
                "r" => Action::Hbbtv,
                _ => return,
            },
            _ => return,
        };
        self.apply(event_loop, action);
    }

    fn tick(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

        if let Some(tray) = &self.tray {
            tray.set_available(!self.playing());
        }
        if self.focus_check.is_some_and(|t| now >= t) {
            self.focus_check = None;
            let ours = self.window().is_some_and(|w| w.has_focus())
                || self.overlays.iter().any(|o| o.surface.window.has_focus());
            if !ours && !self.dialog_open {
                self.suspended = true;
                self.monitor_check = now;
            }
        }
        if now >= self.monitor_check {
            self.monitor_check = now + Duration::from_secs(1);
            self.sync_overlays(event_loop);
            // Meldungen holen die Taskleiste sonst wieder über die schwarzen Bildschirme.
            for o in self.overlays.iter().filter(|o| o.kind == Kind::Focus) {
                if let Ok(handle) = o.surface.window.window_handle()
                    && let RawWindowHandle::Win32(handle) = handle.as_raw()
                {
                    crate::platform::keep_on_top(handle.hwnd.get());
                }
            }
        }

        self.ask_hbbtv();
        self.autostart_hbbtv();
        self.report_vod(now);
        let state = self.player.state();
        if state != self.last_state {
            self.last_state = state;
            // VLC setzt die Lautstärke erst, sobald die Tonausgabe läuft.
            if state == State::Playing {
                self.player.apply_volume(self.volume, self.muted);
                self.enforce_volume_until = now + Duration::from_secs(2);
            }
            crate::platform::keep_awake(state == State::Playing);
            self.ended(state);
            self.redraw_main();
        }
        self.length = self.length.max(self.player.length_ms());
        if self.guide_from.as_ref().is_some_and(|(_, due)| now >= *due) {
            self.load_guide();
        }
        if self.retry_at.is_some_and(|t| now >= t) {
            self.retry_at = None;
            self.start();
        }
        if self.title_until.is_some_and(|t| now >= t) {
            self.title_until = None;
            self.redraw_main();
        }

        self.hush();
        let level = self.player.volume();
        let silent = self.player.muted();
        // Solange es noch keine Tonausgabe gibt, läuft die Frist nicht ab.
        if state == State::Playing && silent.is_none() {
            self.enforce_volume_until = now + Duration::from_secs(2);
        }
        // Auch das Stummschalten geht verloren, solange die Tonausgabe noch nicht steht. Und
        // Windows merkt sich je Programm, ob es stumm war: Das muss der Knopf überstimmen.
        let wrong = self.muted || silent == Some(true) || (level >= 0 && level != self.volume);
        if now < self.enforce_volume_until && wrong {
            self.player.apply_volume(self.volume, self.muted);
        }

        self.check_sound_only(state);
        if self.visual_on && !self.page_picture {
            self.draw_visual();
        }

        let fading = !self.overlays.is_empty() && self.fade() < 1.0;
        if self.light_moving {
            self.advance_light();
        }
        if fading || self.light_moving {
            self.redraw_overlays();
            if self.settings.cinema {
                self.redraw_main();
            }
        }

        if self.cursor_shown != (!self.fullscreen || self.controls_visible()) {
            self.apply_cursor();
            self.redraw_main();
        }
        if self.ui_repaint.is_some_and(|t| now >= t) {
            self.ui_repaint = None;
            self.redraw_main();
        }
        // Zeitanzeige auch ohne neue Videobilder aktuell halten.
        if state == State::Playing && self.controls_visible() {
            self.redraw_main();
        }

        let animating = self.visual_on && self.visual_still.is_none();
        let wait = if fading || self.light_moving || animating { 15 } else { 200 };
        self.next_tick = now + Duration::from_millis(wait);
        for deadline in [self.ui_repaint, self.focus_check].into_iter().flatten() {
            self.next_tick = self.next_tick.min(deadline.max(now + Duration::from_millis(10)));
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.main.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("AmbiPlayer")
            .with_theme(Some(Theme::Dark))
            .with_window_icon(app_icon(32))
            .with_taskbar_icon(app_icon(256))
            .with_inner_size(LogicalSize::new(1280.0, 740.0))
            // Erst zeigen, wenn das erste Bild steht: Ein leeres Fenster ist unter Windows weiß.
            .with_visible(false);
        let result = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())
            .and_then(|w| Gpu::new(Arc::new(w)));
        let (gpu, surface) = match result {
            Ok(v) => v,
            Err(e) => {
                let message = format!("{}: {e}", self.texts().no_graphics);
                crate::platform::error_box(&message);
                event_loop.exit();
                return;
            }
        };

        let context = egui::Context::default();
        context.set_visuals(egui::Visuals::dark());
        let state = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            &surface.window,
            Some(surface.window.scale_factor() as f32),
            Some(Theme::Dark),
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        let renderer = egui_wgpu::Renderer::new(&gpu.device, gpu.format, Default::default());

        // Videos höchstens in der Auflösung des größten Bildschirms dekodieren.
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let max_w = monitors.iter().map(|m| m.size().width).max().unwrap_or(1920);
        let max_h = monitors.iter().map(|m| m.size().height).max().unwrap_or(1080);
        self.player.set_max_size(max_w, max_h);

        self.main_slot = Some(gpu.create_ambient_slot());
        self.gpu = Some(gpu);
        self.main = Some(Main { surface, egui: context, state, renderer });
        self.advance_light();
        self.refresh_monitors(event_loop);
        for m in &self.monitors {
            eprintln!("monitor {}: Windows {:?}, arranged {:?}", m.number, m.real, m.placed);
        }

        // Mit `--focus` und ohne Film erscheint das Fenster gar nicht erst.
        let focus = std::mem::take(&mut self.options.focus) && self.options.files.is_empty();
        let files = std::mem::take(&mut self.options.files);
        if self.options.gather {
            self.dropped = files;
            self.open_at = Instant::now() + GATHER;
        } else {
            self.open_all(files);
        }
        if self.options.fullscreen {
            self.set_fullscreen(true);
        }
        if self.options.settings {
            self.open_settings(true);
        }
        // Im Vollbild ist das Fenster schon größer als beim Anlegen.
        if let (Some(gpu), Some(main)) = (&self.gpu, &mut self.main) {
            let size = main.surface.window.inner_size();
            gpu.resize(&mut main.surface, size.width, size.height);
        }
        self.render_main(event_loop);
        if let Some(window) = self.window().filter(|_| !focus) {
            window.set_visible(true);
        }
        self.redraw_main();
        self.set_taskbar_menu();
        self.add_tray();
        if focus {
            self.toggle_focus();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Frame => {
                if self.page_picture {
                    // Abholen muss man es trotzdem, sonst meldet der Player keine mehr.
                    self.player.with_new_frame(|_| {});
                    return;
                }
                let Some(gpu) = &mut self.gpu else { return };
                let light = &mut self.light;
                let fresh = self.player.with_new_frame(|frame| {
                    gpu.upload_frame(frame);
                    light.analyze(frame);
                });
                if fresh {
                    gpu.set_video_aspect(self.player.video_aspect());
                    gpu.set_mask(&self.light.mask);
                    self.video_seen = true;
                    if self.visual_on {
                        self.stop_visual();
                    }
                    self.advance_light();
                    self.redraw_main();
                    self.redraw_overlays();
                }
            }
            UserEvent::PageFrame(frame) => {
                let Some(gpu) = self.gpu.as_mut().filter(|_| self.page_picture) else { return };
                gpu.upload_frame(&frame);
                self.light.analyze(&frame);
                gpu.set_video_aspect(Some(frame.width as f32 / frame.height as f32));
                gpu.set_mask(&self.light.mask);
                self.advance_light();
                self.redraw_main();
                self.redraw_overlays();
            }
            UserEvent::Loaded(location, content) => self.loaded(location, content),
            UserEvent::Prepared(started, source, live) => {
                if started == self.started {
                    self.live = live;
                    self.hand_over(&source);
                }
            }
            UserEvent::Guide(address, guide) => {
                if self.guide_from.as_ref().is_some_and(|(wanted, _)| *wanted == address) {
                    // Schlägt ein späteres Holen fehl, bleibt der alte Stand.
                    match guide {
                        Ok(guide) => self.guide = Some(guide),
                        Err(e) => eprintln!("programme guide: {e}"),
                    }
                    self.redraw_main();
                }
            }
            UserEvent::Logo(location, picture) => {
                if let Some(main) = &self.main {
                    self.logos.arrived(&main.egui, location, picture);
                    self.redraw_main();
                }
            }
            UserEvent::ToggleFocus | UserEvent::Tray(TrayEvent::ToggleFocus) => self.toggle_focus(),
            UserEvent::Tray(TrayEvent::Show) => {
                if self.focus.is_some() {
                    self.toggle_focus();
                } else {
                    self.show_player();
                }
            }
            UserEvent::Tray(TrayEvent::Quit) => self.quit(event_loop),
            UserEvent::HbbtvChecked(started, url, found) => {
                eprintln!("hbbtv: {url} {}", if found { "found" } else { "not available" });
                if found && started == self.started {
                    self.hbbtv_ready = Some((started, url));
                    self.redraw_main();
                }
            }
            UserEvent::Hbbtv(request) => self.hbbtv_request(request),
            UserEvent::UpdateChecked(found) => {
                self.update = match found {
                    Ok(Some(release)) => Update::Found(release),
                    Ok(None) => Update::Current,
                    Err(e) => Update::Failed(e),
                };
                self.redraw_main();
            }
            UserEvent::UpdateLoaded(setup) => match setup.and_then(|setup| update::install(&setup)) {
                // Das Setup ersetzt das Programm und startet es danach neu.
                Ok(()) => {
                    self.settings.save();
                    self.quit(event_loop);
                }
                Err(e) => {
                    self.update = Update::Failed(e);
                    self.redraw_main();
                }
            },
            UserEvent::Received(files) => {
                if self.focus.is_some() {
                    self.toggle_focus();
                }
                self.open_settings(false);
                self.show_player();
                self.dropped.extend(files);
                self.open_at = Instant::now() + GATHER;
            }
            UserEvent::Picked(files) => {
                self.dialog_open = false;
                self.suspended = false;
                self.monitor_check = Instant::now();
                self.open_all(files);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is_main = self.window().is_some_and(|w| w.id() == id);
        let overlay = self.overlays.iter().position(|o| o.surface.window.id() == id);
        if !is_main && overlay.is_none() {
            return;
        }

        // Tasten bekommt egui nur, wenn es ein Textfeld zu füllen gibt.
        let for_text = self.browser.open || self.address.is_some();
        if is_main && (for_text || !matches!(event, WindowEvent::KeyboardInput { .. })) {
            if let Some(main) = &mut self.main {
                let response = main.state.on_window_event(&main.surface.window, &event);
                if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
                    main.surface.window.request_redraw();
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                if is_main {
                    self.quit(event_loop);
                }
            }
            WindowEvent::Resized(size) => {
                if is_main
                    && let Some(page) = &self.hbbtv
                    && let Some((_, place)) = self.hbbtv_place()
                {
                    page.layout(place);
                }
                if let Some(gpu) = &self.gpu {
                    match overlay {
                        Some(i) => gpu.resize(&mut self.overlays[i].surface, size.width, size.height),
                        None => {
                            if let Some(main) = &mut self.main {
                                gpu.resize(&mut main.surface, size.width, size.height);
                            }
                        }
                    }
                }
            }
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } if is_main => {
                self.monitor_check = Instant::now() + Duration::from_millis(200);
            }
            WindowEvent::RedrawRequested => match overlay {
                Some(i) => self.render_overlay(i),
                None => self.render_main(event_loop),
            },
            WindowEvent::Focused(true) => {
                self.focus_check = None;
                if std::mem::take(&mut self.suspended) {
                    self.monitor_check = Instant::now();
                    self.next_tick = Instant::now();
                }
            }
            WindowEvent::Focused(false) => {
                let when = Instant::now() + Duration::from_millis(250);
                self.focus_check = Some(when);
                self.next_tick = self.next_tick.min(when);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_window = Some(id);
                if is_main {
                    self.cursor = (position.x, position.y);
                }
                // Windows meldet auch ohne Bewegung Positionen, deshalb zählt nur,
                // ob sich der Zeiger auf dem Desktop wirklich verschoben hat.
                let window = match overlay {
                    Some(i) => Some(&self.overlays[i].surface.window),
                    None => self.window(),
                };
                let Some(origin) = window.and_then(|w| w.inner_position().ok()) else { return };
                let desktop = (origin.x as f64 + position.x, origin.y as f64 + position.y);
                let moved = (desktop.0 - self.desktop_cursor.0).abs()
                    + (desktop.1 - self.desktop_cursor.1).abs();
                if moved > 2.0 {
                    self.desktop_cursor = desktop;
                    self.last_mouse = Instant::now();
                    if !self.cursor_shown {
                        self.apply_cursor();
                        self.redraw_main();
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if self.cursor_window == Some(id) {
                    self.cursor_window = None;
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.last_mouse = Instant::now();
                // Ein Doppelklick auf einen schwarzen Bildschirm beendet den Fokus-Modus.
                if overlay.is_some_and(|i| self.overlays[i].kind == Kind::Focus) {
                    if self.last_click.elapsed() < Duration::from_millis(400) {
                        self.last_click = Instant::now() - Duration::from_secs(5);
                        self.toggle_focus();
                    } else {
                        self.last_click = Instant::now();
                    }
                    return;
                }
                let on_video = !is_main
                    || self.window().is_some_and(|w| {
                        let bar = if self.controls_visible() { self.bar_height } else { 0.0 };
                        self.cursor.1 < (w.inner_size().height as f32 - bar) as f64
                    });
                let popup = self.main.as_ref().is_some_and(|m| egui::Popup::is_any_open(&m.egui));
                let covered = self.browser.open || self.address.is_some();
                if on_video && !popup && !covered && !self.settings_open {
                    if self.last_click.elapsed() < Duration::from_millis(400) {
                        self.last_click = Instant::now() - Duration::from_secs(5);
                        self.set_fullscreen(!self.fullscreen);
                    } else {
                        self.last_click = Instant::now();
                    }
                }
            }
            WindowEvent::DroppedFile(path) => {
                self.dropped.push(path);
                self.open_at = Instant::now();
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed =>
            {
                self.key(event_loop, &event.logical_key, event.repeat);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Erst jetzt sind alle zusammen hineingezogenen Dateien gemeldet.
        if !self.dropped.is_empty() && Instant::now() >= self.open_at {
            let files = std::mem::take(&mut self.dropped);
            self.open_all(files);
        }
        if Instant::now() >= self.next_tick || Instant::now() >= self.monitor_check {
            self.tick(event_loop);
        }
        let waiting = (!self.dropped.is_empty()).then_some(self.open_at);
        let next = waiting.map_or(self.next_tick, |at| at.min(self.next_tick));
        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.player.stop();
        self.hbbtv = None;
        self.tray = None;
        self.settings.save();
        crate::platform::keep_awake(false);
        self.overlays.clear();
    }
}
