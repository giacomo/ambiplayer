//! Eigene Monitor-Anordnung (unabhängig von den Windows-Einstellungen) und gespeicherte Werte.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::ambient::Rect;
use crate::i18n::Language;

/// Einheiten je Millimeter für die echte Größe (rund 150 je Zoll).
const UNITS_PER_MM: f32 = 6.0;

/// So meldet Windows einen Bildschirm.
pub struct Found {
    pub name: String,
    pub id: String,
    pub real: Rect,
    /// Sichtbare Fläche in Millimetern, falls der Bildschirm sie angibt.
    pub size_mm: Option<(f32, f32)>,
}

/// Ein angeschlossener Bildschirm.
#[derive(Clone, Debug)]
pub struct Monitor {
    /// Hardware-Kennung, bleibt auch nach einem Neustart gleich.
    pub id: String,
    pub number: u32,
    /// Lage laut Windows: dort wird das Fenster geöffnet.
    pub real: Rect,
    /// Lage laut eigener Anordnung: danach richtet sich das Licht.
    pub placed: Rect,
    /// Wie `placed`, aber in echter Größe. Nur für das verteilte Bild, damit es bei
    /// unterschiedlichen Pixeldichten zusammenpasst.
    pub physical: Rect,
}

/// Was die Bildschirme ohne Film im Vollbild zeigen.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Others {
    #[default]
    Ambilight,
    Black,
    /// Unverändert lassen.
    Off,
}

impl Others {
    pub const ALL: [Others; 3] = [Others::Ambilight, Others::Black, Others::Off];

    fn code(self) -> &'static str {
        match self {
            Others::Ambilight => "ambilight",
            Others::Black => "black",
            Others::Off => "off",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.code() == code)
    }

    pub fn next(self) -> Self {
        match self {
            Others::Ambilight => Others::Black,
            Others::Black => Others::Off,
            Others::Off => Others::Ambilight,
        }
    }
}

/// Was nach dem Ende eines Stücks wiederholt wird.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Repeat {
    #[default]
    Off,
    /// Nach dem letzten Eintrag der Liste beginnt sie von vorne.
    All,
    One,
}

impl Repeat {
    const ALL: [Repeat; 3] = [Repeat::Off, Repeat::All, Repeat::One];

    fn code(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }

    /// Der nächste Stand der Taste. Ohne Liste gibt es nur an und aus.
    pub fn next(self, list: bool) -> Self {
        match self {
            Repeat::Off if list => Repeat::All,
            Repeat::Off => Repeat::One,
            Repeat::All if list => Repeat::One,
            Repeat::All | Repeat::One => Repeat::Off,
        }
    }
}

/// Von welcher Kante des Films ein Bildschirm sein Licht bekommt.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Side {
    /// So, wie er in der Anordnung steht.
    #[default]
    Auto,
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 5] = [Side::Auto, Side::Left, Side::Top, Side::Right, Side::Bottom];

    fn code(self) -> &'static str {
        match self {
            Side::Auto => "auto",
            Side::Left => "left",
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.code() == code)
    }

    /// Wo der Bildschirm für das Licht steht: bei einer festen Seite bündig neben `picture`.
    pub fn place(self, screen: Rect, picture: Rect) -> Rect {
        let x = picture.x + (picture.w - screen.w) * 0.5;
        let y = picture.y + (picture.h - screen.h) * 0.5;
        match self {
            Side::Auto => screen,
            Side::Left => Rect { x: picture.x - screen.w, y, ..screen },
            Side::Right => Rect { x: picture.x + picture.w, y, ..screen },
            Side::Top => Rect { x, y: picture.y - screen.h, ..screen },
            Side::Bottom => Rect { x, y: picture.y + picture.h, ..screen },
        }
    }
}

/// Eigene Lichteinstellung eines Bildschirms.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tuning {
    /// Anteil an der allgemeinen Helligkeit, 0 bis 2.
    pub strength: f32,
    pub from: Side,
}

impl Default for Tuning {
    fn default() -> Self {
        Self { strength: 1.0, from: Side::Auto }
    }
}

