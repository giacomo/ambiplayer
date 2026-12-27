//! Einstellungsbildschirm: Monitore anordnen und Licht einstellen.

use egui::{
    Align2, Color32, FontId, Frame, Margin, Panel, Pos2, Rect, Sense, Slider, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

use crate::i18n::Language;
use crate::layout::{Monitor, Others};
use crate::ui::{Action, level_slider, others_name};

pub struct SettingsView<'a> {
    pub language: Language,
    pub monitors: &'a [Monitor],
    /// Index des Bildschirms, auf dem das Video läuft.
    pub video: Option<usize>,
    pub preview: bool,
    pub others: Others,
    pub cinema: bool,
    pub cinema_level: f32,
    pub brightness: f32,
    pub reach: f32,
}

/// Abbildung Desktop -> Zeichenfläche. Bleibt während des Ziehens eingefroren.
#[derive(Clone, Copy)]
pub struct Canvas {
    origin: Pos2,
    center: Vec2,
    scale: f32,
}

impl Canvas {
    fn new(area: Rect, monitors: &[Monitor]) -> Self {
        let mut bounds = Rect::NOTHING;
        for m in monitors {
            let p = m.placed;
            bounds = bounds.union(Rect::from_min_size(pos2(p.x, p.y), vec2(p.w, p.h)));
        }
        // Rundherum Platz lassen, damit man Bildschirme an jede Seite ziehen kann.
        let room = bounds.size() * 1.6 + Vec2::splat(1.0);
        let scale = (area.width() / room.x).min(area.height() / room.y);
        Canvas { origin: area.center(), center: bounds.center().to_vec2(), scale }
    }

    fn to_screen(self, m: &Monitor) -> Rect {
        let p = m.placed;
        let min = self.origin + (vec2(p.x, p.y) - self.center) * self.scale;
        Rect::from_min_size(min, vec2(p.w, p.h) * self.scale)
    }
}

