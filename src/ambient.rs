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
/// So hell muss etwas in einem Balken sein, damit es als Inhalt zählt (Untertitel).
const BAR_CONTENT: u8 = 96;
/// So lange bleibt ein Balken nach dem letzten Inhalt dunkel, damit er und der Bildschirm
/// daneben zwischen zwei Untertiteln nicht aufflackern.
const BAR_QUIET: f32 = 3.0;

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

    /// Auf welcher Seite von `self` liegt `other`? Links, oben, rechts, unten; schräg
    /// versetzte Bildschirme zählen nirgends.
    pub fn sides_towards(self, other: Rect) -> [bool; 4] {
        let beside = other.y < self.y + self.h && other.y + other.h > self.y;
        let stacked = other.x < self.x + self.w && other.x + other.w > self.x;
        [
            beside && other.x + other.w <= self.x + self.w * 0.1,
            stacked && other.y + other.h <= self.y + self.h * 0.1,
            beside && other.x >= self.x + self.w * 0.9,
            stacked && other.y >= self.y + self.h * 0.9,
        ]
    }

    /// Auf welchen Seiten bleibt zwischen `picture` und dem Rand von `self` etwas Schwarzes?
    /// Links, oben, rechts, unten. Ein paar Zeilen Rand zählen nicht.
    pub fn bars_around(self, picture: Rect) -> [bool; 4] {
        let (x, y) = (self.w * 0.01, self.h * 0.01);
        [
            picture.x - self.x > x,
            picture.y - self.y > y,
            self.x + self.w - picture.x - picture.w > x,
            self.y + self.h - picture.y - picture.h > y,
        ]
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

/// Wie weit am Rand nach Balken oben und unten gesucht wird: je Seite ein Zehntel der
/// Bildbreite über `…_PART`. Für das Licht zählt nur der äußerste Rand, damit auch lange
/// Untertitel die Balken nicht verdecken. Zum Abschneiden (`SteadyCrop` beim verteilten
/// Film) wird breiter geprüft, damit solche Zeilen sichtbar bleiben.
const LIGHT_PART: usize = 480;
const CUT_PART: usize = 240;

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
    /// Fürs Licht wird kaum nachgeschnitten, beim Abschneiden etwas mehr.
    for_light: bool,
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

    fn light() -> Self {
        SteadyCrop { for_light: true, ..SteadyCrop::default() }
    }

    pub fn crop(&self) -> Crop {
        // An der Kante blutet Farbe ins Schwarz, deshalb beim Abschneiden einen Hauch mehr.
        // Das Licht soll dagegen genau an der Kante enden, sonst liegt es schon im Bild.
        // Ein, zwei dunkle Pixel am Rand sind kein Balken.
        let extra = if self.for_light { 0.0005 } else { 0.004 };
        let trim = |size: f32| if size > 0.005 { size + extra } else { 0.0 };
        let (s, v) = (trim(self.horizontal.size), trim(self.vertical.size));
        Crop { left: s, top: v, right: 1.0 - s, bottom: 1.0 - v }
    }
}

/// Dunkle Flächen in Senderlogos, die das Licht des Cinema Mode frei lässt (0 = nein, 255 = ja),
/// in halber Auflösung des Bilds. Die hellen Teile spart der Shader Pixel für Pixel selbst aus.
/// Ohne Balken leer.
#[derive(Default)]
pub struct Mask {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Sucht in den Balken große helle Formen und merkt sich, was sie einschließen, etwa das
/// Dreieck in einem Logo. Die Innenräume von Buchstaben bleiben dafür zu klein und bekommen Licht.
fn overlay_mask(frame: &Frame, crop: Crop) -> Mask {
    let (w, h) = (frame.width as usize / 2, frame.height as usize / 2);
    let (left, top) = ((crop.left * w as f32) as usize, (crop.top * h as f32) as usize);
    let right = ((crop.right * w as f32).ceil() as usize).min(w);
    let bottom = ((crop.bottom * h as f32).ceil() as usize).min(h);
    if left == 0 && top == 0 && right == w && bottom == h {
        return Mask::default();
    }
    let in_bar = |x: usize, y: usize| x < left || x >= right || y < top || y >= bottom;
    let bright: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            in_bar(x, y)
                && [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .iter()
                    .any(|&(dx, dy)| pixel(frame, x * 2 + dx, y * 2 + dy).iter().any(|&c| c > 40))
        })
        .collect();