/// Wie ein über mehrere Bildschirme verteiltes Bild eingepasst wird.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Fit {
    /// Unverzerrt; `zoom` bestimmt die Größe.
    #[default]
    Keep,
    /// Das ganze Bild genau auf die Bildschirme gestreckt.
    Perfect,
    /// Wie `Perfect`, aber in der Mitte weniger gestreckt als außen.
    Panorama,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Keep, Fit::Perfect, Fit::Panorama];

    fn code(self) -> &'static str {
        match self {
            Fit::Keep => "keep",
            Fit::Perfect => "perfect",
            Fit::Panorama => "panorama",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.code() == code)
    }
}

pub struct Settings {
    pub language: Language,
    pub brightness: f32,
    pub reach: f32,
    pub others: Others,
    /// Film über mehrere Bildschirme verteilen.
    pub span_on: bool,
    /// Kennungen der Bildschirme, die neben dem Videobildschirm das Bild zeigen.
    pub span: BTreeSet<String>,
    /// Kennungen der Bildschirme, die im Fokus-Modus schwarz werden.
    pub focus: BTreeSet<String>,
    pub fit: Fit,
    /// Schwarze Balken im Film vor dem Verteilen abschneiden.
    pub crop_bars: bool,
    /// Licht in den schwarzen Balken des Videobildschirms.
    pub cinema: bool,
    /// Wie hell diese Balken sind, 0 bis 1; bei 1 so hell wie der anschließende Bildschirm.
    pub cinema_level: f32,
    /// Zuletzt geöffnete Adresse.
    pub address: String,
    /// Zuletzt gewählter Eintrag einer Liste.
    pub channel: String,
    /// 0 = ganzes Bild sichtbar, 1 = alle Bildschirme gefüllt.
    pub zoom: f32,
    /// Gespeicherte Positionen je Hardware-Kennung.
    pub positions: BTreeMap<String, (f32, f32)>,
    /// Abweichende Lichteinstellungen je Hardware-Kennung.
    pub tuning: BTreeMap<String, Tuning>,
    /// HTTP-Adressen, die eine HbbTV-Seite wie einen sicheren Kontext behandeln darf.
    pub secure: BTreeSet<String>,
    /// Eigenes Skript, das nach `hbbtv.js` in HbbTV-Seiten läuft; Pfad zur Datei.
    pub script: String,
    /// HbbTV-Seiten starten wie am Fernseher von selbst, ohne ihr Menü aufzuklappen.
    pub autostart: bool,
    pub repeat: Repeat,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            brightness: 0.9,
            reach: 0.65,
            others: Others::default(),
            span_on: false,
            span: BTreeSet::new(),
            focus: BTreeSet::new(),
            fit: Fit::default(),
            crop_bars: false,
            cinema: false,
            cinema_level: 0.5,
            address: String::new(),
            channel: String::new(),
            zoom: 1.0,
            autostart: true,
            repeat: Repeat::default(),
            positions: BTreeMap::new(),
            tuning: BTreeMap::new(),
            secure: BTreeSet::new(),
            script: String::new(),
        }
    }
}

fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("AMBIPLAYER_CONFIG") {
        return Some(path.into());
    }
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("AmbiPlayer").join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        config_path()
            .and_then(|p| {
                // Earlier versions used a German file name next to it.
                let old = p.with_file_name("einstellungen.txt");
                std::fs::read_to_string(&p).or_else(|_| std::fs::read_to_string(old)).ok()
            })
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = config_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, self.serialize()) {
            eprintln!("settings not saved: {e}");
        }
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let number = value.trim().parse::<f32>().ok().filter(|v| v.is_finite());
            match key {
                "language" => s.language = Language::from_code(value.trim()).unwrap_or_default(),
                // The German keys come from earlier versions.
                "brightness" | "helligkeit" => s.brightness = number.unwrap_or(s.brightness).clamp(0.0, 2.0),
                "reach" | "reichweite" => s.reach = number.unwrap_or(s.reach).clamp(0.15, 1.5),
                "others" => s.others = Others::from_code(value.trim()).unwrap_or_default(),
                // Earlier versions only knew on and off.
                "ambilight" if value.trim() == "0" => s.others = Others::Off,
                "span_on" => s.span_on = value.trim() == "1",
                "crop_bars" => s.crop_bars = value.trim() == "1",
                "cinema" => s.cinema = value.trim() == "1",
                "autostart" => s.autostart = value.trim() == "1",
                "repeat" => s.repeat = Repeat::from_code(value.trim()).unwrap_or_default(),
                "address" => s.address = value.trim().to_owned(),
                "script" => s.script = value.trim().to_owned(),
                "channel" => s.channel = value.to_owned(),
                "cinema_level" => s.cinema_level = number.unwrap_or(s.cinema_level).clamp(0.0, 1.0),
                "fit" => s.fit = Fit::from_code(value.trim()).unwrap_or_default(),
                // Written by the version that only had this one mode besides the default.
                "perfect" if value.trim() == "1" => s.fit = Fit::Perfect,
                "zoom" => s.zoom = number.unwrap_or(s.zoom).clamp(0.0, 1.0),
                "focus" => {
                    s.focus.insert(value.to_owned());
                }
                "span" => {
                    s.span.insert(value.to_owned());
                }
                "monitor" => {
                    let mut parts = value.split('\t');
                    let id = parts.next().unwrap_or_default();
                    let mut coord = || parts.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
                    if let (false, Some(x), Some(y)) = (id.is_empty(), coord(), coord()) {
                        s.positions.insert(id.to_owned(), (x, y));
                    }
                }
                "secure" => {
                    s.secure.insert(value.trim().to_owned());
                }
                "light" => {
                    let mut parts = value.split('\t');
                    let id = parts.next().unwrap_or_default();
                    let strength = parts.next().and_then(|v| v.parse::<f32>().ok());
                    let from = parts.next().and_then(|v| Side::from_code(v.trim()));
                    if let (false, Some(strength), Some(from)) = (id.is_empty(), strength, from)
                        && strength.is_finite()
                    {
                        s.set_tuning(id, Tuning { strength: strength.clamp(0.0, 2.0), from });
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "language={}\nbrightness={}\nreach={}\nothers={}\n",
            self.language.code(),
            self.brightness,
            self.reach,
            self.others.code()
        );
        out += &format!(
            "span_on={}\nfit={}\ncrop_bars={}\ncinema={}\ncinema_level={}\nzoom={}\n",
            self.span_on as u8,
            self.fit.code(),
            self.crop_bars as u8,
            self.cinema as u8,
            self.cinema_level,
            self.zoom
        );
        out += &format!("autostart={}\n", self.autostart as u8);
        out += &format!("repeat={}\n", self.repeat.code());
        let texts = [("address", &self.address), ("channel", &self.channel), ("script", &self.script)];
        for (key, value) in texts {
            if !value.is_empty() {
                out.push_str(&format!("{key}={value}\n"));
            }
        }
        for id in &self.span {
            out += &format!("span={id}\n");
        }
        for id in &self.focus {
            out += &format!("focus={id}\n");
        }
        for address in &self.secure {
            out += &format!("secure={address}\n");
        }
        for (id, (x, y)) in &self.positions {
            out += &format!("monitor={id}\t{x}\t{y}\n");
        }
        for (id, t) in &self.tuning {
            out += &format!("light={id}\t{}\t{}\n", t.strength, t.from.code());
        }
        out
    }

    /// Was der Fokus-Modus schwarz macht. Ohne eigene Auswahl alle außer dem Bildschirm mit
    /// dem Player, und nie alle zusammen.
    pub fn focus_screens(&self, monitors: &[Monitor], player: Option<&str>) -> BTreeSet<String> {
        let ids = || monitors.iter().map(|m| m.id.clone());
        let mut dark: BTreeSet<String> = ids().filter(|id| self.focus.contains(id)).collect();
        if dark.is_empty() {
            dark = ids().filter(|id| Some(id.as_str()) != player).collect();
        }
        if dark.len() == monitors.len()
            && let Some(player) = player
        {
            dark.remove(player);
        }
        dark
    }

    pub fn tuning(&self, id: &str) -> Tuning {
        self.tuning.get(id).copied().unwrap_or_default()
    }

    /// Die Voreinstellung wird nicht gespeichert.
    pub fn set_tuning(&mut self, id: &str, tuning: Tuning) {
        if tuning == Tuning::default() {
            self.tuning.remove(id);
        } else {
            self.tuning.insert(id.to_owned(), tuning);
        }
    }

    /// Baut aus den Windows-Angaben die Monitorliste.
    pub fn arrange(&self, mut found: Vec<Found>) -> Vec<Monitor> {
        // Nummeriert wie die Gerätenamen (\\.\DISPLAY7 nach \\.\DISPLAY6).
        found.sort_by_key(|f| {
            let digits: String = f.name.chars().filter(char::is_ascii_digit).collect();
            digits.parse::<u32>().unwrap_or(u32::MAX)
        });
        let mut monitors: Vec<Monitor> = found
            .iter()
            .zip(1..)
            .map(|(f, number)| {
                let (x, y) = self.positions.get(&f.id).copied().unwrap_or((f.real.x, f.real.y));
                let placed = Rect { x, y, ..f.real };
                Monitor { id: f.id.clone(), number, real: f.real, placed, physical: placed }
            })
            .collect();
        set_physical(&mut monitors, &found);
        monitors
    }
}

