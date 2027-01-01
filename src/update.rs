//! Neue Version suchen und einspielen. Beides nur auf Wunsch: Von selbst fragt der Player
//! nirgends nach.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::{platform, playlist};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Für alle, die das Setup nicht aus dem Player heraus starten können.
pub const PAGE: &str = "https://github.com/giacomo/ambiplayer/releases/latest";

const LATEST: &str = "https://api.github.com/repos/giacomo/ambiplayer/releases/latest";
/// Nur von hier wird etwas geladen und gestartet.
const DOWNLOADS: &str = "https://github.com/giacomo/ambiplayer/releases/download/";

/// Wie weit es ist; die Einstellungen zeigen es an.
#[derive(Default)]
pub enum Update {
    #[default]
    Idle,
    Checking,
    Current,
    Found(Release),
    Loading,
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Fehlt, wenn der Player sich nicht selbst erneuern kann.
    pub setup: Option<Setup>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    url: String,
    sha256: String,
}

/// Quelle der Auskunft und erlaubter Anfang der Downloads.
fn source() -> (String, String) {
    // Nur Testbauten lassen sich auf einen eigenen Server umlenken.
    #[cfg(debug_assertions)]
    if let Ok(feed) = std::env::var("AMBIPLAYER_UPDATE_FEED") {
        let folder = feed.rsplit_once('/').map_or_else(String::new, |(a, _)| format!("{a}/"));
        return (feed, folder);
    }
    (LATEST.to_owned(), DOWNLOADS.to_owned())
}

fn request(url: &str, wait: Duration) -> Result<ureq::http::Response<ureq::Body>, String> {
    let request = playlist::agent_waiting(wait).get(url);
    let request = request.header("User-Agent", format!("AmbiPlayer/{VERSION}"));
    request.call().map_err(|e| e.to_string())
}

/// Fragt nach der neuesten Version; `None`, wenn es keine neuere gibt. Blockiert.
pub fn check() -> Result<Option<Release>, String> {
    let (feed, downloads) = source();
    let mut response = request(&feed, Duration::from_secs(20))?;
    let body = response.body_mut().with_config().limit(1 << 20).read_to_string();
    let release = read(&body.map_err(|e| e.to_string())?, VERSION, &downloads)?;
    // Ohne Installation, etwa aus dem Zip, gibt es nichts, was das Setup ersetzen dürfte.
    Ok(release.map(|r| Release { setup: r.setup.filter(|_| installed()), ..r }))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.').map(|p| p.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Liest die Antwort von GitHub.
fn read(json: &str, current: &str, downloads: &str) -> Result<Option<Release>, String> {
    let release: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().ok_or("no release found")?;
    let latest = numbers(tag).ok_or_else(|| format!("unknown version {tag}"))?;
    if numbers(current).is_some_and(|current| latest <= current) {
        return Ok(None);
    }
    let [major, minor, patch] = latest;
    let version = format!("{major}.{minor}.{patch}");
    let name = format!("AmbiPlayer-{version}-setup.exe");
    let mut assets = release["assets"].as_array().into_iter().flatten();
    let setup = assets.find(|a| a["name"] == name.as_str()).and_then(|asset| {
        let url = asset["browser_download_url"].as_str()?.to_owned();
        // Ohne Prüfsumme wird nichts gestartet.
        let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        url.starts_with(downloads).then_some(Setup { url, sha256 })
    });
    Ok(Some(Release { version, setup }))
}

/// Liegt neben dem Programm der Deinstaller, hat es das Setup dorthin gelegt.
fn installed() -> bool {
    let program = std::env::current_exe().ok();
    program.as_deref().and_then(Path::parent).is_some_and(|d| d.join("unins000.exe").is_file())
}

/// Lädt das Setup und prüft es. Blockiert.
pub fn download(setup: &Setup, version: &str) -> Result<PathBuf, String> {
    let mut response = request(&setup.url, Duration::from_secs(600))?;
    let bytes = response.body_mut().with_config().limit(200 << 20).read_to_vec();
    let bytes = bytes.map_err(|e| e.to_string())?;
    if platform::sha256(&bytes).as_deref() != Some(setup.sha256.as_str()) {
        return Err("the checksum of the download does not match".to_owned());
    }
    let folder = std::env::temp_dir().join("AmbiPlayer-update");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(format!("AmbiPlayer-{version}-setup.exe"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Startet das Setup, das den Player ersetzt und danach wieder öffnet. Der Player muss sich
/// gleich darauf beenden.
pub fn install(setup: &Path) -> Result<(), String> {
    let arguments = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/relaunch=1"];
    Command::new(setup).args(arguments).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, asset: &str, url: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","assets":[{{"name":"{asset}","browser_download_url":"{url}",
                "digest":{digest}}}]}}"#
        )
    }

    #[test]
    fn only_a_newer_version_counts() {
        for (tag, newer) in [("v0.7.0", true), ("v0.10.0", true), ("v0.6.1", false), ("v0.5.9", false)]
        {
            let json = answer(tag, "other", "https://a.de", "null");
            assert_eq!(read(&json, "0.6.1", DOWNLOADS).unwrap().is_some(), newer, "{tag}");
        }
        assert!(read("{}", "0.6.1", DOWNLOADS).is_err());
        assert!(read(&answer("nightly", "a", "b", "null"), "0.6.1", DOWNLOADS).is_err());
    }

    #[test]
    fn a_setup_needs_its_checksum_and_our_address() {
        let name = "AmbiPlayer-0.7.0-setup.exe";
        let ours = format!("{DOWNLOADS}v0.7.0/{name}");
        let setup = |url: &str, digest: &str| {
            let json = answer("v0.7.0", name, url, digest);
            read(&json, "0.6.1", DOWNLOADS).unwrap().unwrap().setup
        };
        assert_eq!(
            setup(&ours, "\"sha256:AB12\""),
            Some(Setup { url: ours.clone(), sha256: "ab12".to_owned() })
        );
        assert_eq!(setup(&ours, "null"), None);
        assert_eq!(setup("https://evil.example/AmbiPlayer-0.7.0-setup.exe", "\"sha256:ab12\""), None);
    }
}