    let mut data = vec![0u8; w * h];
    let mut seen = vec![false; w * h];
    let mut shape = Vec::new();
    for start in 0..w * h {
        if !bright[start] || seen[start] {
            continue;
        }
        shape.clear();
        shape.push(start);
        seen[start] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        let mut next = 0;
        while next < shape.len() {
            let (x, y) = (shape[next] % w, shape[next] / w);
            next += 1;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if bright[n] && !seen[n] {
                        seen[n] = true;
                        shape.push(n);
                    }
                }
            }
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        if bw.max(bh) * 14 < h || bw.min(bh) * 36 < h {
            continue;
        }
        // Von einem Rahmen um die Form aus fluten: Was nicht erreicht wird, ist eingeschlossen.
        // Zum Bild hin gilt die Form als geschlossen, sonst liefe ein Logo auf der Kante aus.
        let (gw, gh) = (bw + 2, bh + 2);
        let mut free = vec![true; gw * gh];
        shape.iter().for_each(|&i| free[(i / w + 1 - y0) * gw + (i % w + 1 - x0)] = false);
        let position = |c: usize| ((c % gw + x0).wrapping_sub(1), (c / gw + y0).wrapping_sub(1));
        let outside = |x: usize, y: usize| x >= w || y >= h;
        let passable = |c: usize| {
            let (x, y) = position(c);
            free[c] && (outside(x, y) || in_bar(x, y))
        };
        let mut reached = vec![false; gw * gh];
        let mut open: Vec<usize> = (0..gw * gh)
            .filter(|&c| c % gw == 0 || c % gw == gw - 1 || c / gw == 0 || c / gw == gh - 1)
            .filter(|&c| passable(c))
            .collect();
        open.iter().for_each(|&c| reached[c] = true);
        while let Some(c) = open.pop() {
            let beside = [
                (c % gw > 0).then(|| c - 1),
                (c % gw + 1 < gw).then(|| c + 1),
                (c >= gw).then(|| c - gw),
                (c + gw < gw * gh).then(|| c + gw),
            ];
            for n in beside.into_iter().flatten() {
                if !reached[n] && passable(n) {
                    reached[n] = true;
                    open.push(n);
                }
            }
        }
        for c in (0..gw * gh).filter(|&c| !reached[c] && passable(c)) {
            let (x, y) = position(c);
            // Einen Punkt in die Form hinein, damit an ihrem Innenrand nichts durchscheint.
            for (x, y) in [(x, y), (x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if x < w && y < h && in_bar(x, y) {
                    data[y * w + x] = 255;
                }
            }
        }
    }

    // Das Licht reicht ein paar Pixel ins Bild: dort gilt, was am Rand des Balkens gilt.
    for k in 0..2 {
        for y in 0..h {
            if left > 0 && left + k < w {
                data[y * w + left + k] = data[y * w + left - 1];
            }
            if right < w && right > k {
                data[y * w + right - 1 - k] = data[y * w + right];
            }
        }
        for x in 0..w {
            if top > 0 && top + k < h {
                data[(top + k) * w + x] = data[(top - 1) * w + x];
            }
            if bottom < h && bottom > k {
                data[(bottom - 1 - k) * w + x] = data[bottom * w + x];
            }
        }
    }
    Mask { data, width: w as u32, height: h as u32 }
}

pub struct LightMap {
    /// Aussparungen im Licht des Cinema Mode zum letzten Bild.
    pub mask: Mask,
    colors: Vec<[f32; 3]>,
    target: Vec<[f32; 3]>,
    pub crop: Crop,
    pub bars: SteadyCrop,
    /// Die Balken, wie sie der Cinema Mode beleuchtet: lassen sich von Untertiteln nicht stören.
    pub cinema_bars: SteadyCrop,
    /// Cinema Mode: Wie stark jeder Balken leuchtet (links, oben, rechts, unten).
    pub lit: [f32; 4],
    /// Auf welchen Seiten es in diesem Film schon Balken gab. Bleibt stehen, damit die
    /// anschließenden Bildschirme nicht bei jedem Untertitel die Helligkeit wechseln.
    pub barred: [bool; 4],
    content: [bool; 4],
    quiet: [f32; 4],
}