/// Überträgt die Anordnung in echte Größen. Jeder Bildschirm bleibt an derselben Seite des
/// Hauptbildschirms.
fn set_physical(monitors: &mut [Monitor], found: &[Found]) {
    if monitors.is_empty() {
        return;
    }
    // Der Hauptbildschirm (Windows: bei 0,0) ist der Bezugspunkt.
    let main = found.iter().position(|f| f.real.x == 0.0 && f.real.y == 0.0).unwrap_or(0);
    let size = |i: usize, per_pixel: f32| match found[i].size_mm {
        Some((w, h)) => (w * UNITS_PER_MM, h * UNITS_PER_MM),
        None => (found[i].real.w * per_pixel, found[i].real.h * per_pixel),
    };
    let (w, h) = size(main, 1.0);
    // Ohne Größenangabe wird dieselbe Pixeldichte wie beim Hauptbildschirm angenommen.
    let per_pixel = w / found[main].real.w;
    let anchor = monitors[main].placed;
    monitors[main].physical = Rect { x: 0.0, y: 0.0, w, h };

    let mut done = vec![monitors[main].physical];
    for i in (0..monitors.len()).filter(|&i| i != main) {
        let mut r = translate(monitors[i].placed, anchor, done[0], size(i, per_pixel));
        (r.x, r.y) = snap(r, &done, 0.0);
        monitors[i].physical = r;
        done.push(r);
    }
}

/// `old` lag relativ zu `old_anchor`; das neue Rechteck der Größe `size` liegt ebenso zu `anchor`.
fn translate(old: Rect, old_anchor: Rect, anchor: Rect, size: (f32, f32)) -> Rect {
    let axis = |o: f32, ow: f32, a: f32, aw: f32, n: f32, nw: f32, w: f32| {
        let k = nw / aw;
        if o >= a + aw - 1.0 {
            n + nw + (o - (a + aw)) * k
        } else if o + ow <= a + 1.0 {
            n - w - (a - (o + ow)) * k
        } else {
            n + nw * 0.5 + (o + ow * 0.5 - (a + aw * 0.5)) * k - w * 0.5
        }
    };
    Rect {
        x: axis(old.x, old.w, old_anchor.x, old_anchor.w, anchor.x, anchor.w, size.0),
        y: axis(old.y, old.h, old_anchor.y, old_anchor.h, anchor.y, anchor.h, size.1),
        w: size.0,
        h: size.1,
    }
}

