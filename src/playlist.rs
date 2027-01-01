//! Wiedergabe- und Senderlisten (M3U/M3U8) aus Dateien oder aus dem Netz.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ureq::ResponseExt;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::cache;
use crate::layout::Repeat;

/// Mehr lesen wir nicht; große Senderlisten liegen bei wenigen Megabyte.
const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Debug, Default, PartialEq)]
pub struct Entry {
    pub title: String,
    pub group: String,
    /// Adresse oder Dateipfad.
    pub location: String,
    /// Kennung im Programmführer (`tvg-id`).
    pub id: String,
    /// Adresse oder Pfad des Logos.
    pub logo: String,
    /// Startseite des Senders für HbbTV (`hbbtv`), leer ohne Angebot.
    pub hbbtv: String,
    /// Kennung des Senders im Sendesignal, `onid.tsid.sid` (`hbbtv-triplet`), oder leer.
    pub triplet: String,
}

#[derive(Debug)]
pub enum Content {
    /// Ein einzelner Stream; VLC spielt die Adresse selbst ab.
    Stream,
    List {
        entries: Vec<Entry>,
        /// Wo der Programmführer zur Liste liegt.
        guide: Option<String>,
    },
}

/// Beginnt der Text mit einem Protokoll wie `http://`?
pub fn is_url(location: &str) -> bool {
    location.split_once("://").is_some_and(|(scheme, _)| {
        scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// Eine Listendatei auf diesem Rechner.
pub fn is_list_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}

/// UTF-8, sonst Latin-1, wie es ältere M3U-Dateien unter Windows verwenden.
fn decode(bytes: Vec<u8>) -> String {
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect());
    text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)
}

/// Löst eine Angabe aus der Liste relativ zu deren Ort auf.
pub(crate) fn resolve(base: &str, location: &str) -> String {
    if is_url(location) {
        return location.to_owned();
    }
    if !is_url(base) {
        let folder = Path::new(base).parent().unwrap_or(Path::new(""));
        return folder.join(location).to_string_lossy().into_owned();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    if let Some(other) = location.strip_prefix("//") {
        return format!("{scheme}://{other}");
    }
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if location.starts_with('/') {
        return format!("{scheme}://{host}{location}");
    }
    let folder = path.rfind('/').map_or("", |i| &path[..=i]);
    format!("{scheme}://{host}/{folder}{location}")
}

/// Der Wert von `name="…"` in einer Zeile, sonst leer.
fn attribute<'a>(line: &'a str, name: &str) -> &'a str {
    line.split_once(&format!("{name}=\""))
        .and_then(|(_, rest)| rest.split('"').next())
        .unwrap_or_default()
        .trim()
}

/// Teilt den Text hinter `#EXTINF:` in Angaben und Titel.
fn info(line: &str) -> (&str, &str) {
    // Der Titel folgt auf das erste Komma, das nicht in Anführungszeichen steht.
    let mut quoted = false;
    let comma = line.char_indices().find(|&(_, c)| {
        quoted ^= c == '"';
        c == ',' && !quoted
    });
    match comma {
        Some((i, _)) => (&line[..i], line[i + 1..].trim()),
        None => (line, ""),
    }
}

