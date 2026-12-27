//! Senderlogos: im Hintergrund laden, verkleinern und als Textur behalten.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::{ImageFormat, RgbaImage};

use crate::{cache, playlist};

/// So viele Logos werden gleichzeitig geladen.
const WORKERS: usize = 4;
const LIMIT: u64 = 4 * 1024 * 1024;
/// Logos ändern sich selten; erst danach wird wieder nachgesehen.
const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);

type Done = Arc<dyn Fn(String, Option<ColorImage>) + Send + Sync>;

pub struct Logos {
    /// Offene Aufträge; der neueste kommt zuerst dran, er ist gerade zu sehen.
    jobs: Arc<(Mutex<Vec<String>>, Condvar)>,
    /// `None`, solange es lädt oder wenn es nicht geklappt hat.
    known: HashMap<String, Option<TextureHandle>>,
    done: Done,
    started: bool,
}

impl Logos {
    /// `done` wird aus einem anderen Thread mit jedem Ergebnis aufgerufen.
    pub fn new(done: impl Fn(String, Option<ColorImage>) + Send + Sync + 'static) -> Self {
        Logos { jobs: Arc::default(), known: HashMap::new(), done: Arc::new(done), started: false }
    }

    /// Das Logo, falls schon da; sonst wird es bestellt.
    pub fn get(&mut self, location: &str) -> Option<TextureHandle> {
        if location.is_empty() {
            return None;
        }
        if let Some(known) = self.known.get(location) {
            return known.clone();
        }
        self.known.insert(location.to_owned(), None);
        if !std::mem::replace(&mut self.started, true) {
            (0..WORKERS).for_each(|_| self.start_worker());
        }
        self.jobs.0.lock().unwrap().push(location.to_owned());
        self.jobs.1.notify_one();
        None
    }

    pub fn arrived(&mut self, context: &egui::Context, location: String, picture: Option<ColorImage>) {
        let texture = picture.map(|p| context.load_texture(&location, p, TextureOptions::LINEAR));
        self.known.insert(location, texture);
    }

    fn start_worker(&self) {
        let (jobs, done) = (self.jobs.clone(), self.done.clone());
        std::thread::spawn(move || loop {
            let location = {
                let mut queue = jobs.0.lock().unwrap();
                while queue.is_empty() {
                    queue = jobs.1.wait(queue).unwrap();
                }
                queue.pop().unwrap_or_default()
            };
            let picture = load(&location);
            done(location, picture);
        });
    }
}

/// Server wie GitHub brechen bei vielen Anfragen auf einmal Verbindungen ab.
fn download(url: &str) -> Option<Vec<u8>> {
    (0..3).find_map(|attempt| {
        std::thread::sleep(Duration::from_millis(1200 * attempt));
        playlist::fetch(url, LIMIT).ok()
    })
}

/// Verkleinert ein Bild auf Logogröße.
fn shrink(bytes: Vec<u8>) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(4096), Some(4096));
    reader.limits(limits);
    Some(reader.decode().ok()?.thumbnail(160, 96).to_rgba8())
}

/// Aus dem Zwischenspeicher, sonst aus dem Netz. Ist dieses nicht erreichbar, tut es auch
/// ein veralteter Stand.
fn remote(url: &str) -> Option<RgbaImage> {
    let file = cache::file(url, "png");
    let saved = || shrink(std::fs::read(file.as_ref()?).ok()?);
    let fresh = file.as_ref().and_then(|f| cache::age(f)).is_some_and(|age| age < KEEP);
    if fresh && let Some(picture) = saved() {
        return Some(picture);
    }
    let Some(picture) = download(url).and_then(shrink) else { return saved() };
    let mut png = Cursor::new(Vec::new());
    if let (Some(file), Ok(())) = (&file, picture.write_to(&mut png, ImageFormat::Png)) {
        if let Err(e) = cache::write(file, png.get_ref()) {
            eprintln!("logo not saved: {e}");
        }
    }
    Some(picture)
}

fn load(location: &str) -> Option<ColorImage> {
    let small = if playlist::is_url(location) {
        remote(location)?
    } else {
        shrink(std::fs::read(location).ok()?)?
    };
    let size = [small.width() as usize, small.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, small.as_raw()))
}