/// Lässt `moved` an Kanten und Mitten der anderen einrasten und schiebt Überlappungen weg.
pub fn snap(moved: Rect, others: &[Rect], threshold: f32) -> (f32, f32) {
    let nearest = |value: f32, candidates: &mut dyn Iterator<Item = f32>| {
        candidates
            .filter(|c| (c - value).abs() <= threshold)
            .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
            .unwrap_or(value)
    };
    let mut r = moved;
    r.x = nearest(
        moved.x,
        &mut others.iter().flat_map(|o| {
            [o.x - moved.w, o.x + o.w, o.x, o.x + o.w - moved.w, o.x + (o.w - moved.w) * 0.5]
        }),
    );
    r.y = nearest(
        moved.y,
        &mut others.iter().flat_map(|o| {
            [o.y - moved.h, o.y + o.h, o.y, o.y + o.h - moved.h, o.y + (o.h - moved.h) * 0.5]
        }),
    );

    let overlaps = |a: Rect, b: Rect| {
        a.x < b.x + b.w - 1.0
            && b.x < a.x + a.w - 1.0
            && a.y < b.y + b.h - 1.0
            && b.y < a.y + a.h - 1.0
    };
    for _ in 0..=others.len() * 2 {
        let Some(o) = others.iter().find(|o| overlaps(r, **o)) else { break };
        let shifts = [
            (o.x - r.w - r.x, 0.0),
            (o.x + o.w - r.x, 0.0),
            (0.0, o.y - r.h - r.y),
            (0.0, o.y + o.h - r.y),
        ];
        let (dx, dy) = shifts
            .into_iter()
            .min_by(|a, b| (a.0.abs() + a.1.abs()).total_cmp(&(b.0.abs() + b.1.abs())))
            .unwrap();
        r.x += dx;
        r.y += dy;
    }
    (r.x, r.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect { x: 0.0, y: 0.0, w: 3840.0, h: 2160.0 };

    #[test]
    fn dropped_below_main_snaps_to_edge_and_center() {
        let small = Rect { x: 1250.0, y: 2230.0, w: 1280.0, h: 400.0 };
        assert_eq!(snap(small, &[MAIN], 150.0), (1280.0, 2160.0));
    }

    #[test]
    fn overlap_is_pushed_out() {
        let small = Rect { x: 500.0, y: 1900.0, w: 1280.0, h: 400.0 };
        assert_eq!(snap(small, &[MAIN], 50.0), (500.0, 2160.0));
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut s = Settings {
            language: Language::German,
            brightness: 1.25,
            others: Others::Black,
            span_on: true,
            fit: Fit::Panorama,
            crop_bars: true,
            cinema: true,
            cinema_level: 0.25,
            zoom: 0.5,
            autostart: false,
            repeat: Repeat::All,
            address: "http://host/list.m3u?a=1&b=2".into(),
            channel: "Das Erste HD".into(),
            ..Settings::default()
        };
        s.span.insert(r"\\?\DISPLAY#XYZ#2".into());
        s.positions.insert(r"\\?\DISPLAY#ABC#1&2".into(), (-1280.0, 2160.0));
        let back = Settings::parse(&s.serialize());
        assert_eq!((back.brightness, back.others), (1.25, Others::Black));
        assert_eq!(back.positions, s.positions);
        assert_eq!((back.span_on, back.zoom, back.span), (true, 0.5, s.span));
        assert_eq!((back.fit, back.crop_bars, back.cinema), (Fit::Panorama, true, true));
        assert_eq!(back.cinema_level, 0.25);
        assert!(!back.autostart && Settings::parse("").autostart);
        assert_eq!(back.repeat, Repeat::All);
        assert_eq!((back.address, back.channel), (s.address, s.channel));
        assert_eq!(back.language, Language::German);
    }

    #[test]
    fn the_repeat_button_knows_whether_there_is_a_list() {
        use Repeat::{All, Off, One};
        assert_eq!([Off, All, One].map(|r| r.next(true)), [All, One, Off]);
        assert_eq!([Off, All, One].map(|r| r.next(false)), [One, Off, Off]);
    }

    #[test]
    fn light_per_screen_is_saved_and_the_default_is_not() {
        let mut s = Settings::default();
        let id = r"\\?\DISPLAY#ABC#1&2";
        s.set_tuning(id, Tuning { strength: 0.4, from: Side::Bottom });
        s.set_tuning("other", Tuning::default());
        let back = Settings::parse(&s.serialize());
        assert_eq!(back.tuning(id), Tuning { strength: 0.4, from: Side::Bottom });
        assert_eq!(back.tuning.len(), 1);
        s.set_tuning(id, Tuning::default());
        assert!(!s.serialize().contains("light="));
    }

    #[test]
    fn a_fixed_side_puts_the_screen_next_to_the_picture() {
        let screen = Rect { x: 9000.0, y: 9000.0, w: 1280.0, h: 400.0 };
        assert_eq!(Side::Auto.place(screen, MAIN), screen);
        let below = Side::Bottom.place(screen, MAIN);
        assert_eq!((below.x, below.y), (1280.0, 2160.0));
        let left = Side::Left.place(screen, MAIN);
        assert_eq!((left.x, left.y), (-1280.0, 880.0));
        assert_eq!(MAIN.sides_towards(left), [true, false, false, false]);
    }

    #[test]
    fn focus_darkens_the_chosen_screens_but_never_all_of_them() {
        let mut s = Settings::default();
        let monitors = s.arrange(desk());
        let dark = |s: &Settings| {
            s.focus_screens(&monitors, Some("main")).into_iter().collect::<Vec<_>>()
        };
        assert_eq!(dark(&s), ["laptop", "strip"]);
        s.focus.insert("strip".into());
        s.focus.insert("gone".into());
        assert_eq!(dark(&s), ["strip"]);
        assert_eq!(Settings::parse(&s.serialize()).focus, s.focus);
        s.focus.extend(["main".into(), "laptop".into()]);
        assert_eq!(dark(&s), ["laptop", "strip"]);
    }

    #[test]
    fn file_from_an_earlier_version_is_still_read() {
        let s = Settings::parse("helligkeit=1.5\nreichweite=0.4\nmonitor=a\t10\t20\n");
        assert_eq!((s.brightness, s.reach, s.language), (1.5, 0.4, Language::English));
        assert_eq!(s.positions["a"], (10.0, 20.0));
    }

    #[test]
    fn ambilight_switched_off_earlier_stays_off() {
        assert_eq!(Settings::parse("ambilight=0\n").others, Others::Off);
        assert_eq!(Settings::parse("ambilight=1\n").others, Others::Ambilight);
    }

    fn found(name: &str, id: &str, real: Rect, size_mm: Option<(f32, f32)>) -> Found {
        Found { name: format!(r"\\.\{name}"), id: id.into(), real, size_mm }
    }

    /// 4K-Monitor, Laptop rechts daneben und eine Leiste ohne Größenangabe.
    fn desk() -> Vec<Found> {
        let laptop = Rect { x: 3840.0, y: 0.0, w: 3200.0, h: 2000.0 };
        let strip = Rect { x: -1280.0, y: 1598.0, w: 1280.0, h: 400.0 };
        vec![
            found("DISPLAY7", "strip", strip, None),
            found("DISPLAY5", "main", MAIN, Some((621.0, 343.0))),
            found("DISPLAY1", "laptop", laptop, Some((344.0, 215.0))),
        ]
    }

    #[test]
    fn saved_position_wins_over_windows() {
        let mut s = Settings::default();
        s.positions.insert("strip".into(), (1280.0, 2160.0));
        let list = s.arrange(desk());
        assert_eq!((list[2].number, list[2].placed.x, list[2].placed.y), (3, 1280.0, 2160.0));
        assert_eq!(list[2].real.x, -1280.0);
        // Die bisherige Anordnung bleibt in Pixeln.
        assert_eq!(list[0].placed.w, 3200.0);
        // In echter Größe liegt die Leiste weiterhin mittig unter dem Hauptbildschirm.
        let (main, strip) = (list[1].physical, list[2].physical);
        assert!((strip.y - (main.y + main.h)).abs() < 1.0);
        assert!(((strip.x + strip.w / 2.0) - (main.x + main.w / 2.0)).abs() < 2.0);
    }

    #[test]
    fn physical_size_respects_pixel_density() {
        let list = Settings::default().arrange(desk());
        let (laptop, main) = (list[0].physical, list[1].physical);
        // Der Laptop ist gut halb so breit, trotz fast gleicher Pixelzahl.
        assert!((laptop.w / main.w - 344.0 / 621.0).abs() < 0.001);
        assert!((laptop.x - (main.x + main.w)).abs() < 1.0);
    }
}
