//! Lichtquelle für das Ambilight: ein stark verkleinertes, zeitlich geglättetes
//! Abbild des Videos ohne schwarze Balken, plus die Geometrie auf dem Desktop.

use crate::vlc::Frame;

const LIGHT_W: usize = 32;
const LIGHT_H: usize = 18;
/// Auflösung des Lichtfelds je Nebenbildschirm.
pub const FIELD_W: usize = 40;
pub const FIELD_H: usize = 24;
/// So viele Zellen vom Bildrand aus leuchten.
const RING: usize = 4;

const BAR_THRESHOLD: u32 = 22;

/// Rechteck in Desktop-Pixeln.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Größtes Rechteck mit dem Seitenverhältnis `aspect`, zentriert in `self`.
    pub fn fit(self, aspect: f32) -> Rect {
        let (w, h) = if self.w / self.h > aspect {
            (self.h * aspect, self.h)
        } else {
            (self.w, self.w / aspect)
        };
        Rect { x: self.x + (self.w - w) * 0.5, y: self.y + (self.h - h) * 0.5, w, h }
    }

    /// Kleinstes Rechteck mit dem Seitenverhältnis `aspect`, das `self` ganz bedeckt.
    pub fn cover(self, aspect: f32) -> Rect {
        let (w, h) = if self.w / self.h > aspect {
            (self.w, self.w / aspect)
        } else {
            (self.h * aspect, self.h)
        };
        Rect { x: self.x + (self.w - w) * 0.5, y: self.y + (self.h - h) * 0.5, w, h }
    }

    pub fn union(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        let right = (self.x + self.w).max(o.x + o.w);
        let bottom = (self.y + self.h).max(o.y + o.h);
        Rect { x, y, w: right - x, h: bottom - y }
    }

    pub fn intersect(self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let right = (self.x + self.w).min(o.x + o.w);
        let bottom = (self.y + self.h).min(o.y + o.h);
        Rect { x, y, w: (right - x).max(1.0), h: (bottom - y).max(1.0) }
    }

    /// Lage von `self` innerhalb von `outer`, als Anteile 0..1.
    pub fn relative_to(self, outer: Rect) -> Rect {
        Rect {
            x: (self.x - outer.x) / outer.w,
            y: (self.y - outer.y) / outer.h,
            w: self.w / outer.w,
            h: self.h / outer.h,
        }
    }

    /// Kleinster Abstand zweier Rechtecke (0, wenn sie sich berühren).
    pub fn distance(self, other: Rect) -> f32 {
        let dx = (other.x - (self.x + self.w)).max(self.x - (other.x + other.w)).max(0.0);
        let dy = (other.y - (self.y + self.h)).max(self.y - (other.y + other.h)).max(0.0);
        dx.hypot(dy)
    }
}

/// Lage eines Bilds, das über mehrere Bildschirme verteilt wird; `area` umschließt diese.
/// `zoom` 0 zeigt das ganze Bild, 1 füllt die Fläche. Senkrecht richtet sich die Mitte
/// möglichst nach dem Videobildschirm, damit dort die Bildmitte liegt.
pub fn span_picture(area: Rect, video: Rect, aspect: f32, zoom: f32) -> Rect {
    let (fit, cover) = (area.fit(aspect), area.cover(aspect));
    let w = fit.w + (cover.w - fit.w) * zoom.clamp(0.0, 1.0);
    let h = w / aspect;
    let y = if h >= area.h {
        (video.y + video.h * 0.5 - h * 0.5).clamp(area.y + area.h - h, area.y)
    } else {
        area.y + (area.h - h) * 0.5
    };
    Rect { x: area.x + (area.w - w) * 0.5, y, w, h }
}

/// „Perfekt einpassen“: das ganze Bild genau auf die Bildschirme, notfalls verzerrt.
/// Liefert die Lage des Bilds aus Sicht von `screen`: waagrecht teilen sich alle Bildschirme
/// das Bild, senkrecht nur die übereinander stehenden. So fehlt nichts, auch wenn sie
/// verschieden hoch sind.
pub fn perfect_picture(screens: &[Rect], screen: Rect) -> Rect {
    let area = screens.iter().fold(screen, |a, &r| a.union(r));
    let column = screens
        .iter()
        .filter(|r| {
            let shared = (r.x + r.w).min(screen.x + screen.w) - r.x.max(screen.x);
            shared > r.w.min(screen.w) * 0.25
        })
        .fold(screen, |a, &r| a.union(r));
    Rect { x: area.x, w: area.w, y: column.y, h: column.h }
}

