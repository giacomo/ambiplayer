//! Senderliste und Adressfeld (egui).

use egui::{
    Align2, Color32, ComboBox, FontId, Frame, Margin, Panel, Rect, Response, RichText, ScrollArea,
    Sense, TextEdit, Ui, vec2,
};

use crate::guide::{self, Guide};
use crate::i18n::Texts;
use crate::logos::Logos;
use crate::playlist::{Entry, Playlist};
use crate::ui::Action;

const ROW: f32 = 50.0;
/// Platz für das Logo links in jeder Zeile.
const LOGO: egui::Vec2 = vec2(54.0, 36.0);

/// Was die Liste außer den Einträgen zeigt.
pub struct Extras<'a> {
    pub logos: &'a mut Logos,
    pub guide: Option<&'a Guide>,
    pub now: i64,
    pub offset: i64,
}

/// Zustand der Senderliste.
#[derive(Default)]
pub struct Browser {
    pub open: bool,
    pub search: String,
    pub group: Option<usize>,
    /// Mit den Pfeiltasten gewählter Platz innerhalb der Treffer.
    pub selected: usize,
    /// Die Auswahl beim nächsten Zeichnen ins Bild holen.
    pub reveal: bool,
    pub focus: bool,
}

impl Browser {
    /// Öffnet die Liste beim laufenden Eintrag.
    pub fn show(&mut self, playlist: &Playlist) {
        let matches = playlist.matches(&self.search, self.group);
        self.selected = matches.iter().position(|&i| i == playlist.current).unwrap_or(0);
        self.open = true;
        self.reveal = true;
        self.focus = true;
    }

    pub fn move_selection(&mut self, playlist: &Playlist, delta: isize) {
        let count = playlist.matches(&self.search, self.group).len() as isize;
        self.selected = (self.selected as isize + delta).clamp(0, (count - 1).max(0)) as usize;
        self.reveal = true;
    }

    pub fn chosen(&self, playlist: &Playlist) -> Option<usize> {
        playlist.matches(&self.search, self.group).get(self.selected).copied()
    }
}

/// Liste am linken Rand, über dem Bild.
pub fn panel(
    ui: &mut Ui,
    t: &Texts,
    playlist: &Playlist,
    browser: &mut Browser,
    extras: Extras,
    actions: &mut Vec<Action>,
) {
    let frame = Frame::new()
        .fill(Color32::from_black_alpha(225))
        .inner_margin(Margin::symmetric(12, 10));
    let width = (ui.max_rect().width() * 0.45).min(360.0);
    Panel::left("playlist").exact_size(width).resizable(false).frame(frame).show(ui, |ui| {
        let search = TextEdit::singleline(&mut browser.search)
            .hint_text(t.search)
            .desired_width(f32::INFINITY);
        let search = ui.add(search);
        if std::mem::take(&mut browser.focus) {
            search.request_focus();
        }
        let mut changed = search.changed();

        if !playlist.groups.is_empty() {
            let name = |i: Option<usize>| match i.and_then(|i| playlist.groups.get(i)) {
                Some(group) => group.as_str(),
                None => t.all_groups,
            };
            ComboBox::from_id_salt("group")
                .selected_text(name(browser.group))
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    let all = std::iter::once(None).chain((0..playlist.groups.len()).map(Some));
                    for group in all {
                        changed |= ui.selectable_value(&mut browser.group, group, name(group)).changed();
                    }
                });
        }
        if changed {
            browser.selected = 0;
            browser.reveal = true;
        }

        let matches = playlist.matches(&browser.search, browser.group);
        let count = format!("{} / {}", matches.len(), playlist.entries.len());
        ui.label(RichText::new(count).small().weak());

        let step = ROW + ui.spacing().item_spacing.y;
        let mut area = ScrollArea::vertical().auto_shrink(false);
        if std::mem::take(&mut browser.reveal) {
            let above = browser.selected as f32 * step - ui.available_height() * 0.4;
            area = area.vertical_scroll_offset(above.max(0.0));
        }
        area.show_rows(ui, ROW, matches.len(), |ui, rows| {
            for row in rows {
                let Some(&index) = matches.get(row) else { continue };
                let chosen = row == browser.selected;
                let entry = &playlist.entries[index];
                let playing = index == playlist.current;
                if line(ui, entry, playing, chosen, &mut *extras.logos, extras.guide, extras.now, extras.offset)
                    .clicked()
                {
                    actions.push(Action::PlayEntry(index));
                }
            }
        });
    });
}

