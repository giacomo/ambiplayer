//! Fenster, Eingaben und Ablaufsteuerung.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Fullscreen, Theme, Window, WindowId, WindowLevel};

use crate::ambient::{LightMap, Rect};
use crate::gpu::{AmbientSlot, AmbientUniform, Gpu, Surface, begin_black_pass};
use crate::i18n::Texts;
use crate::layout::{self, Monitor, Settings};
use crate::settings_ui::{self, Canvas, SettingsView};
use crate::ui::{self, Action};
use crate::vlc::{Player, State};

const HIDE_AFTER: Duration = Duration::from_secs(5);
/// Erst sind die Nebenbildschirme schwarz, dann blendet das Licht ein.
const BLACK_PHASE: f32 = 0.35;
const FADE_PHASE: f32 = 1.2;

pub enum UserEvent {
    Frame,
    Picked(Option<PathBuf>),
}

#[derive(Default)]
pub struct Options {
    pub file: Option<PathBuf>,
    pub fullscreen: bool,
    pub muted: bool,
    pub settings: bool,
}

struct Main {
    surface: Surface,
    egui: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
}

struct Overlay {
    surface: Surface,
    slot: AmbientSlot,
    id: String,
    real: Rect,
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    options: Options,

    // Reihenfolge = Freigabereihenfolge.
    overlays: Vec<Overlay>,
    main: Option<Main>,
    gpu: Option<Gpu>,
    player: Player,

    light: LightMap,
    settings: Settings,
    monitors: Vec<Monitor>,
    settings_open: bool,
    /// Nummern und Testlicht zeigen, solange die Einstellungen offen sind.
    preview: bool,
    test_light: LightMap,
    canvas: Option<Canvas>,
    volume: i32,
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