impl Default for LightMap {
    fn default() -> Self {
        Self {
            colors: vec![[0.0; 3]; LIGHT_W * LIGHT_H],
            target: vec![[0.0; 3]; LIGHT_W * LIGHT_H],
            crop: Crop::default(),
            mask: Mask::default(),
            bars: SteadyCrop::default(),
            cinema_bars: SteadyCrop::light(),
            lit: [1.0; 4],
            barred: [false; 4],
            content: [false; 4],
            quiet: [BAR_QUIET; 4],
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

fn detect_crop(frame: &Frame, part: usize) -> Option<Crop> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let dark = |x: usize, y: usize| pixel(frame, x, y).iter().all(|&c| (c as u32) < BAR_THRESHOLD);
    // Zuerst seitlich (4:3): Fürs Licht zählt nur die mittlere Höhe, in den Ecken stehen
    // Senderlogos und Titel.
    let dark_col = |x: usize| {
        (0..32).all(|i| {
            let y = match part {
                LIGHT_PART => h / 4 + (i * 2 + 1) * h / 128,
                _ => (i * 2 + 1) * h / 64,
            };
            dark(x, y)
        })
    };
    let left = bar_size(w, dark_col);
    let right = bar_size(w, |i| dark_col(w - 1 - i));

    // Zeilen werden nur zwischen den seitlichen Balken geprüft, sonst gälte bei 4:3 das
    // Schwarz daneben als Balken oben und unten.
    let side = Some(left.min(right)).filter(|&s| s < w / 4).unwrap_or(0);
    let inner = w - 2 * side;
    // Nur außen prüfen: mittig im Balken stehen oft Untertitel.
    let dark_row = |y: usize| {
        (0..24).all(|i| {
            let x = (i * 2 + 1) * inner / part;
            dark(side + x, y) && dark(w - 1 - side - x, y)
        })
    };
    let mut top = bar_size(h, dark_row);
    let mut bottom = bar_size(h, |i| dark_row(h - 1 - i));

    // Sender blenden Logos und Titel in die Balken oben und unten ein, oft in beide zugleich.
    // Fürs Licht zählt deshalb auch eine Zeile, die zu drei Vierteln schwarz ist. Ist die
    // Gegenseite schon größer, reicht sogar die Hälfte bis dorthin (langer Titel). Nur fürs Licht:
    // Beim Abschneiden gingen sonst die Einblendungen halb verloren.
    if part == LIGHT_PART {
        let black =
            |y: usize| (0..64).filter(|i| dark(side + (i * 2 + 1) * inner / 128, y)).count();
        let soft = |least: usize| {
            (bar_size(h, |i| black(i) >= least), bar_size(h, |i| black(h - 1 - i) >= least))
        };
        let (most_top, most_bottom) = soft(48);
        (top, bottom) = (top.max(most_top), bottom.max(most_bottom));
        let (half_top, half_bottom) = soft(32);
        (top, bottom) = (top.max(half_top.min(bottom)), bottom.max(half_bottom.min(top)));
    }

    // Ein fast komplett schwarzes Bild (Überblendung) sagt nichts über die Balken aus.
    if (top == h / 4 && bottom == h / 4) || (left == w / 4 && right == w / 4) {
        return None;
    }
    // Balken sind symmetrisch; dunkle Bildinhalte auf nur einer Seite zählen nicht.
    let v = top.min(bottom) as f32 / h as f32;
    let s = left.min(right) as f32 / w as f32;
    Some(Crop { left: s, top: v, right: 1.0 - s, bottom: 1.0 - v })
}

/// Ist in den Balken etwas zu sehen (links, oben, rechts, unten)?
fn bar_content(frame: &Frame, crop: Crop) -> [bool; 4] {
    let (w, h) = (frame.width as usize, frame.height as usize);
    // Ganz innen liegt durch das Nachschneiden schon etwas Bild, das zählt nicht.
    let bar = |size: f32, len: usize| ((size - 0.01).max(0.0) * len as f32) as usize;
    let visible = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        ys.step_by(2)
            .flat_map(|y| xs.clone().step_by(2).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(frame, x, y).iter().any(|&c| c > BAR_CONTENT))
            // Ein paar helle Punkte sind nur Bildrauschen.
            .nth(5)
            .is_some()
    };
    let (left, top) = (bar(crop.left, w), bar(crop.top, h));
    let (right, bottom) = (bar(1.0 - crop.right, w), bar(1.0 - crop.bottom, h));
    // Seitlich zählt nur die Mitte, in den Ecken stehen Senderlogos.
    let ys = h / 4..h - h / 4;
    [
        visible(0..left, ys.clone()),
        centered_text(frame, 0..top),
        visible(w - right..w, ys),
        centered_text(frame, h - bottom..h),
    ]
}

/// Steht in den Zeilen `ys` etwas mittig, also wie ein Untertitel? Logos und Titel, die
/// Sender links oder rechts einblenden, zählen nicht.
fn centered_text(frame: &Frame, ys: std::ops::Range<usize>) -> bool {
    let w = frame.width as usize;
    let lit = |x: usize| {
        ys.clone()
            .step_by(2)
            .filter(|&y| pixel(frame, x, y).iter().any(|&c| c > BAR_CONTENT))
            .count()
    };
    // Zusammenhängendes wird als Ganzes beurteilt; erst eine breite Lücke trennt.
    let counts = |(first, last, points): (usize, usize, usize)| {
        points > 5 && ((first + last) / 2).abs_diff(w / 2) < w / 10
    };
    let mut block: Option<(usize, usize, usize)> = None;
    for x in (0..w).step_by(2) {
        let points = lit(x);
        if points == 0 {
            continue;
        }
        block = Some(match block {
            Some((first, last, sum)) if x - last <= w / 12 => (first, x, sum + points),
            other => {
                if other.is_some_and(counts) {
                    return true;
                }
                (x, x, points)
            }
        });
    }
    block.is_some_and(counts)
}

impl LightMap {
    pub fn analyze(&mut self, frame: &Frame) {
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w < 8 || h < 8 {
            return;
        }
        if let Some(found) = detect_crop(frame, CUT_PART) {
            self.bars.observe(found);
        }
        if let Some(found) = detect_crop(frame, LIGHT_PART) {
            self.crop = found;
            self.cinema_bars.observe(found);
        }
        self.content = bar_content(frame, self.cinema_bars.crop());
        self.mask = overlay_mask(frame, self.cinema_bars.crop());
        self.sample(frame);
    }

