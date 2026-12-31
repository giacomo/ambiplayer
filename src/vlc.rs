//! Schlanke Anbindung an libVLC 3.x (wird zur Laufzeit aus der VLC-Installation geladen).
//! VLC dekodiert Bild und Ton, die Bilder landen über die Video-Callbacks in unserem Speicher.

use std::cell::UnsafeCell;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};

use crate::i18n::Texts;

type Handle = *mut c_void;

#[repr(C)]
struct TrackDescription {
    id: c_int,
    name: *const c_char,
    next: *const TrackDescription,
}

#[repr(C)]
struct VideoTrack {
    height: c_uint,
    width: c_uint,
    sar_num: c_uint,
    sar_den: c_uint,
}

#[repr(C)]
struct MediaTrack {
    codec: u32,
    original_fourcc: u32,
    id: c_int,
    kind: c_int,
    profile: c_int,
    level: c_int,
    video: *const VideoTrack,
    bitrate: c_uint,
    language: *const c_char,
    description: *const c_char,
}

type LockCb = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type UnlockCb = unsafe extern "C" fn(*mut c_void, *mut c_void, *const *mut c_void);
type DisplayCb = unsafe extern "C" fn(*mut c_void, *mut c_void);
type SetupCb = unsafe extern "C" fn(
    *mut *mut c_void,
    *mut c_char,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
) -> c_uint;
type CleanupCb = unsafe extern "C" fn(*mut c_void);

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }

        impl Api {
            unsafe fn load(lib: &Library) -> Result<Self, String> {
                Ok(Self { $($name: *unsafe {
                    lib.get(concat!(stringify!($name), "\0").as_bytes())
                }.map_err(|e| format!("{}: {e}", stringify!($name)))?,)* })
            }
        }
    };
}

api! {
    libvlc_new: fn(c_int, *const *const c_char) -> Handle;
    libvlc_release: fn(Handle);
    libvlc_media_new_path: fn(Handle, *const c_char) -> Handle;
    libvlc_media_new_location: fn(Handle, *const c_char) -> Handle;
    libvlc_media_release: fn(Handle);
    libvlc_video_get_size: fn(Handle, c_uint, *mut c_uint, *mut c_uint) -> c_int;
    libvlc_media_tracks_get: fn(Handle, *mut *mut *mut MediaTrack) -> c_uint;
    libvlc_media_tracks_release: fn(*mut *mut MediaTrack, c_uint);
    libvlc_media_player_new: fn(Handle) -> Handle;
    libvlc_media_player_release: fn(Handle);
    libvlc_media_player_set_media: fn(Handle, Handle);
    libvlc_media_player_play: fn(Handle) -> c_int;
    libvlc_media_player_set_pause: fn(Handle, c_int);
    libvlc_media_player_stop: fn(Handle);
    libvlc_media_player_get_time: fn(Handle) -> i64;
    libvlc_media_player_set_time: fn(Handle, i64);
    libvlc_media_player_get_length: fn(Handle) -> i64;
    libvlc_media_player_get_state: fn(Handle) -> c_int;
    libvlc_audio_set_volume: fn(Handle, c_int) -> c_int;
    libvlc_audio_get_volume: fn(Handle) -> c_int;
    libvlc_audio_set_mute: fn(Handle, c_int);
    libvlc_audio_get_mute: fn(Handle) -> c_int;
    libvlc_audio_get_track: fn(Handle) -> c_int;
    libvlc_audio_set_track: fn(Handle, c_int) -> c_int;
    libvlc_audio_get_track_description: fn(Handle) -> *mut TrackDescription;
    libvlc_video_get_track_count: fn(Handle) -> c_int;
    libvlc_video_get_spu: fn(Handle) -> c_int;
    libvlc_video_set_spu: fn(Handle, c_int) -> c_int;
    libvlc_video_get_spu_description: fn(Handle) -> *mut TrackDescription;
    libvlc_track_description_list_release: fn(*mut TrackDescription);
    libvlc_video_set_callbacks: fn(Handle, LockCb, UnlockCb, DisplayCb, *mut c_void);
    libvlc_video_set_format_callbacks: fn(Handle, SetupCb, CleanupCb);
}