/// Panorama: wie „perfekt einpassen“, aber die Mitte wird weniger gestreckt als die Ränder.
/// `left` und `right` sind die Abstände von der Bildmitte zu den Außenkanten der Bildschirme,
/// `natural` die halbe Bildbreite ohne Verzerrung. Liefert je Seite, wie viel schneller das
/// Bild in der Mitte durchlaufen wird als im Schnitt (siehe `fs_wall`). Zwischen 0 und 2
/// läuft es stetig von der Mitte zum Rand, und in der Mitte passen beide Seiten zusammen.
pub fn panorama_warp(left: f32, right: f32, natural: f32) -> (f32, f32) {
    let stretch = (left.max(right) / natural / 1.5).max(1.0);
    (left / natural / stretch, right / natural / stretch)
}

/// Ausschnitt ohne schwarze Balken, als Anteile 0..1.
#[derive(Clone, Copy)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Crop { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 }
    }
}

impl Crop {
    pub fn apply(self, r: Rect) -> Rect {
        Rect {
            x: r.x + r.w * self.left,
            y: r.y + r.h * self.top,
            w: r.w * (self.right - self.left),
            h: r.h * (self.bottom - self.top),
        }
    }
}

#[derive(Default)]
struct Bar {
    size: f32,
    least: f32,
    seen: u32,
}

impl Bar {
    fn observe(&mut self, found: f32, hold: u32) {
        const SAME: f32 = 0.006;
        if found < self.size - SAME {
            (self.size, self.seen) = (found, 0);
        } else if found > self.size + SAME {
            self.least = if self.seen == 0 { found } else { self.least.min(found) };
            self.seen += 1;
            if self.seen >= hold {
                (self.size, self.seen) = (self.least, 0);
            }
        } else {
            self.seen = 0;
        }
    }
}

/// Balken, die sich vom Bild selbst abschneiden lassen. Anders als beim Licht darf das nicht
/// bei jeder dunklen Szene springen: Taucht Inhalt in den Balken auf, wird er sofort gezeigt,
/// mehr abgeschnitten erst, wenn die Balken lange genug da sind.
#[derive(Default)]
pub struct SteadyCrop {
    frames: u32,
    vertical: Bar,
    horizontal: Bar,
}

impl SteadyCrop {
    fn observe(&mut self, found: Crop) {
        self.frames = self.frames.saturating_add(1);
        // Am Anfang eines Films gleich nach gut zwei Sekunden, später erst nach zehn.
        let hold = if self.frames <= 240 { 48 } else { 240 };
        self.vertical.observe(found.top, hold);
        self.horizontal.observe(found.left, hold);
    }

    pub fn crop(&self) -> Crop {
        // An der Kante blutet Farbe ins Schwarz, deshalb einen Hauch mehr abschneiden.
        let trim = |size: f32| if size > 0.0 { size + 0.004 } else { 0.0 };
        let (s, v) = (trim(self.horizontal.size), trim(self.vertical.size));
        Crop { left: s, top: v, right: 1.0 - s, bottom: 1.0 - v }
    }
}

pub struct LightMap {
    colors: Vec<[f32; 3]>,
    target: Vec<[f32; 3]>,
    pub crop: Crop,
    pub bars: SteadyCrop,
}

impl Default for LightMap {
    fn default() -> Self {
        Self {
            colors: vec![[0.0; 3]; LIGHT_W * LIGHT_H],
            target: vec![[0.0; 3]; LIGHT_W * LIGHT_H],
            crop: Crop::default(),
            bars: SteadyCrop::default(),
        }
    }
}

fn pixel(frame: &Frame, x: usize, y: usize) -> [u8; 3] {
    let i = y * frame.pitch as usize + x * 4;
    let p = &frame.data()[i..i + 3];
    [p[2], p[1], p[0]]
}

