# AmbiPlayer

Ein kleiner Videoplayer für Windows mit Ambilight auf mehreren Monitoren.

Läuft das Video im Vollbild auf einem Bildschirm, werden die übrigen schwarz und das Licht
vom Videorand scheint weich in sie hinein. Abgespielt wird alles, was VLC kann, auch MKV.

## Voraussetzungen

- Windows mit DirectX-12-fähiger Grafikkarte
- [VLC](https://www.videolan.org/) 3.x in der 64-Bit-Version (AmbiPlayer nutzt dessen `libvlc.dll`)
- zum Bauen: Rust 1.95 oder neuer mit MSVC-Toolchain

VLC wird in dieser Reihenfolge gesucht: Ordner `vlc` neben der exe, Ordner der exe,
Umgebungsvariable `VLC_DIR`, die installierte Version.

## Bauen und starten

```
cargo build --release
target\release\ambiplayer.exe [Datei] [--fullscreen] [--mute] [--einstellungen]
```

Tests: `cargo test`

## Bedienung

| Taste | Funktion |
|---|---|
| O, oder Datei ins Fenster ziehen | Video öffnen |
| F oder Doppelklick | Vollbild |
| Leertaste | Pause |
| ← → | 5 Sekunden spulen |
| Bild↓ / Bild↑ | 1 Minute zurück / vor |
| ↑ ↓ | Lautstärke |
| M | stumm |
| A | Ambilight an/aus |
| E | Einstellungen |
| Esc | Einstellungen bzw. Vollbild verlassen |

Tonspur und Untertitel werden unten in der Leiste gewählt. Im Vollbild blenden Leiste und
Mauszeiger nach 5 Sekunden aus. Wechselt man in ein anderes Programm, werden die
Nebenbildschirme wieder frei.

## Monitore anordnen

In den Einstellungen lassen sich die Bildschirme mit der Maus so hinziehen, wie sie wirklich
stehen, unabhängig von der Anordnung in Windows. Solange die Einstellungen offen sind, zeigt
jeder Bildschirm seine Nummer und ein Testlicht (links rot, rechts blau, oben grün, unten gelb).

Dort werden auch Helligkeit und Reichweite des Lichts eingestellt. Gespeichert wird in
`%APPDATA%\AmbiPlayer\einstellungen.txt`.

## Bekannte Einschränkungen

- HDR-Videos sind nicht getestet und könnten blass wirken.
- Die NVIDIA-App kann die Vollbildfenster für ein Spiel halten und ihren Overlay-Hinweis zeigen.
  Er lässt sich in den Benachrichtigungen des NVIDIA-Overlays abschalten.