#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Block([u8; 32]);

/// Ein dekodiertes Bild im Format BGRX.
#[derive(Default)]
pub struct Frame {
    blocks: Vec<Block>,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
}

impl Frame {
    fn resize(&mut self, width: u32, height: u32, pitch: u32, lines: u32) {
        let bytes = pitch as usize * lines as usize;
        self.blocks.resize(bytes.div_ceil(32), Block([0; 32]));
        (self.width, self.height, self.pitch) = (width, height, pitch);
    }

    /// Fläche zum Selberzeichnen: Pixel im Format BGRX, Zeile an Zeile.
    pub fn canvas(&mut self, width: u32, height: u32) -> &mut [u8] {
        self.resize(width, height, width * 4, height);
        let len = self.pitch as usize * height as usize;
        // SAFETY: `blocks` wurde gerade auf mindestens `len` Bytes gebracht.
        unsafe { std::slice::from_raw_parts_mut(self.blocks.as_mut_ptr().cast(), len) }
    }

    /// Testbild aus einer Funktion (x, y) -> Grauwert.
    #[cfg(test)]
    pub fn from_gray(width: u32, height: u32, gray: impl Fn(u32, u32) -> u8) -> Self {
        let mut frame = Frame::default();
        frame.resize(width, height, width * 4, height);
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) as usize;
                frame.blocks[i / 8].0[i % 8 * 4..][..4].fill(gray(x, y));
            }
        }
        frame
    }

    pub fn data(&self) -> &[u8] {
        let len = self.pitch as usize * self.height as usize;
        // SAFETY: `blocks` umfasst mindestens pitch * lines >= len Bytes.
        unsafe { std::slice::from_raw_parts(self.blocks.as_ptr().cast(), len) }
    }
}

#[derive(Default)]
struct Front {
    frame: Frame,
    fresh: bool,
}

struct Shared {
    /// Wird ausschließlich vom VLC-Videothread benutzt.
    back: UnsafeCell<Frame>,
    layout: UnsafeCell<(u32, u32, u32, u32)>,
    front: Mutex<Front>,
    media: Mutex<usize>,
    tracks_get: unsafe extern "C" fn(Handle, *mut *mut *mut MediaTrack) -> c_uint,
    tracks_release: unsafe extern "C" fn(*mut *mut MediaTrack, c_uint),
    max_width: AtomicU32,
    max_height: AtomicU32,
    notified: AtomicBool,
    notify: Box<dyn Fn() + Send + Sync>,
}

/// Sichtbare Größe und Pixel-Seitenverhältnis der Videospur.
unsafe fn video_geometry(shared: &Shared) -> Option<(f64, f64)> {
    let media = *shared.media.lock().unwrap() as Handle;
    if media.is_null() {
        return None;
    }
    let mut tracks: *mut *mut MediaTrack = ptr::null_mut();
    let count = unsafe { (shared.tracks_get)(media, &mut tracks) };
    let mut result = None;
    for i in 0..count as usize {
        let track = unsafe { &**tracks.add(i) };
        if track.kind == 1 && !track.video.is_null() {
            let v = unsafe { &*track.video };
            if v.width > 0 && v.height > 0 {
                let sar = if v.sar_num > 0 && v.sar_den > 0 {
                    v.sar_num as f64 / v.sar_den as f64
                } else {
                    1.0
                };
                result = Some((v.width as f64 * sar, v.height as f64));
                break;
            }
        }
    }
    if count > 0 {
        unsafe { (shared.tracks_release)(tracks, count) };
    }
    result
}