/// Anzahl dunkler Zeilen bzw. Spalten von einer Kante aus (höchstens ein Viertel).
fn bar_size(len: usize, is_dark: impl Fn(usize) -> bool) -> usize {
    let limit = len / 4;
    (0..limit).find(|&i| !is_dark(i)).unwrap_or(limit)
}

fn detect_crop(frame: &Frame) -> Option<Crop> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let dark = |x: usize, y: usize| pixel(frame, x, y).iter().all(|&c| (c as u32) < BAR_THRESHOLD);
    // Nur die äußeren Fünftel prüfen: mittig im Balken stehen oft Untertitel.
    let dark_row = |y: usize| {
        (0..24).all(|i| {
            let x = (i * 2 + 1) * w / 240;
            dark(x, y) && dark(w - 1 - x, y)
        })
    };
    let dark_col = |x: usize| (0..32).all(|i| dark(x, (i * 2 + 1) * h / 64));

    let top = bar_size(h, dark_row);
    let bottom = bar_size(h, |i| dark_row(h - 1 - i));
    let left = bar_size(w, dark_col);
    let right = bar_size(w, |i| dark_col(w - 1 - i));

    // Ein fast komplett schwarzes Bild (Überblendung) sagt nichts über die Balken aus.
    if (top == h / 4 && bottom == h / 4) || (left == w / 4 && right == w / 4) {
        return None;
    }
    // Balken sind symmetrisch; dunkle Bildinhalte auf nur einer Seite zählen nicht.
    let v = top.min(bottom) as f32 / h as f32;
    let s = left.min(right) as f32 / w as f32;
    Some(Crop { left: s, top: v, right: 1.0 - s, bottom: 1.0 - v })
}

impl LightMap {
    pub fn analyze(&mut self, frame: &Frame) {
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w < 8 || h < 8 {
            return;
        }
        if let Some(found) = detect_crop(frame) {
            self.crop = found;
            self.bars.observe(found);
        }
        let c = self.crop;
        let (x0, y0) = (c.left * w as f32, c.top * h as f32);
        let cell_w = (c.right - c.left) * w as f32 / LIGHT_W as f32;
        let cell_h = (c.bottom - c.top) * h as f32 / LIGHT_H as f32;

        const TAPS: usize = 8;
        for (i, out) in self.target.iter_mut().enumerate() {
            let (cx, cy) = ((i % LIGHT_W) as f32, (i / LIGHT_W) as f32);
            let mut sum = [0u32; 3];
            for ty in 0..TAPS {
                let y = (y0 + (cy + (ty as f32 + 0.5) / TAPS as f32) * cell_h) as usize;
                for tx in 0..TAPS {
                    let x = (x0 + (cx + (tx as f32 + 0.5) / TAPS as f32) * cell_w) as usize;
                    let p = pixel(frame, x.min(w - 1), y.min(h - 1));
                    for k in 0..3 {
                        sum[k] += p[k] as u32;
                    }
                }
            }
            *out = sum.map(|s| s as f32 / (TAPS * TAPS) as f32 / 255.0);
        }
    }

    /// Nähert die angezeigten Farben weich dem letzten Bild an.
    /// Liefert `true`, solange sich noch sichtbar etwas ändert.
    pub fn smooth(&mut self, dt: f32) -> bool {
        let k = 1.0 - (-dt / 0.11).exp();
        let mut moving = false;
        for (cur, tgt) in self.colors.iter_mut().zip(&self.target) {
            for i in 0..3 {
                let diff = tgt[i] - cur[i];
                moving |= diff.abs() > 1.0 / 255.0;
                cur[i] += diff * k;
            }
        }
        moving
    }

    fn color_at(&self, u: f32, v: f32) -> [f32; 3] {
        let x = ((u * LIGHT_W as f32) as usize).min(LIGHT_W - 1);
        let y = ((v * LIGHT_H as f32) as usize).min(LIGHT_H - 1);
        self.colors[y * LIGHT_W + x]
    }