/// `base` ist der Ort der Liste, für relative Angaben darin.
pub fn parse(text: &str, base: &str) -> Content {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    // Die HLS-Befehle stehen nur in Streams, nie in Senderlisten.
    if lines().any(|l| l.starts_with("#EXT-X-")) {
        return Content::Stream;
    }
    let mut entries = Vec::new();
    let mut guide = None;
    let mut entry = Entry::default();
    for line in lines() {
        if line.starts_with("#EXTM3U") {
            let address = [attribute(line, "url-tvg"), attribute(line, "x-tvg-url")];
            // Manche Listen nennen mehrere, durch Kommas getrennt.
            let first = address.iter().find_map(|a| a.split(',').next().filter(|a| !a.is_empty()));
            guide = first.map(|a| resolve(base, a));
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (attributes, title) = info(rest);
            entry.title = title.to_owned();
            entry.group = attribute(attributes, "group-title").to_owned();
            entry.id = attribute(attributes, "tvg-id").to_owned();
            entry.hbbtv = attribute(attributes, "hbbtv").to_owned();
            entry.triplet = attribute(attributes, "hbbtv-triplet").to_owned();
            let logo = attribute(attributes, "tvg-logo");
            entry.logo = if logo.is_empty() { String::new() } else { resolve(base, logo) };
        } else if let Some(name) = line.strip_prefix("#EXTGRP:") {
            entry.group = name.trim().to_owned();
        } else if !line.starts_with('#') {
            let mut entry = std::mem::take(&mut entry);
            entry.location = resolve(base, line);
            if entry.title.is_empty() {
                let name = line.split(['?', '#']).next().unwrap_or(line);
                let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
                entry.title = name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_owned();
            }
            entries.push(entry);
        }
    }
    Content::List { entries, guide }
}

pub(crate) fn agent() -> ureq::Agent {
    agent_waiting(Duration::from_secs(20))
}

/// Wie `agent`, gibt aber erst nach `wait` auf.
pub(crate) fn agent_waiting(wait: Duration) -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(wait))
        .tls_config(tls)
        .build();
    ureq::Agent::new_with_config(config)
}

/// Lädt eine Adresse ganz, höchstens `limit` Bytes.
pub fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut response = agent().get(url).call().map_err(|e| e.to_string())?;
    response.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
}

/// Liest eine Liste. Blockiert, gehört also in einen eigenen Thread.
pub fn load(location: &str) -> Result<Content, String> {
    if !is_url(location) {
        let bytes = std::fs::read(location).map_err(|e| e.to_string())?;
        return Ok(parse(&decode(bytes), location));
    }
    let lower = location.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Ok(Content::Stream);
    }
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    let looks_like_list = path.ends_with(".m3u") || path.ends_with(".m3u8");

    let response = match agent().get(location).call() {
        Ok(response) => response,
        // Manche Radioserver antworten nicht nach HTTP; das kann VLC trotzdem.
        Err(e) if !looks_like_list && !matches!(e, ureq::Error::StatusCode(_)) => {
            return Ok(Content::Stream);
        }
        Err(e) => return Err(e.to_string()),
    };
    let base = response.get_uri().to_string();
    let playlist_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("mpegurl"));

    // Erst nur den Anfang ansehen: Ein Film oder Radiostream wird nicht heruntergeladen.
    let mut reader = response.into_body().into_reader().take(LIMIT);
    let mut bytes = Vec::new();
    (&mut reader).take(10).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if !playlist_type && !decode(bytes.clone()).starts_with("#EXTM3U") {
        return Ok(Content::Stream);
    }
    reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(parse(&decode(bytes), &base))
}

/// Vergleichsschlüssel, bei dem „2“ vor „10“ kommt.
fn natural_key(text: &str) -> String {
    let mut key = String::new();
    let mut number = String::new();
    for c in text.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        if !number.is_empty() {
            key += &format!("{number:0>20}");
            number.clear();
        }
        key.push(c);
    }
    key
}

/// Mehrere ausgewählte oder hineingezogene Dateien als Liste, nach Namen geordnet, denn in
/// welcher Reihenfolge Windows sie nennt, hängt davon ab, welche man angefasst hat.
/// Listendateien darunter werden durch ihre Einträge ersetzt.
pub fn from_files(mut files: Vec<PathBuf>) -> Vec<Entry> {
    files.sort_by_cached_key(|f| natural_key(&f.to_string_lossy()));
    let mut entries = Vec::new();
    for file in files {
        let location = file.to_string_lossy().into_owned();
        if !is_url(&location)
            && is_list_file(&file)
            && let Ok(Content::List { entries: listed, .. }) = load(&location)
        {
            entries.extend(listed);
            continue;
        }
        let title = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        entries.push(Entry { title, location, ..Entry::default() });
    }
    entries
}

