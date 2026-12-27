//! Programmführer im XMLTV-Format: was läuft gerade, was kommt danach.

use std::collections::HashMap;
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{cache, playlist};

/// Grenze für die entpackte Datei.
const LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Debug)]
pub struct Programme {
    /// Sekunden seit 1970, UTC.
    pub start: i64,
    pub stop: i64,
    pub title: String,
}

impl Programme {
    /// Schon gelaufener Anteil, 0..1.
    pub fn progress(&self, now: i64) -> f32 {
        ((now - self.start) as f32 / (self.stop - self.start).max(1) as f32).clamp(0.0, 1.0)
    }
}

#[derive(Default, Debug)]
pub struct Guide {
    /// Je Sender-Kennung die Sendungen, nach Beginn sortiert.
    channels: HashMap<String, Vec<Programme>>,
    /// Anzeigename in Kleinbuchstaben zur Kennung.
    names: HashMap<String, String>,
}

impl Guide {
    /// Laufende und folgende Sendung. Gesucht wird nach Kennung, sonst nach dem Namen.
    pub fn at(&self, id: &str, name: &str, now: i64) -> (Option<&Programme>, Option<&Programme>) {
        let list = self.channels.get(id).or_else(|| {
            let id = self.names.get(&name.to_lowercase())?;
            self.channels.get(id)
        });
        let Some(list) = list else { return (None, None) };
        let after = list.partition_point(|p| p.start <= now);
        let current = after.checked_sub(1).map(|i| &list[i]).filter(|p| now < p.stop);
        (current, list.get(after))
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Uhrzeit wie „20:15“; `offset` ist der Abstand der Ortszeit zu UTC in Sekunden.
pub fn clock(time: i64, offset: i64) -> String {
    let local = (time + offset).rem_euclid(86_400);
    format!("{:02}:{:02}", local / 3600, local / 60 % 60)
}

/// Zeitangabe wie `20261227162000 +0100`.
fn timestamp(text: &str) -> Option<i64> {
    let (digits, zone) = text.trim().split_at_checked(14)?;
    let number = |range: std::ops::Range<usize>| digits.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let (hour, minute, second) = (number(8..10)?, number(10..12)?, number(12..14)?);

    // Tage seit 1970 (Howard Hinnant, „days_from_civil“).
    let year = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era = year.rem_euclid(400) * 365 + year.rem_euclid(400) / 4 - year.rem_euclid(400) / 100;
    let days = year.div_euclid(400) * 146_097 + of_era + of_year - 719_468;

    let zone = zone.trim();
    let offset = match zone.split_at_checked(1) {
        Some((sign @ ("+" | "-"), hhmm)) => {
            let value: i64 = hhmm.parse().ok()?;
            let seconds = (value / 100) * 3600 + (value % 100) * 60;
            if sign == "+" { seconds } else { -seconds }
        }
        _ => 0,
    };
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

pub fn parse(xml: &str) -> Result<Guide, String> {
    // XMLTV nennt meist eine DTD; sie wird nicht nachgeladen.
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let document = roxmltree::Document::parse_with_options(xml, options).map_err(|e| e.to_string())?;
    let mut guide = Guide::default();
    for node in document.root_element().children().filter(|n| n.is_element()) {
        let child = |name| node.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text());
        match node.tag_name().name() {
            "channel" => {
                if let (Some(id), Some(name)) = (node.attribute("id"), child("display-name")) {
                    guide.names.insert(name.trim().to_lowercase(), id.to_owned());
                }
            }
            "programme" => {
                let time = |name| node.attribute(name).and_then(timestamp);
                let (Some(channel), Some(start), Some(stop), Some(title)) =
                    (node.attribute("channel"), time("start"), time("stop"), child("title"))
                else {
                    continue;
                };
                let title = title.trim().to_owned();
                let list = guide.channels.entry(channel.to_owned()).or_default();
                list.push(Programme { start, stop, title });
            }
            _ => {}
        }
    }
    guide.channels.values_mut().for_each(|list| list.sort_by_key(|p| p.start));
    Ok(guide)
}

/// Entpackt bei Bedarf (.xml.gz) und liest.
fn read(bytes: &[u8]) -> Result<Guide, String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return parse(&String::from_utf8_lossy(bytes));
    }
    let mut unpacked = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(LIMIT)
        .read_to_end(&mut unpacked)
        .map_err(|e| e.to_string())?;
    parse(&String::from_utf8_lossy(&unpacked))
}

/// Der gespeicherte Stand einer Adresse und sein Alter.
pub fn cached(location: &str) -> Option<(Guide, Duration)> {
    if !playlist::is_url(location) {
        return None;
    }
    let file = cache::file(location, "xml")?;
    let age = cache::age(&file)?;
    Some((read(&std::fs::read(file).ok()?).ok()?, age))
}

/// Holt den Programmführer und speichert ihn. Blockiert, gehört also in einen eigenen Thread.
pub fn load(location: &str) -> Result<Guide, String> {
    if !playlist::is_url(location) {
        return read(&std::fs::read(location).map_err(|e| e.to_string())?);
    }
    let bytes = playlist::fetch(location, 64 * 1024 * 1024)?;
    let guide = read(&bytes)?;
    // Erst nach dem Lesen, damit eine kaputte Antwort den alten Stand nicht ersetzt.
    if let Some(file) = cache::file(location, "xml") {
        if let Err(e) = cache::write(&file, &bytes) {
            eprintln!("programme guide not saved: {e}");
        }
    }
    Ok(guide)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<?xml version=\"1.0\"?><!DOCTYPE tv SYSTEM \"xmltv.dtd\"><tv>\
        <channel id=\"a.de\"><display-name>Das Erste</display-name></channel>\
        <programme start=\"20261227180000 +0000\" stop=\"20261227190000 +0000\" channel=\"a.de\">\
        <title>Zweite</title></programme>\
        <programme start=\"20261227180000 +0100\" stop=\"20261227180000 +0000\" channel=\"a.de\">\
        <title>Erste</title></programme></tv>";

    #[test]
    fn times_respect_the_zone() {
        assert_eq!(timestamp("19700102000000 +0000"), Some(86_400));
        assert_eq!(timestamp("20261227190000 +0100"), timestamp("20261227180000"));
        assert_eq!(clock(timestamp("20261227181500").unwrap(), 3600), "19:15");
    }

    #[test]
    fn finds_the_running_and_the_next_programme() {
        let guide = parse(XML).unwrap();
        let now = timestamp("20261227173000").unwrap();
        let (current, next) = guide.at("unknown", "das erste", now);
        assert_eq!(current.unwrap().title, "Erste");
        assert_eq!(next.unwrap().title, "Zweite");
        assert!((current.unwrap().progress(now) - 0.5).abs() < 0.01);
        assert!(guide.at("a.de", "", timestamp("20261228000000").unwrap()).0.is_none());
    }
}