    /// Licht, das von den Bildrändern auf den Bildschirm `monitor` fällt (RGBA, FIELD_W x FIELD_H).
    /// `source` ist das leuchtende Bild; beide in Einheiten der Anordnung. `window` ist der
    /// Teil der Farbkarte (Anteile 0..1), der in `source` zu sehen ist.
    pub fn field(&self, source: Rect, window: Rect, monitor: Rect) -> Vec<u8> {
        // Position, Gewicht und Farbe jeder leuchtenden Randzelle.
        let lamps: Vec<(f32, f32, f32, [f32; 3])> = (0..LIGHT_W * LIGHT_H)
            .filter_map(|i| {
                let (x, y) = (i % LIGHT_W, i / LIGHT_W);
                let depth = x.min(y).min(LIGHT_W - 1 - x).min(LIGHT_H - 1 - y);
                (depth < RING).then(|| {
                    (
                        source.x + (x as f32 + 0.5) / LIGHT_W as f32 * source.w,
                        source.y + (y as f32 + 0.5) / LIGHT_H as f32 * source.h,
                        (-(depth as f32) / 1.5).exp(),
                        self.color_at(
                            window.x + (x as f32 + 0.5) / LIGHT_W as f32 * window.w,
                            window.y + (y as f32 + 0.5) / LIGHT_H as f32 * window.h,
                        ),
                    )
                })
            })
            .collect();

        let soft = 0.05 * source.w.max(source.h);
        let inv_soft2 = 1.0 / (soft * soft);
        let mut out = Vec::with_capacity(FIELD_W * FIELD_H * 4);
        for gy in 0..FIELD_H {
            let py = monitor.y + (gy as f32 + 0.5) / FIELD_H as f32 * monitor.h;
            for gx in 0..FIELD_W {
                let px = monitor.x + (gx as f32 + 0.5) / FIELD_W as f32 * monitor.w;
                let mut sum = [0.0f32; 3];
                let mut total = 0.0;
                for &(x, y, weight, color) in &lamps {
                    // Nahe Zellen dominieren; mit wachsendem Abstand mischen sich mehr dazu.
                    let near = 1.0 / (1.0 + ((px - x).powi(2) + (py - y).powi(2)) * inv_soft2);
                    let w = weight * near * near;
                    for k in 0..3 {
                        sum[k] += color[k] * w;
                    }
                    total += w;
                }
                let byte = |v: f32| (v / total * 255.0).round().clamp(0.0, 255.0) as u8;
                out.extend_from_slice(&[byte(sum[0]), byte(sum[1]), byte(sum[2]), 255]);
            }
        }
        out
    }

    /// Festes Muster zum Prüfen der Anordnung: links rot, rechts blau, oben grün, unten gelb.
    pub fn test_pattern() -> Self {
        let mut map = Self::default();
        for (i, color) in map.colors.iter_mut().enumerate() {
            let x = (i % LIGHT_W) as f32 / (LIGHT_W - 1) as f32 - 0.5;
            let y = (i / LIGHT_W) as f32 / (LIGHT_H - 1) as f32 - 0.5;
            *color = match (x.abs() > y.abs(), x < 0.0, y < 0.0) {
                (true, true, _) => [1.0, 0.05, 0.05],
                (true, false, _) => [0.05, 0.25, 1.0],
                (false, _, true) => [0.05, 1.0, 0.15],
                (false, _, false) => [1.0, 0.85, 0.05],
            };
        }
        map.target.clone_from(&map.colors);
        map
    }

    pub fn clear(&mut self) {
        self.target.fill([0.0; 3]);
        self.colors.fill([0.0; 3]);
        self.crop = Crop::default();
        self.bars = SteadyCrop::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_letterboxes_wide_video() {
        let r = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 }.fit(2.4);
        assert_eq!((r.x, r.w), (0.0, 1920.0));
        assert!((r.h - 800.0).abs() < 0.01 && (r.y - 140.0).abs() < 0.01);
    }

    #[test]
    fn subtitle_inside_black_bar_is_ignored() {
        // Kinoformat mit 40 Zeilen Balken oben und unten, unten mittig ein Untertitel.
        let frame = Frame::from_gray(384, 216, |x, y| {
            let subtitle = (184..196).contains(&y) && (100..284).contains(&x);
            if subtitle || (40..176).contains(&y) { 200 } else { 0 }
        });
        let crop = detect_crop(&frame).unwrap();
        assert!((crop.top - 40.0 / 216.0).abs() < 0.001);
        assert!((crop.bottom - 176.0 / 216.0).abs() < 0.001);
        assert_eq!((crop.left, crop.right), (0.0, 1.0));
    }

