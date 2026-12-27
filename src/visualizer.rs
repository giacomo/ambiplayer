//! Visualizer für Lieder: hört den eigenen Ton mit (WASAPI-Loopback nur dieses Prozesses),
//! zerlegt ihn in Frequenzbänder und zeichnet daraus ein Bild. Das läuft danach denselben Weg
//! wie ein Videobild, also auch ins Ambilight und über mehrere Bildschirme.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

use crate::vlc::Frame;

const RATE: usize = 48_000;
/// Länge des ausgewerteten Stücks, gut 40 ms.
const WINDOW: usize = 2048;
const BANDS: usize = 64;
/// Von der tiefsten bis zur höchsten Frequenz, logarithmisch verteilt.
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;
/// So viel Dynamik ist zwischen leerem und vollem Balken.
const RANGE_DB: f32 = 42.0;

const AUDIO: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "m4a", "aac", "opus", "wma", "aif", "aiff", "ape", "wv",
];

/// Endungen, die im Dateidialog als Lieder angeboten werden.
pub fn audio_extensions() -> &'static [&'static str] {
    AUDIO
}

pub fn is_audio_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// Die letzten Samples (mono), die der Player ausgegeben hat.
#[derive(Default)]
struct Heard {
    samples: VecDeque<f32>,
    /// Wird bei jeder Lieferung erhöht, so fällt auf, wenn nichts mehr kommt.
    deliveries: u64,
}

struct Tap {
    heard: Arc<Mutex<Heard>>,
    stop: Arc<AtomicBool>,
}

impl Tap {
    fn start() -> Self {
        let tap = Tap { heard: Arc::default(), stop: Arc::default() };
        let (heard, stop) = (tap.heard.clone(), tap.stop.clone());
        std::thread::spawn(move || {
            if let Err(e) = listen(&heard, &stop) {
                eprintln!("visualizer cannot hear the player: {e}");
            }
        });
        tap
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(heard: &Mutex<Heard>, stop: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    wasapi::initialize_mta().ok()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);
    let mut client = AudioClient::new_application_loopback_client(std::process::id(), true)?;
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;

    let mut bytes = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        // Ohne Ton kommt nichts an, dann läuft das Warten ins Leere.
        if event.wait_for_event(100).is_err() {
            continue;
        }
        while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            capture.read_from_device_to_deque(&mut bytes)?;
        }
        let mut heard = heard.lock().unwrap();
        while bytes.len() >= 8 {
            let mut frame = [0u8; 8];
            frame.iter_mut().for_each(|b| *b = bytes.pop_front().unwrap_or(0));
            let [a, b, c, d, e, f, g, h] = frame;
            let sample = (f32::from_le_bytes([a, b, c, d]) + f32::from_le_bytes([e, f, g, h])) * 0.5;
            heard.samples.push_back(sample);
        }
        while heard.samples.len() > WINDOW {
            heard.samples.pop_front();
        }
        heard.deliveries += 1;
    }
    client.stop_stream()?;
    Ok(())
}

/// Schnelle Fouriertransformation an Ort und Stelle; die Länge ist eine Zweierpotenz.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (sin, cos) = (angle * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

/// Lautstärke je Frequenzband in Dezibel.
fn spectrum(samples: &[f32]) -> [f32; BANDS] {
    let mut re = [0.0f32; WINDOW];
    let mut im = [0.0f32; WINDOW];
    let offset = WINDOW - samples.len().min(WINDOW);
    for (i, &s) in samples.iter().take(WINDOW).enumerate() {
        let at = offset + i;
        let hann = 0.5 - 0.5 * (std::f32::consts::TAU * at as f32 / WINDOW as f32).cos();
        re[at] = s * hann;
    }
    fft(&mut re, &mut im);

    let edge = |band: usize| LOW * (HIGH / LOW).powf(band as f32 / BANDS as f32);
    let bin = |frequency: f32| frequency * WINDOW as f32 / RATE as f32;
    std::array::from_fn(|band| {
        let from = bin(edge(band)) as usize;
        let to = (bin(edge(band + 1)).ceil() as usize).max(from + 1);
        let peak = (from..to).map(|i| re[i].hypot(im[i])).fold(0.0, f32::max);
        // Auf Vollaussteuerung bezogen; Höhen haben weniger Energie und werden angehoben.
        let db = 20.0 * (peak * 4.0 / WINDOW as f32).max(1e-6).log10();
        // Bässe nur begrenzt absenken, sonst bleibt bei leiser Basslage der linke Rand leer.
        db + 3.0 * (edge(band) / 1000.0).log2().max(-2.0)
    })
}