unsafe extern "C" fn setup_cb(
    opaque: *mut *mut c_void,
    chroma: *mut c_char,
    width: *mut c_uint,
    height: *mut c_uint,
    pitches: *mut c_uint,
    lines: *mut c_uint,
) -> c_uint {
    unsafe {
        let shared = &*(*opaque as *const Shared);
        let (mut w, mut h) =
            video_geometry(shared).unwrap_or((*width as f64, *height as f64));

        // Nie größer als der größte Bildschirm dekodieren (spart Kopierarbeit bei 4K).
        let max_w = shared.max_width.load(Ordering::Relaxed).max(640) as f64;
        let max_h = shared.max_height.load(Ordering::Relaxed).max(360) as f64;
        let scale = (max_w / w).min(max_h / h).min(1.0);
        w = (w * scale).round().max(2.0);
        h = (h * scale).round().max(2.0);

        let (w, h) = (w as u32, h as u32);
        let pitch = (w * 4).next_multiple_of(32);
        let line_count = h.next_multiple_of(32);

        ptr::copy_nonoverlapping(c"RV32".as_ptr(), chroma, 4);
        *width = w;
        *height = h;
        *pitches = pitch;
        *lines = line_count;
        *shared.layout.get() = (w, h, pitch, line_count);
        1
    }
}

unsafe extern "C" fn cleanup_cb(_opaque: *mut c_void) {}

unsafe extern "C" fn lock_cb(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    unsafe {
        let shared = &*(opaque as *const Shared);
        let (w, h, pitch, lines) = *shared.layout.get();
        let back = &mut *shared.back.get();
        back.resize(w, h, pitch, lines);
        *planes = back.blocks.as_mut_ptr().cast();
        ptr::null_mut()
    }
}

unsafe extern "C" fn unlock_cb(_: *mut c_void, _: *mut c_void, _: *const *mut c_void) {}

unsafe extern "C" fn display_cb(opaque: *mut c_void, _picture: *mut c_void) {
    unsafe {
        let shared = &*(opaque as *const Shared);
        {
            let mut front = shared.front.lock().unwrap();
            std::mem::swap(&mut front.frame, &mut *shared.back.get());
            front.fresh = true;
        }
        if !shared.notified.swap(true, Ordering::AcqRel) {
            (shared.notify)();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error,
}

pub struct Player {
    api: Api,
    instance: Handle,
    player: Handle,
    media: Handle,
    shared: Arc<Shared>,
    path: Option<PathBuf>,
    // Muss als letztes Feld stehen, damit die DLL bis zum Schluss geladen bleibt.
    _lib: Library,
}

fn find_vlc_dir() -> Option<PathBuf> {
    let has_dll = |dir: &Path| dir.join("libvlc.dll").is_file();
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        Some(exe_dir.join("vlc")),
        Some(exe_dir),
        std::env::var_os("VLC_DIR").map(PathBuf::from),
        crate::platform::vlc_install_dir(),
        std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("VideoLAN\\VLC")),
    ]
    .into_iter()
    .flatten()
    .find(|d| has_dll(d))
}

impl Player {
    pub fn new(notify: Box<dyn Fn() + Send + Sync>, texts: &Texts) -> Result<Self, String> {
        let dir = find_vlc_dir().ok_or(texts.vlc_missing)?;
        let lib = unsafe {
            Library::load_with_flags(dir.join("libvlc.dll"), LOAD_WITH_ALTERED_SEARCH_PATH)
        }
        .map_err(|e| format!("{}: {e}", texts.vlc_load_failed))?;
        let api = unsafe { Api::load(&lib)? };

        let args = [c"--no-video-title-show", c"--quiet", c"--no-snapshot-preview"];
        let argv: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        let instance = unsafe { (api.libvlc_new)(argv.len() as c_int, argv.as_ptr()) };
        if instance.is_null() {
            return Err(texts.vlc_init_failed.into());
        }
        let player = unsafe { (api.libvlc_media_player_new)(instance) };
        if player.is_null() {
            return Err(texts.vlc_init_failed.into());
        }

        let shared = Arc::new(Shared {
            back: UnsafeCell::new(Frame::default()),
            layout: UnsafeCell::new((2, 2, 32, 32)),
            front: Mutex::new(Front::default()),
            media: Mutex::new(0),
            tracks_get: api.libvlc_media_tracks_get,
            tracks_release: api.libvlc_media_tracks_release,
            max_width: AtomicU32::new(1920),
            max_height: AtomicU32::new(1080),
            notified: AtomicBool::new(false),
            notify,
        });
        let opaque = Arc::as_ptr(&shared) as *mut c_void;
        unsafe {
            (api.libvlc_video_set_callbacks)(player, lock_cb, unlock_cb, display_cb, opaque);
            (api.libvlc_video_set_format_callbacks)(player, setup_cb, cleanup_cb);
        }

        Ok(Self { api, instance, player, media: ptr::null_mut(), shared, path: None, _lib: lib })
    }