    #[test]
    fn spread_picture_covers_three_screens() {
        let video = Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
        let area = Rect { x: -1600.0, y: 0.0, w: 4800.0, h: 900.0 };
        let full = span_picture(area, video, 16.0 / 9.0, 1.0);
        assert_eq!((full.x, full.w), (-1600.0, 4800.0));
        // Oben und unten wird gleich viel abgeschnitten.
        assert!((full.y + full.h / 2.0 - 450.0).abs() < 0.01);
        let whole = span_picture(area, video, 16.0 / 9.0, 0.0);
        assert_eq!((whole.x, whole.w, whole.h), (0.0, 1600.0, 900.0));
    }

    #[test]
    fn perfect_fit_shows_the_whole_picture() {
        let main = Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
        let side = Rect { x: 1600.0, y: 200.0, w: 800.0, h: 500.0 };
        let below = Rect { x: 200.0, y: 900.0, w: 1200.0, h: 300.0 };
        let screens = [main, side, below];
        // Der niedrige Bildschirm daneben bekommt trotzdem die volle Bildhöhe.
        let p = perfect_picture(&screens, side);
        assert_eq!((p.x, p.w, p.y, p.h), (0.0, 2400.0, 200.0, 500.0));
        // Übereinander stehende teilen sich die Höhe.
        for screen in [main, below] {
            let p = perfect_picture(&screens, screen);
            assert_eq!((p.y, p.h), (0.0, 1200.0));
        }
    }

    #[test]
    fn panorama_stretches_the_middle_less() {
        // Drei Bildschirme: gut doppelt so breit wie das Bild. Die Mitte bleibt bei 1,4-fach.
        let (l, r) = panorama_warp(2100.0, 2100.0, 1000.0);
        assert_eq!((l, r), (1.5, 1.5));
        // Ungleiche Seiten: in der Mitte dieselbe Streckung, sonst gäbe es einen Knick.
        let (l, r) = panorama_warp(2400.0, 900.0, 900.0);
        assert!((2400.0 / l - 900.0 / r).abs() < 0.01);
        assert!(l < 2.0 && r > 0.0);
        // Passt das Bild ohnehin, wird nichts verzerrt.
        assert_eq!(panorama_warp(800.0, 800.0, 800.0), (1.0, 1.0));
    }

    #[test]
    fn bars_are_removed_late_and_restored_at_once() {
        let cinema = Crop { left: 0.0, top: 0.128, right: 1.0, bottom: 0.872 };
        let mut bars = SteadyCrop::default();
        let feed = |bars: &mut SteadyCrop, crop: Crop, n: u32| (0..n).for_each(|_| bars.observe(crop));
        feed(&mut bars, cinema, 47);
        assert_eq!(bars.crop().top, 0.0);
        feed(&mut bars, cinema, 1);
        assert!((bars.crop().top - 0.132).abs() < 0.0001);
        // Inhalt im Balken ist sofort wieder zu sehen.
        feed(&mut bars, Crop::default(), 1);
        assert_eq!(bars.crop().top, 0.0);
        // Später reicht eine kurze dunkle Szene nicht mehr zum Abschneiden.
        feed(&mut bars, Crop::default(), 300);
        feed(&mut bars, cinema, 100);
        assert_eq!(bars.crop().top, 0.0);
        feed(&mut bars, cinema, 140);
        assert!((bars.crop().top - 0.132).abs() < 0.0001);
    }

    #[test]
    fn distance_between_monitors() {
        let video = Rect { x: 0.0, y: 0.0, w: 2560.0, h: 1440.0 };
        let touching = Rect { x: 2560.0, y: 0.0, w: 1600.0, h: 1000.0 };
        let apart = Rect { x: -2000.0, y: 0.0, w: 1280.0, h: 720.0 };
        assert_eq!(video.distance(touching), 0.0);
        assert_eq!(video.distance(apart), 720.0);
    }
}