/// Farbe eines Bands: Bässe pink und rot, Mitten gelb und grün, Höhen blau.
fn color(band: f32) -> [f32; 3] {
    let hue = (320.0 + 270.0 * band) % 360.0;
    let channel = |n: f32| {
        let k = (n + hue / 60.0) % 6.0;
        1.0 - 0.9 * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

pub struct Visualizer {
    tap: Option<Tap>,
    deliveries: u64,
    /// Zeit ohne neuen Ton.
    silent: f32,
    /// Lautstärke, die einen vollen Balken ergibt; passt sich dem Lied an.
    top: f32,
    levels: [f32; BANDS],
    peaks: [f32; BANDS],
}

impl Default for Visualizer {
    fn default() -> Self {
        let (levels, peaks) = ([0.0; BANDS], [0.0; BANDS]);
        Visualizer { tap: None, deliveries: 0, silent: 0.0, top: -40.0, levels, peaks }
    }
}

impl Visualizer {
    pub fn start(&mut self) {
        self.tap.get_or_insert_with(Tap::start);
    }

    pub fn stop(&mut self) {
        *self = Visualizer::default();
    }

    /// Holt den neuesten Ton. Liefert `false`, wenn sich im Bild nichts mehr bewegt.
    pub fn update(&mut self, dt: f32) -> bool {
        let mut samples = Vec::new();
        if let Some(tap) = &self.tap {
            let heard = tap.heard.lock().unwrap();
            self.silent = if heard.deliveries == self.deliveries { self.silent + dt } else { 0.0 };
            self.deliveries = heard.deliveries;
            if self.silent < 0.15 {
                samples.extend(heard.samples.iter().copied());
            }
        }
        self.feed(&samples, dt)
    }

    fn feed(&mut self, samples: &[f32], dt: f32) -> bool {
        let loud = samples.iter().any(|s| s.abs() > 3e-4);
        let db = if loud { spectrum(samples) } else { [-120.0; BANDS] };
        let peak = db.iter().copied().fold(-120.0, f32::max);
        self.top = peak.max(self.top - 6.0 * dt).clamp(-40.0, 12.0);

        let mut moving = false;
        for i in 0..BANDS {
            let target = ((db[i] - (self.top - RANGE_DB)) / RANGE_DB).clamp(0.0, 1.0).powf(1.4);
            // Schnell hoch, gemächlich herunter.
            let time = if target > self.levels[i] { 0.02 } else { 0.16 };
            self.levels[i] += (target - self.levels[i]) * (1.0 - (-dt / time).exp());
            self.peaks[i] = (self.peaks[i] - 0.35 * dt).max(self.levels[i]);
            moving |= self.peaks[i] > 0.002;
        }
        moving || loud
    }

    fn mean(&self, bands: std::ops::Range<usize>) -> f32 {
        let count = bands.len() as f32;
        self.levels[bands].iter().sum::<f32>() / count
    }

    /// Zeichnet Balken von unten und je nach Bässen, Höhen und Mitten einen Schein an den
    /// linken, rechten und oberen Rand, damit die Bildschirme daneben mitgehen.
    pub fn draw(&self, frame: &mut Frame, width: u32, height: u32) {
        let (w, h) = (width as usize, height as usize);
        let pixels = frame.canvas(width, height);
        let tint = |c: [f32; 3], amount: f32| c.map(|v| v * amount);
        let left = tint(color(0.0), self.mean(0..24).powf(0.8).min(1.0));
        let right = tint(color(1.0), self.mean(40..BANDS).powf(0.8).min(1.0));
        let top = tint(color(0.5), self.mean(16..40) * 0.5);

        // Ein Schein am Boden in der Farbe der Balken, damit auch der Bildschirm darunter
        // genug Licht bekommt. Er pulsiert mit Bässen und Mitten.
        let beat = self.mean(0..40).powf(0.6).min(1.0);

        // Alles, was nur von der Spalte abhängt, einmal vorweg.
        struct Column {
            bar: usize,
            peak: usize,
            color: [f32; 3],
            side: [f32; 3],
        }
        let columns: Vec<Column> = (0..w)
            .map(|x| {
                let at = x as f32 / w as f32 * BANDS as f32;
                let band = (at as usize).min(BANDS - 1);
                let gap = !(0.14..0.86).contains(&(at - band as f32));
                let reach = |distance: f32| (1.0 - distance / (w as f32 * 0.25)).max(0.0).powf(1.5);
                let (l, r) = (reach(x as f32), reach((w - 1 - x) as f32));
                let rows = |level: f32| if gap { 0 } else { (level * h as f32 * 0.78) as usize };
                Column {
                    bar: rows(self.levels[band]),
                    peak: rows(self.peaks[band]),
                    color: color(band as f32 / (BANDS - 1) as f32),
                    side: std::array::from_fn(|i| 0.025 + left[i] * l + right[i] * r),
                }
            })
            .collect();

        let cap = (h / 180).max(2);
        let byte = |v: f32| (v.min(1.0) * 255.0) as u8;
        let bgr = |c: [f32; 3]| [byte(c[2]), byte(c[1]), byte(c[0]), 255];
        for (y, row) in pixels.chunks_exact_mut(w * 4).enumerate() {
            let up = h - 1 - y;
            let sky = (1.0 - y as f32 / (h as f32 * 0.3)).max(0.0).powi(2);
            let above = tint(top, sky);
            let ground = (1.0 - up as f32 / (h as f32 * 0.22)).max(0.0).powf(1.5) * beat;
            for (pixel, c) in row.chunks_exact_mut(4).zip(&columns) {
                let rgb = if up < c.bar {
                    tint(c.color, 0.8 + 0.2 * up as f32 / c.bar as f32)
                } else if c.peak > cap && up < c.peak && up + cap >= c.peak {
                    c.color.map(|v| 0.4 + 0.6 * v)
                } else {
                    std::array::from_fn(|i| c.side[i] + above[i] + c.color[i] * ground * 0.7)
                };
                pixel.copy_from_slice(&bgr(rgb));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, amplitude: f32) -> Vec<f32> {
        (0..WINDOW)
            .map(|i| (std::f32::consts::TAU * frequency * i as f32 / RATE as f32).sin() * amplitude)
            .collect()
    }

    #[test]
    fn a_tone_lands_in_its_band() {
        let db = spectrum(&tone(1000.0, 0.5));
        let loudest = (0..BANDS).max_by(|&a, &b| db[a].total_cmp(&db[b])).unwrap();
        let expected = (BANDS as f32 * (1000.0 / LOW).ln() / (HIGH / LOW).ln()) as usize;
        assert!(loudest.abs_diff(expected) <= 1, "band {loudest}, expected {expected}");
    }

    #[test]
    fn bars_rise_with_sound_and_settle_in_silence() {
        let mut visualizer = Visualizer::default();
        let sound = tone(100.0, 0.5);
        for _ in 0..20 {
            assert!(visualizer.feed(&sound, 0.016));
        }
        assert!(visualizer.levels.iter().copied().fold(0.0, f32::max) > 0.8);
        let settled = (0..400).any(|_| !visualizer.feed(&[], 0.016));
        assert!(settled);
    }

    #[test]
    fn audio_files_are_recognised() {
        assert!(is_audio_file("a/b/Song.MP3".as_ref()));
        assert!(!is_audio_file("film.mkv".as_ref()));
    }
}