pub fn draw(ui: &mut Ui, view: &SettingsView, canvas: &mut Option<Canvas>, actions: &mut Vec<Action>) {
    let t = view.language.texts();
    let dark = Color32::from_rgb(18, 18, 22);
    let bar = Frame::new().fill(dark).inner_margin(Margin::symmetric(16, 10));

    Panel::top("settings_head").frame(bar).show(ui, |ui| {
        ui.heading(t.arrange_title);
        ui.label(t.arrange_help);
    });

    Panel::bottom("settings_foot").frame(bar).show(ui, |ui| {
        ui.spacing_mut().slider_width = 160.0;
        ui.horizontal(|ui| {
            let mut brightness = view.brightness;
            if ui.add(Slider::new(&mut brightness, 0.0..=2.0).text(t.brightness)).changed() {
                actions.push(Action::Brightness(brightness));
            }
            ui.add_space(24.0);
            let mut reach = view.reach;
            if ui.add(Slider::new(&mut reach, 0.15..=1.5).text(t.reach)).changed() {
                actions.push(Action::Reach(reach));
            }
            ui.add_space(24.0);
            if let Some(level) = level_slider(ui, t, view.cinema_level, view.cinema) {
                actions.push(Action::CinemaLevel(level));
            }
        });
        ui.horizontal(|ui| {
            ui.label(t.other_screens).on_hover_text(t.others_hint);
            for mode in Others::ALL {
                if ui.selectable_label(view.others == mode, others_name(t, mode)).clicked() {
                    actions.push(Action::Others(mode));
                }
            }
            ui.add_space(12.0);
            let mut cinema = view.cinema;
            if ui.checkbox(&mut cinema, t.cinema).on_hover_text(t.cinema_hint).changed() {
                actions.push(Action::ToggleCinema);
            }
            ui.add_space(12.0);
            let mut preview = view.preview;
            if ui.checkbox(&mut preview, t.show_preview).changed() {
                actions.push(Action::Preview(preview));
            }
        });
        ui.horizontal(|ui| {
            if ui.button(t.reset_layout).clicked() {
                *canvas = None;
                actions.push(Action::ResetLayout);
            }
            if ui.button(t.done).clicked() {
                actions.push(Action::CloseSettings);
            }
            ui.add_space(24.0);
            ui.label(t.language);
            for language in Language::ALL {
                if ui.selectable_label(view.language == language, language.name()).clicked() {
                    actions.push(Action::Language(language));
                }
            }
        });
    });

    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, 0.0, Color32::from_rgb(8, 8, 10));
    if view.monitors.is_empty() {
        return;
    }
    let dragging = ui.ctx().dragged_id().is_some();
    let map = match *canvas {
        Some(c) if dragging => c,
        _ => Canvas::new(area, view.monitors),
    };
    *canvas = Some(map);

    for (i, m) in view.monitors.iter().enumerate() {
        let rect = map.to_screen(m);
        let response = ui.interact(rect, ui.scope_id().with(("monitor", &m.id)), Sense::drag());
        if response.dragged() && response.drag_delta() != Vec2::ZERO {
            let delta = response.drag_delta() / map.scale;
            actions.push(Action::MoveMonitor(i, m.placed.x + delta.x, m.placed.y + delta.y));
        }
        if response.drag_stopped() {
            // Einrasten ab etwa 14 Punkten Abstand auf der Zeichenfläche.
            actions.push(Action::DropMonitor(i, 14.0 / map.scale));
        }
        let response = response.on_hover_and_drag_cursor(egui::CursorIcon::Grab);

        let is_video = view.video == Some(i);
        let fill = if is_video {
            Color32::from_rgb(0, 92, 128)
        } else if response.hovered() || response.dragged() {
            Color32::from_rgb(70, 70, 82)
        } else {
            Color32::from_rgb(48, 48, 58)
        };
        let painter = ui.painter();
        painter.rect(
            rect.shrink(1.0),
            4.0,
            fill,
            Stroke::new(1.5, Color32::from_gray(170)),
            StrokeKind::Inside,
        );
        let size = (rect.height() * 0.4).clamp(12.0, 46.0);
        painter.text(
            rect.center() - vec2(0.0, size * 0.2),
            Align2::CENTER_CENTER,
            m.number,
            FontId::proportional(size),
            Color32::WHITE,
        );
        let mut info = format!("{}×{}", m.real.w, m.real.h);
        if is_video {
            info += " · Video";
        }
        painter.text(
            rect.center() + vec2(0.0, size * 0.55),
            Align2::CENTER_CENTER,
            info,
            FontId::proportional((size * 0.35).clamp(9.0, 14.0)),
            Color32::from_gray(220),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ambient::Rect as Screen;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    fn monitor(number: u32, x: f32, y: f32, w: f32, h: f32) -> Monitor {
        let r = Screen { x, y, w, h };
        Monitor { id: number.to_string(), number, real: r, placed: r, physical: r }
    }

    /// Ziehen mit der Maus muss genau den angefassten Bildschirm verschieben.
    #[test]
    fn dragging_a_box_moves_that_monitor() {
        let monitors =
            [monitor(1, 0.0, 0.0, 3840.0, 2160.0), monitor(4, -1280.0, 1598.0, 1280.0, 400.0)];
        let view = SettingsView {
            language: Language::English,
            monitors: &monitors,
            video: Some(0),
            preview: false,
            others: Others::Ambilight,
            cinema: false,
            cinema_level: 0.5,
            brightness: 1.0,
            reach: 0.6,
        };
        let context = egui::Context::default();
        let mut canvas = None;
        let frame = |events: Vec<Event>, canvas: &mut Option<Canvas>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                events,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut output = context.run_ui(input, |ui| {
                actions.clear();
                draw(ui, &view, canvas, &mut actions);
            });
            output.textures_delta.clear();
            actions
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        frame(vec![], &mut canvas);
        frame(vec![], &mut canvas);
        let map = canvas.unwrap();
        let from = map.to_screen(&monitors[1]).center();
        let to = from + vec2(60.0, 40.0);
        frame(vec![Event::PointerMoved(from)], &mut canvas);
        frame(vec![button(from, true)], &mut canvas);
        let moved = frame(vec![Event::PointerMoved(to)], &mut canvas);
        let dropped = frame(vec![button(to, false)], &mut canvas);

        let Some(Action::MoveMonitor(1, x, y)) = moved.first() else {
            panic!("kein Verschieben gemeldet");
        };
        assert!((x - (-1280.0 + 60.0 / map.scale)).abs() < 1.0);
        assert!((y - (1598.0 + 40.0 / map.scale)).abs() < 1.0);
        assert!(dropped.iter().any(|a| matches!(a, Action::DropMonitor(1, _))));
    }
}