    pub fn set_max_size(&self, width: u32, height: u32) {
        self.shared.max_width.store(width, Ordering::Relaxed);
        self.shared.max_height.store(height, Ordering::Relaxed);
    }

    pub fn open(&mut self, path: &Path, texts: &Texts) -> Result<(), String> {
        let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
        if !absolute.is_file() {
            return Err(format!("{}: {}", texts.file_not_found, absolute.display()));
        }
        let text = absolute.to_str().ok_or(texts.invalid_file_name)?;
        let c_path = CString::new(text).map_err(|e| e.to_string())?;

        self.stop();
        let media = unsafe { (self.api.libvlc_media_new_path)(self.instance, c_path.as_ptr()) };
        self.start(media, absolute, texts)
    }

    pub fn open_url(&mut self, url: &str, texts: &Texts) -> Result<(), String> {
        let c_url = CString::new(url).map_err(|e| e.to_string())?;
        self.stop();
        let media = unsafe { (self.api.libvlc_media_new_location)(self.instance, c_url.as_ptr()) };
        self.start(media, url.into(), texts)
    }

    fn start(&mut self, media: Handle, source: PathBuf, texts: &Texts) -> Result<(), String> {
        unsafe {
            if media.is_null() {
                return Err(texts.cannot_open.into());
            }
            self.release_media();
            self.media = media;
            *self.shared.media.lock().unwrap() = media as usize;
            (self.api.libvlc_media_player_set_media)(self.player, media);
            self.path = Some(source);
            if (self.api.libvlc_media_player_play)(self.player) != 0 {
                return Err(texts.cannot_start.into());
            }
        }
        Ok(())
    }