    /// Ein selbst gezeichnetes Bild (Visualizer): ganz auswerten, ohne nach Balken zu suchen.
    pub fn analyze_full(&mut self, frame: &Frame) {
        self.crop = Crop::default();
        self.bars = SteadyCrop::default();
        self.cinema_bars = SteadyCrop::light();
        self.mask = Mask::default();
        self.content = [false; 4];
        self.sample(frame);
    }

    /// Verkleinert den Ausschnitt `crop` des Bilds zur Farbkarte.
    fn sample(&mut self, frame: &Frame) {
        let (w, h) = (frame.width as usize, frame.height as usize);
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
        for i in 0..4 {
            let quiet = if self.content[i] { 0.0 } else { (self.quiet[i] + dt).min(BAR_QUIET) };
            self.quiet[i] = quiet;
            let diff = if quiet < BAR_QUIET { 0.0 } else { 1.0 } - self.lit[i];
            // Schnell dunkel, sobald etwas erscheint, und gemächlich wieder hell.
            let time = if diff < 0.0 { 0.05 } else { 0.35 };
            self.lit[i] += diff * (1.0 - (-dt / time).exp());
            moving |= diff.abs() > 0.01 || (!self.content[i] && quiet < BAR_QUIET);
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
        self.cinema_bars = SteadyCrop::light();
        self.mask = Mask::default();
        self.lit = [1.0; 4];
        self.barred = [false; 4];
        self.content = [false; 4];
        self.quiet = [BAR_QUIET; 4];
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
        let crop = detect_crop(&frame, CUT_PART).unwrap();
        assert!((crop.top - 40.0 / 216.0).abs() < 0.001);
        assert!((crop.bottom - 176.0 / 216.0).abs() < 0.001);
        assert_eq!((crop.left, crop.right), (0.0, 1.0));

        // Eine lange Zeile über drei Viertel der Breite stört das Licht nicht, bleibt aber
        // beim Abschneiden sichtbar.
        let long = Frame::from_gray(384, 216, |x, y| {
            let subtitle = (184..196).contains(&y) && (48..336).contains(&x);
            if subtitle || (40..176).contains(&y) { 200 } else { 0 }
        });
        assert!((detect_crop(&long, LIGHT_PART).unwrap().top - 40.0 / 216.0).abs() < 0.001);
        // Dort reicht der Balken nur noch bis unter die Zeile.
        assert!((detect_crop(&long, CUT_PART).unwrap().top - 20.0 / 216.0).abs() < 0.001);
    }

    #[test]
    fn a_station_logo_in_a_bar_does_not_shrink_it() {
        // Oben links ragt ein Logo in den Balken, unten ist er sauber.
        let frame = Frame::from_gray(384, 216, |x, y| {
            let logo = (16..40).contains(&y) && (20..70).contains(&x);
            if logo || (30..186).contains(&y) { 200 } else { 0 }
        });
        let crop = detect_crop(&frame, LIGHT_PART).unwrap();
        assert!((crop.top - 30.0 / 216.0).abs() < 0.001);
        assert!((crop.bottom - 186.0 / 216.0).abs() < 0.001);
        // Beim Abschneiden bleibt das Logo ganz.
        assert!((detect_crop(&frame, CUT_PART).unwrap().top - 16.0 / 216.0).abs() < 0.001);
        // Und es schaltet den Balken nicht ab wie ein Untertitel.
        assert_eq!(bar_content(&frame, crop), [false; 4]);
    }

    #[test]
    fn logos_in_both_bars_do_not_shrink_them() {
        // Filmlogo oben links, Senderlogo unten rechts: keine Seite ist sauber.
        let frame = Frame::from_gray(384, 216, |x, y| {
            let film = (20..34).contains(&y) && (14..56).contains(&x);
            let station = (182..200).contains(&y) && (322..362).contains(&x);
            if film || station || (30..186).contains(&y) { 200 } else { 0 }
        });
        let crop = detect_crop(&frame, LIGHT_PART).unwrap();
        assert!((crop.top - 30.0 / 216.0).abs() < 0.001);
        assert!((crop.bottom - 186.0 / 216.0).abs() < 0.001);
        assert_eq!(bar_content(&frame, crop), [false; 4]);
    }

    #[test]
    fn logos_in_the_side_bars_do_not_shrink_them() {
        // Ein 4:3-Bild mit Logo links und Titel rechts, beide ragen ins Bild.
        let frame = Frame::from_gray(384, 216, |x, y| {
            let logo = (18..50).contains(&y) && (24..76).contains(&x);
            let title = (26..32).contains(&y) && (300..364).contains(&x);
            if logo || title || (48..336).contains(&x) { 200 } else { 0 }
        });
        let crop = detect_crop(&frame, LIGHT_PART).unwrap();
        assert!((crop.left - 48.0 / 384.0).abs() < 0.001);
        assert!((crop.right - 336.0 / 384.0).abs() < 0.001);
        assert_eq!((crop.top, crop.bottom), (0.0, 1.0));
        assert_eq!(bar_content(&frame, crop), [false; 4]);
    }

    #[test]
    fn a_long_title_beside_a_logo_leaves_the_bar_lit() {
        // Logo links, Songtitel rechts der Mitte: zusammen über die Hälfte der Breite.
        let frame = Frame::from_gray(384, 216, |x, y| {
            let logo = (14..28).contains(&y) && (20..90).contains(&x);
            let title = (16..24).contains(&y) && (180..360).contains(&x) && x % 4 < 2;
            if logo || title || (36..180).contains(&y) { 200 } else { 0 }
        });
        let crop = detect_crop(&frame, LIGHT_PART).unwrap();
        assert!((crop.top - 36.0 / 216.0).abs() < 0.001);
        assert_eq!(bar_content(&frame, crop), [false; 4]);
    }

    #[test]
    fn the_light_leaves_the_dark_parts_of_a_logo_free() {
        let frame = Frame::from_gray(384, 216, |x, y| {
            // Ein großes Logo mit dunklem Feld in der Mitte und ein kleiner Ring wie ein O.
            let logo = (4..36).contains(&y) && (20..80).contains(&x);
            let inside = (14..26).contains(&y) && (36..64).contains(&x);
            let ring = (10..20).contains(&y) && (200..210).contains(&x);
            let hollow = (12..18).contains(&y) && (202..208).contains(&x);
            if (40..176).contains(&y) || (logo && !inside) || (ring && !hollow) { 200 } else { 0 }
        });
        let crop = Crop { left: 0.0, top: 40.0 / 216.0, right: 1.0, bottom: 176.0 / 216.0 };
        let mask = overlay_mask(&frame, crop);
        let at = |x: usize, y: usize| mask.data[y / 2 * mask.width as usize + x / 2];
        assert_eq!(at(50, 20), 255, "dark field of the logo");
        assert_eq!(at(204, 14), 0, "inside of a letter");
        assert_eq!((at(120, 20), at(100, 100)), (0, 0), "empty bar and picture");
    }

    #[test]
    fn a_bar_with_a_subtitle_goes_dark_and_comes_back() {
        let crop = Crop { left: 0.0, top: 40.0 / 216.0 + 0.004, right: 1.0, bottom: 176.0 / 216.0 - 0.004 };
        let picture = |subtitle: bool| {
            Frame::from_gray(384, 216, move |x, y| {
                let text = subtitle && (184..196).contains(&y) && (100..284).contains(&x);
                if text || (40..176).contains(&y) { 200 } else { 0 }
            })
        };
        // Bild bis an den Balkenrand zählt nicht als Inhalt.
        assert_eq!(bar_content(&picture(false), crop), [false; 4]);
        assert_eq!(bar_content(&picture(true), crop), [false, false, false, true]);

        let mut map = LightMap { content: [false, false, false, true], ..LightMap::default() };
        let run = |map: &mut LightMap, seconds: f32| {
            (0..(seconds / 0.02) as u32).for_each(|_| {
                map.smooth(0.02);
            })
        };
        run(&mut map, 0.5);
        assert!(map.lit[3] < 0.01 && map.lit[1] == 1.0);
        // Kurz nach dem Untertitel noch dunkel, später wieder hell.
        map.content = [false; 4];
        run(&mut map, 1.0);
        assert!(map.lit[3] < 0.01);
        run(&mut map, 5.0);
        assert!(map.lit[3] > 0.99);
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
    fn a_tiny_leftover_is_no_bar() {
        let mut bars = SteadyCrop::default();
        bars.horizontal.size = 1.0 / 1920.0;
        let crop = bars.crop();
        assert_eq!((crop.left, crop.right), (0.0, 1.0));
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
    fn neighbours_are_found_on_their_side() {
        let video = Rect { x: 0.0, y: 0.0, w: 3840.0, h: 2160.0 };
        let below = Rect { x: 1200.0, y: 2160.0, w: 1280.0, h: 400.0 };
        let left = Rect { x: -1920.0, y: 500.0, w: 1920.0, h: 1080.0 };
        let diagonal = Rect { x: -1280.0, y: 2160.0, w: 1280.0, h: 400.0 };
        assert_eq!(video.sides_towards(below), [false, false, false, true]);
        assert_eq!(video.sides_towards(left), [true, false, false, false]);
        assert_eq!(video.sides_towards(diagonal), [false; 4]);
    }

    #[test]
    fn bars_between_picture_and_screen_edge() {
        let screen = Rect { x: 0.0, y: 0.0, w: 3840.0, h: 2160.0 };
        assert_eq!(screen.bars_around(screen.fit(2.39)), [false, true, false, true]);
        assert_eq!(screen.bars_around(screen.fit(4.0 / 3.0)), [true, false, true, false]);
        // Ein paar Zeilen und ein Bild, das übersteht, sind keine Balken.
        assert_eq!(screen.bars_around(screen.fit(1.79)), [false; 4]);
        assert_eq!(screen.bars_around(screen.cover(2.39)), [false; 4]);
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