    last_smooth: Instant,
    light_moving: bool,
    last_state: State,
    ui_repaint: Option<Instant>,
    next_tick: Instant,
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
        Self {
            proxy,
            options,
            overlays: Vec::new(),
            main: None,
            gpu: None,
            player,
            light: LightMap::default(),
            settings,
            monitors: Vec::new(),
            settings_open: false,
            preview: true,
            test_light: LightMap::test_pattern(),
            canvas: None,
            volume: 80,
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

    fn open(&mut self, path: PathBuf) {
        self.error = None;
        match self.player.open(&path, self.texts()) {
            Ok(()) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.clear_video();
                }
                self.light.clear();
                self.light_moving = true;
                if let Some(w) = self.window() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    w.set_title(&format!("{name} – AmbiPlayer"));
                }
            }
            Err(e) => self.error = Some(e),
        }
        self.redraw_main();
    }

    fn pick_file(&mut self) {
        if std::mem::replace(&mut self.dialog_open, true) {
            return;
        }
        let proxy = self.proxy.clone();
        let t = self.texts();
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new()
                .set_title(t.open_video)
                .add_filter(
                    t.videos,
                    &[
                        "mkv", "mp4", "avi", "mov", "webm", "m4v", "wmv", "flv", "ts", "m2ts",
                        "mpg", "mpeg", "ogv", "3gp", "vob",
                    ],
                )
                .add_filter(t.all_files, &["*"])
                .pick_file();
            let _ = proxy.send_event(UserEvent::Picked(file));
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
                (name, id, monitor_rect(m))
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

        let lit = if self.settings_open {
            self.preview
        } else {
            self.fullscreen && self.settings.ambilight
        };
        let wanted: Vec<&MonitorHandle> = match window.current_monitor() {
            Some(video) if lit && !self.suspended => handles
                .iter()
                // Gespiegelte Bildschirme liegen an derselben Position.
                .filter(|m| m.position() != video.position())
                .collect(),
            _ => Vec::new(),
        };
        let unchanged = wanted.len() == self.overlays.len()
            && wanted.iter().zip(&self.overlays).all(|(m, o)| monitor_rect(m) == o.real);
        if unchanged {
            return;
        }

        self.overlays.clear();
        let Some(gpu) = &self.gpu else { return };
        for handle in wanted {
            let real = monitor_rect(handle);
            let Some(monitor) = self.monitors.iter().find(|m| m.real == real) else { continue };
            let attributes = Window::default_attributes()
                .with_title("AmbiPlayer Ambilight")
                .with_decorations(false)
                .with_position(handle.position())
                .with_inner_size(handle.size())
                .with_fullscreen(Some(Fullscreen::Borderless(Some(handle.clone()))))
                .with_skip_taskbar(true)
                .with_active(false);
            let surface = event_loop
                .create_window(attributes)
                .map_err(|e| e.to_string())
                .and_then(|w| gpu.create_surface(Arc::new(w)));
            match surface {
                Ok(surface) => {
                    // Erst jetzt nach vorne holen: Vollbild + „immer oben“ schon beim
                    // Erzeugen lässt DirectX die Swapchain ablehnen.
                    surface.window.set_window_level(WindowLevel::AlwaysOnTop);
                    eprintln!("ambilight on monitor {}: {real:?}", monitor.number);
                    self.overlays.push(Overlay {
                        surface,
                        slot: gpu.create_ambient_slot(),
                        id: monitor.id.clone(),
                        real,
                    });
                }
                Err(e) => eprintln!("ambilight window failed: {e}"),
            }
        }
        self.overlays_since = Instant::now();
        self.apply_cursor();
        for i in 0..self.overlays.len() {
            self.render_overlay(i);
        }
        if !self.overlays.is_empty() {
            window.focus_window();
        }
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

    /// Lage des leuchtenden Bilds (ohne schwarze Balken) in der eigenen Anordnung.
    fn light_source(&self, light: &LightMap) -> Option<Rect> {
        let screen = self.monitors.get(self.video_monitor()?)?.placed;
        // Das Testlicht füllt immer den ganzen Bildschirm.
        let aspect = match self.gpu.as_ref()?.video_aspect() {
            Some(aspect) if !self.settings_open => aspect,
            _ => screen.w / screen.h,
        };
        Some(light.crop.apply(screen.fit(aspect)))
    }

    fn render_overlay(&self, index: usize) {
        let light = if self.settings_open { &self.test_light } else { &self.light };
        let (Some(gpu), Some(src)) = (&self.gpu, self.light_source(light)) else { return };
        let o = &self.overlays[index];
        let Some(monitor) = self.monitors.iter().find(|m| m.id == o.id) else { return };
        let m = monitor.placed;
        let gap = m.distance(src);
        let uniform = AmbientUniform {
            origin: [m.x, m.y],
            size: [m.w, m.h],
            src_min: [src.x, src.y],
            src_max: [src.x + src.w, src.y + src.h],
            gap,
            reach: self.settings.reach * m.w.max(m.h),
            // Weiter entfernte Bildschirme bekommen etwas weniger Licht ab.
            strength: self.settings.brightness / (1.0 + gap / 3000.0),
            fade: self.fade(),
            digit: if self.settings_open { monitor.number } else { 0 },
            padding: [0; 3],
        };
        gpu.render_ambient(&o.surface, &o.slot, &uniform, &light.field(src, m));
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
        let show_controls = self.controls_visible();
        let video_monitor = self.video_monitor();
        let texts = self.texts();
        let (Some(main), Some(gpu)) = (&mut self.main, &self.gpu) else { return };
        let window = main.surface.window.clone();

        let input = main.state.take_egui_input(&window);
        let view = ui::View {
            texts,
            player: &self.player,
            show_controls,
            has_video: gpu.video_aspect().is_some(),
            fullscreen: self.fullscreen,
            ambilight: self.settings.ambilight,
            volume: self.volume,
            muted: self.muted,
            monitors: self.monitors.len(),
            error: self.error.as_deref(),
        };
        let settings_view = self.settings_open.then(|| SettingsView {
            language: self.settings.language,
            monitors: &self.monitors,
            video: video_monitor,
            preview: self.preview,
            ambilight: self.settings.ambilight,
            brightness: self.settings.brightness,
            reach: self.settings.reach,
        });
        let canvas = &mut self.canvas;
        let mut actions = Vec::new();
        let mut bar_points = 0.0;
        let mut output = main.egui.run_ui(input, |ui| {
            actions.clear();
            match &settings_view {
                Some(settings) => settings_ui::draw(ui, settings, canvas, &mut actions),
                None => bar_points = ui::draw(ui, &view, &mut actions),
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
                if let Some(aspect) = gpu.video_aspect().filter(|_| !self.settings_open) {
                    // Im Fenster liegt die Leiste unter dem Bild, im Vollbild darüber.
                    let reserved = if self.fullscreen { 0.0 } else { self.bar_height };
                    let area = Rect {
                        x: 0.0,
                        y: 0.0,
                        w: width as f32,
                        h: (height as f32 - reserved).max(1.0),
                    };
                    let r = area.fit(aspect);
                    gpu.draw_video(&mut pass, r.x, r.y, r.w, r.h);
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

        for action in actions {
            self.apply(event_loop, action);
        }
    }

    fn apply(&mut self, _event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::Open => self.pick_file(),
            Action::TogglePause => self.player.toggle_pause(),
            Action::Stop => {
                self.player.stop();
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
            }
            Action::ToggleMute => {
                self.muted = !self.muted;
                self.player.apply_volume(self.volume, self.muted);
            }
            Action::ToggleFullscreen => self.set_fullscreen(!self.fullscreen),
            Action::ToggleAmbilight => {
                self.settings.ambilight = !self.settings.ambilight;
                self.settings.save();
                self.monitor_check = Instant::now();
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
                // A message in the old language would be confusing.
                self.error = None;
            }
            Action::CloseSettings => self.open_settings(false),
            Action::Preview(on) => {
                self.preview = on;
                self.monitor_check = Instant::now();
            }
            Action::ResetLayout => self.reset_layout(),
            Action::MoveMonitor(i, x, y) => self.move_monitor(i, x, y),
            Action::DropMonitor(i, threshold) => self.drop_monitor(i, threshold),
            Action::AudioTrack(id) => self.player.set_audio_track(id),
            Action::SubtitleTrack(id) => self.player.set_subtitle_track(id),
        }
        self.next_tick = Instant::now();
        self.redraw_main();
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key, repeat: bool) {
        let action = match key {
            Key::Named(NamedKey::Space) if !repeat => Action::TogglePause,
            Key::Named(NamedKey::Escape) if self.settings_open => Action::CloseSettings,
            Key::Named(NamedKey::Escape) if self.fullscreen => Action::ToggleFullscreen,
            Key::Named(NamedKey::ArrowLeft) => Action::Seek(self.player.time_ms() - 5_000),
            Key::Named(NamedKey::ArrowRight) => Action::Seek(self.player.time_ms() + 5_000),
            Key::Named(NamedKey::PageDown) => Action::Seek(self.player.time_ms() - 60_000),
            Key::Named(NamedKey::PageUp) => Action::Seek(self.player.time_ms() + 60_000),
            Key::Named(NamedKey::ArrowUp) => Action::Volume(self.volume + 5),
            Key::Named(NamedKey::ArrowDown) => Action::Volume(self.volume - 5),
            Key::Character(c) if !repeat => match c.to_lowercase().as_str() {
                "f" => Action::ToggleFullscreen,
                "a" => Action::ToggleAmbilight,
                "m" => Action::ToggleMute,
                "o" => Action::Open,
                "e" if self.settings_open => Action::CloseSettings,
                "e" => Action::OpenSettings,
                _ => return,
            },
            _ => return,
        };
        self.apply(event_loop, action);
    }

    fn tick(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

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
        }

        let state = self.player.state();
        if state != self.last_state {
            self.last_state = state;
            // VLC setzt die Lautstärke erst, sobald die Tonausgabe läuft.
            if state == State::Playing {
                self.player.apply_volume(self.volume, self.muted);
            }
            if state == State::Error {
                self.error = Some(self.texts().cannot_play.into());
            }
            crate::platform::keep_awake(state == State::Playing);
            self.redraw_main();
        }

        let fading = !self.overlays.is_empty() && self.fade() < 1.0;
        if self.light_moving {
            self.advance_light();
        }
        if fading || self.light_moving {
            self.redraw_overlays();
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

        let wait = if fading || self.light_moving { 15 } else { 200 };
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
            .with_inner_size(LogicalSize::new(1100.0, 660.0));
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

        self.gpu = Some(gpu);
        self.main = Some(Main { surface, egui: context, state, renderer });
        self.advance_light();
        self.refresh_monitors(event_loop);
        for m in &self.monitors {
            eprintln!("monitor {}: Windows {:?}, arranged {:?}", m.number, m.real, m.placed);
        }

        if let Some(file) = self.options.file.take() {
            self.open(file);
        }
        if self.options.fullscreen {
            self.set_fullscreen(true);
        }
        if self.options.settings {
            self.open_settings(true);
        }
        self.redraw_main();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Frame => {
                let Some(gpu) = &mut self.gpu else { return };
                let light = &mut self.light;
                let fresh = self.player.with_new_frame(|frame| {
                    gpu.upload_frame(frame);
                    light.analyze(frame);
                });
                if fresh {
                    self.advance_light();
                    self.redraw_main();
                    self.redraw_overlays();
                }
            }
            UserEvent::Picked(file) => {
                self.dialog_open = false;
                self.suspended = false;
                self.monitor_check = Instant::now();
                if let Some(file) = file {
                    self.open(file);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is_main = self.window().is_some_and(|w| w.id() == id);
        let overlay = self.overlays.iter().position(|o| o.surface.window.id() == id);
        if !is_main && overlay.is_none() {
            return;
        }

        if is_main && !matches!(event, WindowEvent::KeyboardInput { .. }) {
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
                    self.player.stop();
                    self.overlays.clear();
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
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
                let on_video = !is_main
                    || self.window().is_some_and(|w| {
                        let bar = if self.controls_visible() { self.bar_height } else { 0.0 };
                        self.cursor.1 < (w.inner_size().height as f32 - bar) as f64
                    });
                let popup = self.main.as_ref().is_some_and(|m| egui::Popup::is_any_open(&m.egui));
                if on_video && !popup && !self.settings_open {
                    if self.last_click.elapsed() < Duration::from_millis(400) {
                        self.last_click = Instant::now() - Duration::from_secs(5);
                        self.set_fullscreen(!self.fullscreen);
                    } else {
                        self.last_click = Instant::now();
                    }
                }
            }
            WindowEvent::DroppedFile(path) => self.open(path),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed =>
            {
                self.key(event_loop, &event.logical_key, event.repeat);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if Instant::now() >= self.next_tick || Instant::now() >= self.monitor_check {
            self.tick(event_loop);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.player.stop();
        self.settings.save();
        crate::platform::keep_awake(false);
        self.overlays.clear();
    }
}