    fn release_media(&mut self) {
        if !self.media.is_null() {
            *self.shared.media.lock().unwrap() = 0;
            unsafe { (self.api.libvlc_media_release)(self.media) };
            self.media = ptr::null_mut();
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Ruft `f` mit dem neuesten Bild auf, falls seit dem letzten Aufruf eines ankam.
    /// Seitenverhältnis des laufenden Videos. Bei Sendern kennt VLC die Maße erst, wenn schon
    /// Bilder ankommen, also nach dem Festlegen der Bildgröße.
    pub fn video_aspect(&self) -> Option<f32> {
        let size = unsafe { video_geometry(&self.shared) }.or_else(|| {
            let (mut width, mut height) = (0, 0);
            let found = unsafe {
                (self.api.libvlc_video_get_size)(self.player, 0, &mut width, &mut height)
            };
            (found == 0).then_some((width as f64, height as f64))
        });
        size.filter(|&(w, h)| w > 0.0 && h > 0.0).map(|(w, h)| (w / h) as f32)
    }

    pub fn with_new_frame(&self, f: impl FnOnce(&Frame)) -> bool {
        self.shared.notified.store(false, Ordering::Release);
        let mut front = self.shared.front.lock().unwrap();
        if !std::mem::take(&mut front.fresh) || front.frame.width == 0 {
            return false;
        }
        f(&front.frame);
        true
    }

    pub fn state(&self) -> State {
        match unsafe { (self.api.libvlc_media_player_get_state)(self.player) } {
            1 | 2 => State::Loading,
            3 => State::Playing,
            4 => State::Paused,
            6 => State::Ended,
            7 => State::Error,
            _ => State::Idle,
        }
    }

    pub fn set_pause(&mut self, pause: bool) {
        unsafe { (self.api.libvlc_media_player_set_pause)(self.player, pause as c_int) };
    }

    pub fn toggle_pause(&mut self) {
        match self.state() {
            State::Playing | State::Loading => unsafe {
                (self.api.libvlc_media_player_set_pause)(self.player, 1)
            },
            State::Paused => unsafe { (self.api.libvlc_media_player_set_pause)(self.player, 0) },
            // Nach dem Ende bzw. Stopp von vorne beginnen.
            _ if self.path.is_some() => self.restart(),
            _ => {}
        }
    }

    /// Beginnt das Geladene noch einmal von vorne; das letzte Bild bleibt so lange stehen.
    pub fn restart(&mut self) {
        unsafe {
            (self.api.libvlc_media_player_stop)(self.player);
            (self.api.libvlc_media_player_play)(self.player);
        }
    }

    pub fn stop(&mut self) {
        unsafe { (self.api.libvlc_media_player_stop)(self.player) };
        // Ein noch nicht abgeholtes Bild käme sonst nach dem Leeren wieder auf den Schirm und
        // stünde dort wie bei einer Pause. Nach `stop` liefert VLC keine weiteren.
        self.shared.front.lock().unwrap().fresh = false;
    }

    pub fn time_ms(&self) -> i64 {
        unsafe { (self.api.libvlc_media_player_get_time)(self.player) }.max(0)
    }

    pub fn length_ms(&self) -> i64 {
        unsafe { (self.api.libvlc_media_player_get_length)(self.player) }.max(0)
    }

    pub fn seek_to(&mut self, ms: i64) {
        let length = self.length_ms();
        if length > 0 {
            let target = ms.clamp(0, (length - 500).max(0));
            unsafe { (self.api.libvlc_media_player_set_time)(self.player, target) };
        }
    }

    /// Lautstärke der Tonausgabe, -1 solange es noch keine gibt.
    pub fn volume(&self) -> i32 {
        unsafe { (self.api.libvlc_audio_get_volume)(self.player) }
    }

    /// Ob die Tonausgabe stumm ist; `None`, solange es noch keine gibt.
    pub fn muted(&self) -> Option<bool> {
        match unsafe { (self.api.libvlc_audio_get_mute)(self.player) } {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn apply_volume(&self, volume: i32, muted: bool) {
        unsafe {
            (self.api.libvlc_audio_set_volume)(self.player, volume);
            (self.api.libvlc_audio_set_mute)(self.player, muted as c_int);
        }
    }

    unsafe fn collect_tracks(&self, list: *mut TrackDescription) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        let mut node = list as *const TrackDescription;
        while !node.is_null() {
            let item = unsafe { &*node };
            if !item.name.is_null() {
                let name = unsafe { CStr::from_ptr(item.name) }.to_string_lossy().into_owned();
                out.push((item.id, name));
            }
            node = item.next;
        }
        if !list.is_null() {
            unsafe { (self.api.libvlc_track_description_list_release)(list) };
        }
        out
    }

    /// Zahl der Videospuren; 0 oder weniger bei einem reinen Lied.
    pub fn video_tracks(&self) -> i32 {
        unsafe { (self.api.libvlc_video_get_track_count)(self.player) }
    }

    pub fn audio_tracks(&self) -> (i32, Vec<(i32, String)>) {
        unsafe {
            let list = (self.api.libvlc_audio_get_track_description)(self.player);
            ((self.api.libvlc_audio_get_track)(self.player), self.collect_tracks(list))
        }
    }

    pub fn set_audio_track(&mut self, id: i32) {
        unsafe { (self.api.libvlc_audio_set_track)(self.player, id) };
    }

    pub fn subtitle_tracks(&self) -> (i32, Vec<(i32, String)>) {
        unsafe {
            let list = (self.api.libvlc_video_get_spu_description)(self.player);
            ((self.api.libvlc_video_get_spu)(self.player), self.collect_tracks(list))
        }
    }

    pub fn set_subtitle_track(&mut self, id: i32) {
        unsafe { (self.api.libvlc_video_set_spu)(self.player, id) };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // stop() wartet, bis der Videothread beendet ist; danach ist `shared` frei.
        self.stop();
        unsafe { (self.api.libvlc_media_player_release)(self.player) };
        self.release_media();
        unsafe { (self.api.libvlc_release)(self.instance) };
    }
}
