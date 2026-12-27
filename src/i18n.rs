//! All user-visible text. A new language is one more `Texts` constant; the compiler makes sure
//! that nothing is missing.

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Language {
    #[default]
    English,
    German,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::German];

    /// Value stored in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::German => "de",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Name of the language in that language.
    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::German => "Deutsch",
        }
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Language::English => &ENGLISH,
            Language::German => &GERMAN,
        }
    }
}

pub struct Texts {
    // Player
    pub drop_hint: &'static str,
    pub key_hint: &'static str,
    pub open: &'static str,
    pub space_key: &'static str,
    pub stop: &'static str,
    pub mute_hint: &'static str,
    pub audio_track: &'static str,
    pub subtitles: &'static str,
    pub no_tracks: &'static str,
    pub fullscreen: &'static str,
    pub window: &'static str,
    pub fullscreen_hint: &'static str,
    pub settings: &'static str,
    pub settings_hint: &'static str,
    /// Used as "Ambilight (4 monitors)".
    pub monitors: &'static str,
    pub other_screens: &'static str,
    pub mode_ambilight: &'static str,
    pub mode_black: &'static str,
    pub mode_off: &'static str,
    pub others_hint: &'static str,
    pub cinema: &'static str,
    pub cinema_hint: &'static str,
    pub cinema_level: &'static str,
    pub cinema_level_hint: &'static str,
    pub screens: &'static str,
    pub show_film_on: &'static str,
    pub monitor: &'static str,
    pub zoom: &'static str,
    pub perfect_fit: &'static str,
    pub panorama: &'static str,
    pub panorama_hint: &'static str,
    pub keep_shape: &'static str,
    pub perfect_hint: &'static str,
    pub zoom_hint: &'static str,
    pub crop_bars: &'static str,
    pub crop_bars_hint: &'static str,
    pub span_hint: &'static str,

    // Settings screen
    pub arrange_title: &'static str,
    pub arrange_help: &'static str,
    pub brightness: &'static str,
    pub reach: &'static str,
    pub show_preview: &'static str,
    pub reset_layout: &'static str,
    pub done: &'static str,
    pub language: &'static str,

    // File dialog
    pub open_video: &'static str,
    pub address: &'static str,
    pub address_hint: &'static str,
    pub address_title: &'static str,
    pub open_now: &'static str,
    pub cancel: &'static str,
    pub list: &'static str,
    pub list_hint: &'static str,
    pub search: &'static str,
    pub all_groups: &'static str,
    pub previous: &'static str,
    pub next: &'static str,
    pub loading: &'static str,
    pub cannot_load: &'static str,
    pub empty_list: &'static str,
    pub on_now: &'static str,
    pub up_next: &'static str,
    pub videos: &'static str,
    pub all_files: &'static str,

    // Errors
    pub vlc_missing: &'static str,
    pub vlc_load_failed: &'static str,
    pub vlc_init_failed: &'static str,
    pub file_not_found: &'static str,
    pub invalid_file_name: &'static str,
    pub cannot_open: &'static str,
    pub cannot_start: &'static str,
    pub cannot_play: &'static str,
    pub no_graphics: &'static str,
}

const ENGLISH: Texts = Texts {
    drop_hint: "Drop a video or a song here or choose one with “Open” (key O)",
    key_hint: "F fullscreen · Space pause · Arrow keys: seek and volume · A other screens · C cinema mode · S spread · U address · L list · E settings",
    open: "Open",
    space_key: "Space",
    stop: "Stop",
    mute_hint: "Mute (M)",
    audio_track: "Audio",
    subtitles: "Subtitles",
    no_tracks: "none available",
    fullscreen: "Fullscreen",
    window: "Window",
    fullscreen_hint: "F or double-click",
    settings: "Settings",
    settings_hint: "Arrange monitors (E)",
    monitors: "monitors",
    other_screens: "Other screens",
    mode_ambilight: "Ambilight",
    mode_black: "Black",
    mode_off: "Off",
    others_hint: "Fullscreen only, A switches. Off leaves the screens as they are.",
    cinema: "Cinema mode",
    cinema_hint: "Lights the black bars around the picture. Fullscreen only, C switches. A bar with subtitles stays dark, and so does the screen next to it.",
    cinema_level: "Bar brightness",
    cinema_level_hint: "Screens next to a bar follow this value, so the light runs through without a step.",
    screens: "Screens",
    show_film_on: "Show the film on",
    monitor: "Monitor",
    zoom: "Fill the screens",
    crop_bars: "Remove black bars",
    crop_bars_hint: "For films with bars at the top and bottom. Subtitles inside the bars are cut off with them.",
    perfect_fit: "Perfect fit",
    panorama: "Panorama",
    panorama_hint: "Like perfect fit, but stretched less in the middle, more at the edges.",
    keep_shape: "Keep proportions",
    perfect_hint: "Whole picture on all chosen screens, stretched to fit.",
    zoom_hint: "Left: whole picture, right: no black areas, edges cut off.",
    span_hint: "Fullscreen only, S switches.",

    arrange_title: "Arrange monitors",
    arrange_help: "Drag the screens with the mouse to where they really stand. \
                   This does not change anything in Windows.",
    brightness: "Brightness",
    reach: "Reach",
    show_preview: "Show numbers and test light on the other screens",
    reset_layout: "Use the Windows layout",
    done: "Done (Esc)",
    language: "Language",

    open_video: "Open video or music",
    address: "Address",
    address_hint: "Open a stream or playlist from the network (key U)",
    address_title: "Open an address",
    open_now: "Open",
    cancel: "Cancel",
    list: "List",
    list_hint: "Channel or playlist (key L)",
    search: "Search",
    all_groups: "All groups",
    previous: "Previous (Page up)",
    next: "Next (Page down)",
    loading: "Loading…",
    cannot_load: "The list cannot be loaded",
    empty_list: "The list is empty",
    on_now: "Now",
    up_next: "Next",
    videos: "Videos and music",
    all_files: "All files",

    vlc_missing: "VLC was not found. Please install the 64-bit version from videolan.org.",
    vlc_load_failed: "libvlc.dll could not be loaded (64-bit VLC required)",
    vlc_init_failed: "libVLC could not be initialised.",
    file_not_found: "File not found",
    invalid_file_name: "Invalid file name",
    cannot_open: "VLC cannot open this file.",
    cannot_start: "Playback could not be started.",
    cannot_play: "VLC could not play this file.",
    no_graphics: "Graphics could not be initialised",
};