/// Zeichnet ein Logo mittig in `area`, ohne es zu verzerren.
pub fn logo(painter: &egui::Painter, area: Rect, texture: Option<&egui::TextureHandle>) {
    painter.rect_filled(area, 4.0, Color32::from_gray(38));
    if let Some(texture) = texture {
        let size = texture.resolution_vec2();
        let scale = ((area.width() - 6.0) / size.x).min((area.height() - 6.0) / size.y);
        let target = Rect::from_center_size(area.center(), size * scale);
        let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id(), target, whole, Color32::WHITE);
    }
}

/// Eine Zeile: Logo, Name und darunter die laufende Sendung, sonst die Gruppe.
#[allow(clippy::too_many_arguments)]
fn line(
    ui: &mut Ui,
    entry: &Entry,
    playing: bool,
    chosen: bool,
    logos: &mut Logos,
    guide: Option<&Guide>,
    now: i64,
    offset: i64,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if chosen || response.hovered() {
        let fill = Color32::from_white_alpha(if chosen { 34 } else { 16 });
        painter.rect_filled(rect, 6.0, fill);
    }
    let accent = Color32::from_rgb(255, 165, 60);
    if playing {
        let mark = Rect::from_min_size(rect.min + vec2(2.0, 8.0), vec2(3.0, ROW - 16.0));
        painter.rect_filled(mark, 1.5, accent);
    }
    let area = Rect::from_min_size(rect.min + vec2(10.0, (ROW - LOGO.y) * 0.5), LOGO);
    logo(&painter, area, logos.get(&entry.logo).as_ref());

    let left = area.max.x - rect.min.x + 10.0;
    let write = |text: &str, size: f32, color: Color32, y: f32| {
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
        let at = rect.min + vec2(left, y - galley.size().y * 0.5);
        painter.galley(at, galley, color);
    };
    let color = if playing { accent } else { Color32::WHITE };
    let gray = Color32::from_gray(160);
    let current = guide.and_then(|g| g.at(&entry.id, &entry.title, now).0);
    if let Some(programme) = current {
        write(&entry.title, 15.0, color, 14.0);
        let text = format!("{}  {}", guide::clock(programme.start, offset), programme.title);
        write(&text, 12.0, gray, 32.0);
        let track = Rect::from_min_max(
            rect.min + vec2(left, ROW - 8.0),
            egui::pos2(rect.max.x - 10.0, rect.min.y + ROW - 6.0),
        );
        painter.rect_filled(track, 1.0, Color32::from_white_alpha(30));
        let mut done = track;
        done.set_width(track.width() * programme.progress(now));
        painter.rect_filled(done, 1.0, accent);
    } else if entry.group.is_empty() {
        write(&entry.title, 15.0, color, ROW * 0.5);
    } else {
        write(&entry.title, 15.0, color, 17.0);
        write(&entry.group, 11.0, gray, 35.0);
    }
    response
}

/// Kleines Fenster zum Eingeben einer Adresse.
pub fn address(ui: &mut Ui, t: &Texts, text: &mut String, focus: &mut bool, actions: &mut Vec<Action>) {
    egui::Window::new(t.address_title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            let field = TextEdit::singleline(text).hint_text("http://…").desired_width(460.0);
            let field = ui.add(field);
            if std::mem::take(focus) {
                field.request_focus();
            }
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if ui.button(t.open_now).clicked() || entered {
                    actions.push(Action::SubmitAddress);
                }
                if ui.button(t.cancel).clicked() {
                    actions.push(Action::CloseAddress);
                }
            });
        });
}