/// Eine Bildqualität aus der Beschreibung eines HLS-Streams.
struct Variant<'a> {
    info: &'a str,
    address: &'a str,
    height: u32,
    bandwidth: u64,
}

/// Der Wert hinter `NAME=` in einer HLS-Zeile, mit oder ohne Anführungszeichen.
fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let start = line.match_indices(name).find(|&(i, _)| {
        line[..i].ends_with([':', ',']) && line[i + name.len()..].starts_with('=')
    })?;
    let rest = &line[start.0 + name.len() + 1..];
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => rest.split(',').next(),
    }
}

/// VLC 3 bleibt bei HLS oft auf einer niedrigen Qualität und verstummt, wenn es zwischen einer
/// reinen Tonvariante und dem Bild wechselt. Deshalb bekommt es nur die beste Bildvariante, die
/// zu den Bildschirmen passt, mit ihren Ton- und Untertitelspuren und vollen Adressen.
/// `None`, wenn es nichts auszuwählen gibt.
pub fn best_variant(text: &str, base: &str, max_height: u32) -> Option<String> {
    const VIDEO: [&str; 6] = ["avc", "hvc1", "hev1", "vp09", "av01", "mp4v"];
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut variants = Vec::new();
    for (i, &info) in lines.iter().enumerate() {
        if !info.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let height = value(info, "RESOLUTION")
            .and_then(|r| r.split_once('x')?.1.parse::<u32>().ok())
            .unwrap_or(0);
        let sound_only = value(info, "CODECS")
            .is_some_and(|c| height == 0 && !VIDEO.iter().any(|v| c.contains(v)));
        let address = lines.get(i + 1).filter(|a| !a.starts_with('#'));
        if let (false, Some(&address)) = (sound_only, address) {
            let bandwidth = value(info, "BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0);
            variants.push(Variant { info, address, height, bandwidth });
        }
    }
    let offered = lines.iter().filter(|l| l.starts_with("#EXT-X-STREAM-INF:")).count();
    if offered < 2 {
        return None;
    }
    let best = variants
        .iter()
        .filter(|v| v.height <= max_height)
        .max_by_key(|v| (v.height, v.bandwidth))
        // Ist alles größer als der Bildschirm, dann das Kleinste davon.
        .or_else(|| variants.iter().min_by_key(|v| (v.height, v.bandwidth)))?;

    let groups: Vec<&str> =
        ["AUDIO", "SUBTITLES"].iter().filter_map(|kind| value(best.info, kind)).collect();
    let absolute = |line: &str| {
        let parts = line.split_once("URI=\"").and_then(|(head, rest)| Some((head, rest.split_once('"')?)));
        match parts {
            Some((head, (address, tail))) => {
                format!("{head}URI=\"{}\"{tail}", resolve(base, address))
            }
            None => line.to_owned(),
        }
    };
    let mut out = String::new();
    for (i, &line) in lines.iter().enumerate() {
        let unused = line.starts_with("#EXT-X-MEDIA:")
            && value(line, "GROUP-ID").is_some_and(|g| !groups.contains(&g));
        let variant = line.starts_with("#EXT-X-STREAM-INF:")
            || line.starts_with("#EXT-X-I-FRAME-STREAM-INF:")
            || (i > 0 && lines[i - 1].starts_with("#EXT-X-STREAM-INF:"));
        if !unused && !variant {
            out.push_str(&absolute(line));
            out.push('\n');
        }
    }
    out.push_str(&format!("{}\n{}\n", best.info, resolve(base, best.address)));
    Some(out)
}

/// Liest die Senderbeschreibung eines Streams und legt bei Bedarf eine bereinigte Kopie an.
/// Liefert, was VLC abspielen soll, und ob es eine laufende Sendung ist. Blockiert, gehört
/// also in einen eigenen Thread.
pub fn prepare(url: &str, max_height: u32) -> (String, bool) {
    // Server haben gelegentlich Aussetzer.
    let found = (0..3).find_map(|attempt| {
        std::thread::sleep(Duration::from_millis(700 * attempt));
        text(url)
    });
    let Some((body, base)) = found else { return (url.to_owned(), false) };
    // Ob es weitergeht, steht erst in der Segmentliste hinter der Auswahl.
    let segments = match first_variant(&body, &base) {
        Some(address) => text(&address).map(|(segments, _)| segments),
        None => Some(body.clone()),
    };
    let live = segments.is_some_and(|s| is_live(&s));
    let saved = best_variant(&body, &base, max_height).and_then(|text| {
        let file = cache::file(url, "m3u8")?;
        cache::write(&file, text.as_bytes()).ok()?;
        Some(file.to_string_lossy().into_owned())
    });
    (saved.unwrap_or_else(|| url.to_owned()), live)
}

/// Der Text hinter einer Adresse und wo er nach allen Weiterleitungen herkam.
fn text(url: &str) -> Option<(String, String)> {
    let mut response = agent().get(url).call().ok()?;
    let base = response.get_uri().to_string();
    let body = response.body_mut().with_config().limit(1024 * 1024);
    Some((body.read_to_string().ok()?, base))
}

/// Die Adresse der ersten Fassung einer HLS-Auswahl; `None`, wenn es keine Auswahl ist.
fn first_variant(text: &str, base: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.find(|l| l.starts_with("#EXT-X-STREAM-INF:"))?;
    lines.find(|l| !l.starts_with('#')).map(|address| resolve(base, address))
}

/// Eine Segmentliste ohne Endmarke wird noch fortgeschrieben.
fn is_live(segments: &str) -> bool {
    let has = |tag: &str| segments.lines().any(|l| l.trim().starts_with(tag));
    has("#EXTINF:") && !has("#EXT-X-ENDLIST")
}

/// Wie es nach dem Ende eines Stücks weitergeht.
#[derive(Debug, PartialEq)]
pub enum Then {
    Stop,
    /// Dasselbe noch einmal.
    Again,
    /// Der Eintrag an dieser Stelle der Liste.
    Entry(usize),
}

/// `list`: Platz und Länge der Liste. Von einem `stream` aus wird nicht von selbst
/// umgeschaltet, denn Sender laufen nicht zu Ende.
pub fn then(repeat: Repeat, list: Option<(usize, usize)>, stream: bool) -> Then {
    match list {
        _ if repeat == Repeat::One => Then::Again,
        Some((current, count)) if !stream && current + 1 < count => Then::Entry(current + 1),
        Some((_, count)) if !stream && repeat == Repeat::All && count > 1 => Then::Entry(0),
        Some((_, count)) if count > 1 => Then::Stop,
        _ if repeat == Repeat::All => Then::Again,
        _ => Then::Stop,
    }
}

/// Die geladene Liste.
pub struct Playlist {
    pub entries: Vec<Entry>,
    /// Gruppen in der Reihenfolge ihres ersten Auftretens.
    pub groups: Vec<String>,
    /// Titel und Gruppe jedes Eintrags in Kleinbuchstaben, zum Suchen.
    keys: Vec<String>,
    pub current: usize,
    /// Aus ausgewählten Dateien entstanden, nicht aus einer Liste: keine Sender.
    pub from_files: bool,
}

impl Playlist {
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut groups: Vec<String> = Vec::new();
        let mut known = std::collections::HashSet::new();
        for e in entries.iter().filter(|e| !e.group.is_empty()) {
            if known.insert(e.group.clone()) {
                groups.push(e.group.clone());
            }
        }
        let keys = entries.iter().map(|e| format!("{} {}", e.title, e.group).to_lowercase()).collect();
        Playlist { entries, groups, keys, current: 0, from_files: false }
    }

    /// Der Eintrag `delta` Plätze weiter, am Ende wieder von vorne.
    pub fn neighbour(&self, delta: isize) -> usize {
        let count = self.entries.len() as isize;
        (self.current as isize + delta).rem_euclid(count.max(1)) as usize
    }

    /// Einträge der Gruppe, in denen alle Suchwörter vorkommen.
    pub fn matches(&self, search: &str, group: Option<usize>) -> Vec<usize> {
        let search = search.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let group = group.and_then(|i| self.groups.get(i));
        (0..self.entries.len())
            .filter(|&i| group.is_none_or(|g| self.entries[i].group == *g))
            .filter(|&i| words.iter().all(|w| self.keys[i].contains(w)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unfinished_streams_are_live() {
        let running = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nsegment.ts\n";
        assert!(is_live(running));
        assert!(!is_live(&format!("{running}#EXT-X-ENDLIST\n")));
        let choice = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nlow/index.m3u8\n";
        assert!(!is_live(choice));
        let variant = first_variant(choice, "http://host/a/master.m3u8");
        assert_eq!(variant.as_deref(), Some("http://host/a/low/index.m3u8"));
        assert_eq!(first_variant(running, "http://host/a.m3u8"), None);
    }

    const CHANNELS: &str = "#EXTM3U url-tvg=\"http://host/epg.xml\"\r\n\
        #EXTINF:-1 tvg-id=\"a\" tvg-name=\"One, two\" tvg-logo=\"/logo/a.png\" group-title=\"DE · Öffentlich\",Das Erste HD\r\n\
        http://host:5173/api/live/a.m3u8\r\n\
        #EXTINF:-1 group-title=\"Sport\" hbbtv=\"http://a.de/x?b=1,2\" hbbtv-triplet=\"1.2.3\",Sport 1\r\n\
        /live/b.m3u8\r\n\
        c.ts?x=1\r\n";

    fn list(text: &str, base: &str) -> Vec<Entry> {
        match parse(text, base) {
            Content::List { entries, .. } => entries,
            Content::Stream => panic!("taken for a stream"),
        }
    }

    #[test]
    fn channel_list_with_groups_and_relative_addresses() {
        let e = list(CHANNELS, "http://host:5173/api/playlist.m3u?token=1/2");
        assert_eq!(e.len(), 3);
        assert_eq!((e[0].title.as_str(), e[0].group.as_str()), ("Das Erste HD", "DE · Öffentlich"));
        assert_eq!(e[1].location, "http://host:5173/live/b.m3u8");
        assert_eq!((e[1].title.as_str(), e[1].hbbtv.as_str()), ("Sport 1", "http://a.de/x?b=1,2"));
        assert_eq!((e[0].triplet.as_str(), e[1].triplet.as_str()), ("", "1.2.3"));
        assert_eq!((e[0].id.as_str(), e[0].logo.as_str()), ("a", "http://host:5173/logo/a.png"));
        assert_eq!((e[1].id.as_str(), e[1].logo.as_str()), ("", ""));
        let Content::List { guide, .. } = parse(CHANNELS, "http://x/l.m3u") else { panic!() };
        assert_eq!(guide.as_deref(), Some("http://host/epg.xml"));
        assert_eq!(e[2].location, "http://host:5173/api/c.ts?x=1");
        assert_eq!((e[2].title.as_str(), e[2].group.as_str()), ("c", ""));
    }

    #[test]
    fn the_best_variant_for_the_screen_is_chosen() {
        let master = "#EXTM3U\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",DEFAULT=YES,URI=\"/audio.m3u8\"\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"low\",URI=\"/low.m3u8\"\n\
            #EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=9,BANDWIDTH=2,CODECS=\"mp4a.40.5,avc1.64\",RESOLUTION=640x360,AUDIO=\"low\"\n\
            small.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=8,CODECS=\"mp4a.40.5,avc1.64\",RESOLUTION=1920x1080,AUDIO=\"a\"\n\
            big.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=5,CODECS=\"avc1.64\",RESOLUTION=1920x1080,AUDIO=\"a\"\n\
            medium.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=20,CODECS=\"hvc1.1\",RESOLUTION=3840x2160,AUDIO=\"a\"\n\
            huge.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"mp4a.40.5\",AUDIO=\"a\"\n\
            /audio.m3u8\n\
            #EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=1,URI=\"keys.m3u8\"\n";
        let chosen = best_variant(master, "http://host/live/x.m3u8", 1440).unwrap();
        let lines: Vec<&str> = chosen.lines().collect();
        assert_eq!(lines.len(), 4, "{chosen}");
        assert!(lines[1].ends_with("URI=\"http://host/audio.m3u8\""));
        assert_eq!(lines[3], "http://host/live/big.m3u8");
        // Ein 4K-Bildschirm bekommt die größte, ein winziger die kleinste.
        let last = |height| best_variant(master, "http://host/x.m3u8", height).unwrap();
        assert!(last(2160).ends_with("/huge.m3u8\n"));
        assert!(last(200).ends_with("/small.m3u8\n"));
        // Gibt es nichts zu wählen, bleibt der Stream, wie er ist.
        let plain = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=640x360\nv.m3u8\n";
        assert!(best_variant(plain, "http://host/x.m3u8", 1080).is_none());
    }

    #[test]
    fn a_stream_is_left_to_vlc() {
        let hls = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nsegment.ts\n";
        assert!(matches!(parse(hls, "http://host/live.m3u8"), Content::Stream));
    }

    #[test]
    fn files_in_a_local_list_are_found_next_to_it() {
        let e = list("song.mp3\n", r"C:\Music\mix.m3u");
        assert_eq!(e[0].location, r"C:\Music\song.mp3");
        assert!(is_url("rtsp://camera/1") && !is_url(r"C:\film.mkv"));
    }

    #[test]
    fn repeat_decides_what_follows() {
        use Repeat::{All, Off, One};
        assert_eq!(then(Off, None, false), Then::Stop);
        assert_eq!(then(One, None, false), Then::Again);
        assert_eq!(then(All, None, false), Then::Again);
        assert_eq!(then(Off, Some((0, 3)), false), Then::Entry(1));
        assert_eq!(then(Off, Some((2, 3)), false), Then::Stop);
        assert_eq!(then(All, Some((2, 3)), false), Then::Entry(0));
        assert_eq!(then(All, Some((0, 1)), false), Then::Again);
        assert_eq!(then(One, Some((1, 3)), false), Then::Again);
        // Ein Sender, der abreißt, führt nicht zum nächsten.
        assert_eq!(then(All, Some((1, 3)), true), Then::Stop);
    }

    #[test]
    fn several_files_become_a_list_in_the_order_of_their_numbers() {
        let files = ["10 End.mp3", "2 Middle.mp3", "1 Start.flac"];
        let entries = from_files(files.map(|f| Path::new(r"C:\Music").join(f)).to_vec());
        let titles: Vec<&str> = entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["1 Start", "2 Middle", "10 End"]);
        assert_eq!(entries[0].location, r"C:\Music\1 Start.flac");
    }

    #[test]
    fn search_and_group_narrow_the_list() {
        let playlist = Playlist::new(list(CHANNELS, "http://host/l.m3u"));
        assert_eq!(playlist.groups, ["DE · Öffentlich", "Sport"]);
        assert_eq!(playlist.matches("erste öffent", None), [0]);
        assert_eq!(playlist.matches("", Some(1)), [1]);
        assert_eq!(playlist.neighbour(-1), 2);
    }
}