const GERMAN: Texts = Texts {
    drop_hint: "Video oder Lied hierher ziehen oder mit „Öffnen“ (Taste O) wählen",
    key_hint: "F Vollbild · Leertaste Pause · Pfeiltasten: spulen und Lautstärke · A andere Bildschirme · C Kinomodus · S verteilen · U Adresse · L Liste · E Einstellungen",
    open: "Öffnen",
    space_key: "Leertaste",
    stop: "Stopp",
    mute_hint: "Stumm (M)",
    audio_track: "Tonspur",
    subtitles: "Untertitel",
    no_tracks: "keine vorhanden",
    fullscreen: "Vollbild",
    window: "Fenster",
    fullscreen_hint: "F oder Doppelklick",
    settings: "Einstellungen",
    settings_hint: "Monitore anordnen (E)",
    monitors: "Monitore",
    other_screens: "Andere Bildschirme",
    mode_ambilight: "Ambilight",
    mode_black: "Schwarz",
    mode_off: "Aus",
    others_hint: "Nur im Vollbild, A schaltet um. „Aus“ lässt die Bildschirme unverändert.",
    cinema: "Kinomodus",
    cinema_hint: "Beleuchtet die schwarzen Balken um das Bild. Nur im Vollbild, C schaltet um. Ein Balken mit Untertiteln bleibt dunkel, der Bildschirm daneben auch.",
    cinema_level: "Balkenhelligkeit",
    cinema_level_hint: "Bildschirme neben einem Balken folgen diesem Wert, damit das Licht ohne Stufe durchläuft.",
    screens: "Bildschirme",
    show_film_on: "Film zeigen auf",
    monitor: "Monitor",
    zoom: "Bildschirme füllen",
    crop_bars: "Schwarze Balken entfernen",
    crop_bars_hint: "Für Filme mit Balken oben und unten. Untertitel in den Balken werden mit abgeschnitten.",
    perfect_fit: "Perfect Fit",
    panorama: "Panorama",
    panorama_hint: "Wie Perfect Fit, aber in der Mitte weniger gestreckt, außen mehr.",
    keep_shape: "Seitenverhältnis behalten",
    perfect_hint: "Ganzes Bild auf allen gewählten Bildschirmen, passend gestreckt.",
    zoom_hint: "Links: ganzes Bild, rechts: keine schwarzen Flächen, Ränder fehlen.",
    span_hint: "Nur im Vollbild, S schaltet um.",

    arrange_title: "Monitore anordnen",
    arrange_help: "Ziehe die Bildschirme mit der Maus so hin, wie sie wirklich stehen. \
                   An Windows ändert sich dadurch nichts.",
    brightness: "Helligkeit",
    reach: "Reichweite",
    show_preview: "Nummern und Testlicht auf den anderen Bildschirmen zeigen",
    reset_layout: "Anordnung wie in Windows",
    done: "Fertig (Esc)",
    language: "Sprache",

    open_video: "Video oder Musik öffnen",
    address: "Adresse",
    address_hint: "Stream oder Liste aus dem Netz öffnen (Taste U)",
    address_title: "Adresse öffnen",
    open_now: "Öffnen",
    cancel: "Abbrechen",
    list: "Liste",
    list_hint: "Sender- oder Wiedergabeliste (Taste L)",
    search: "Suchen",
    all_groups: "Alle Gruppen",
    previous: "Zurück (Bild auf)",
    next: "Weiter (Bild ab)",
    loading: "Lädt…",
    cannot_load: "Die Liste kann nicht geladen werden",
    empty_list: "Die Liste ist leer",
    on_now: "Jetzt",
    up_next: "Danach",
    videos: "Videos und Musik",
    all_files: "Alle Dateien",

    vlc_missing: "VLC wurde nicht gefunden. Bitte die 64-Bit-Version von videolan.org installieren.",
    vlc_load_failed: "libvlc.dll konnte nicht geladen werden (64-Bit-VLC nötig)",
    vlc_init_failed: "libVLC ließ sich nicht initialisieren.",
    file_not_found: "Datei nicht gefunden",
    invalid_file_name: "Ungültiger Dateiname",
    cannot_open: "VLC kann diese Datei nicht öffnen.",
    cannot_start: "Wiedergabe konnte nicht gestartet werden.",
    cannot_play: "VLC konnte diese Datei nicht abspielen.",
    no_graphics: "Die Grafik ließ sich nicht initialisieren",
};
