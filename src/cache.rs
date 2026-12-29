//! Zwischenspeicher auf der Platte für Senderlogos und Programmführer.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Liegt nicht im wandernden Profil. Mit `AMBIPLAYER_CONFIG` neben den Einstellungen,
/// damit Tests den echten Speicher nicht anfassen.
pub(crate) fn folder() -> Option<PathBuf> {
    if let Some(config) = std::env::var_os("AMBIPLAYER_CONFIG") {
        return Some(PathBuf::from(config).with_file_name("cache"));
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("AmbiPlayer").join("cache"))
}

/// FNV-1a: bleibt über Programmversionen hinweg gleich.
fn hash(text: &str) -> u64 {
    text.bytes()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Die Datei zu einer Adresse, ob sie schon da ist oder nicht.
pub fn file(address: &str, extension: &str) -> Option<PathBuf> {
    Some(folder()?.join(format!("{:016x}.{extension}", hash(address))))
}

/// Alter einer gespeicherten Datei; `None`, wenn es sie nicht gibt.
pub fn age(path: &Path) -> Option<Duration> {
    let written = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(written.elapsed().unwrap_or_default())
}

/// Schreibt erst daneben und benennt dann um, damit nie eine halbe Datei gelesen wird.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let unfinished = path.with_extension("tmp");
    std::fs::write(&unfinished, bytes)?;
    std::fs::rename(unfinished, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stable_and_files_complete() {
        assert_eq!(hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
        let path = std::env::temp_dir().join(format!("ambiplayer-cache-test-{}", std::process::id()));
        let file = path.join("x.bin");
        write(&file, b"one").unwrap();
        write(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert!(age(&file).unwrap() < Duration::from_secs(60));
        std::fs::remove_dir_all(path).unwrap();
    }
}
