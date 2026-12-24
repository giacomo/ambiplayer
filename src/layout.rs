//! Eigene Monitor-Anordnung (unabhängig von den Windows-Einstellungen) und gespeicherte Werte.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::ambient::Rect;
use crate::i18n::Language;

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
}

pub struct Settings {
    pub language: Language,
    pub brightness: f32,
    pub reach: f32,
    pub ambilight: bool,
    /// Gespeicherte Positionen je Hardware-Kennung.
    pub positions: BTreeMap<String, (f32, f32)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            brightness: 0.9,
            reach: 0.65,
            ambilight: true,
            positions: BTreeMap::new(),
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
                "ambilight" => s.ambilight = value.trim() != "0",
                "monitor" => {
                    let mut parts = value.split('\t');
                    let id = parts.next().unwrap_or_default();
                    let mut coord = || parts.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
                    if let (false, Some(x), Some(y)) = (id.is_empty(), coord(), coord()) {
                        s.positions.insert(id.to_owned(), (x, y));
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "language={}\nbrightness={}\nreach={}\nambilight={}\n",
            self.language.code(),
            self.brightness,
            self.reach,
            self.ambilight as u8
        );
        for (id, (x, y)) in &self.positions {
            out += &format!("monitor={id}\t{x}\t{y}\n");
        }
        out
    }

    /// Baut aus den Windows-Angaben (Gerätename, Kennung, Rechteck) die Monitorliste.
    pub fn arrange(&self, mut found: Vec<(String, String, Rect)>) -> Vec<Monitor> {
        // Nummeriert wie die Gerätenamen (\\.\DISPLAY7 nach \\.\DISPLAY6).
        let order = |name: &str| {
            let digits: String = name.chars().filter(char::is_ascii_digit).collect();
            digits.parse::<u32>().unwrap_or(u32::MAX)
        };
        found.sort_by_key(|(name, _, _)| order(name));
        found
            .into_iter()
            .zip(1..)
            .map(|((_, id, real), number)| {
                let (x, y) = self.positions.get(&id).copied().unwrap_or((real.x, real.y));
                Monitor { id, number, real, placed: Rect { x, y, ..real } }
            })
            .collect()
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
            ambilight: false,
            ..Settings::default()
        };
        s.positions.insert(r"\\?\DISPLAY#ABC#1&2".into(), (-1280.0, 2160.0));
        let back = Settings::parse(&s.serialize());
        assert_eq!((back.brightness, back.ambilight), (1.25, false));
        assert_eq!(back.positions, s.positions);
        assert_eq!(back.language, Language::German);
    }

    #[test]
    fn file_from_an_earlier_version_is_still_read() {
        let s = Settings::parse("helligkeit=1.5\nreichweite=0.4\nmonitor=a\t10\t20\n");
        assert_eq!((s.brightness, s.reach, s.language), (1.5, 0.4, Language::English));
        assert_eq!(s.positions["a"], (10.0, 20.0));
    }

    #[test]
    fn saved_position_wins_over_windows() {
        let mut s = Settings::default();
        s.positions.insert("b".into(), (1280.0, 2160.0));
        let list = s.arrange(vec![
            (r"\\.\DISPLAY7".into(), "b".into(), Rect { x: -1280.0, y: 1598.0, w: 1280.0, h: 400.0 }),
            (r"\\.\DISPLAY1".into(), "a".into(), MAIN),
        ]);
        assert_eq!((list[0].number, list[0].placed), (1, MAIN));
        assert_eq!((list[1].number, list[1].placed.x, list[1].placed.y), (2, 1280.0, 2160.0));
        assert_eq!(list[1].real.x, -1280.0);
    }
}
