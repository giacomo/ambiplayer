<img src="assets/icon.png" width="112" align="right" alt="AmbiPlayer icon">

# AmbiPlayer

**A lightweight video player for Windows that turns your other monitors into ambient lighting.**

![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6)
![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange)
![Requires VLC 3 (64-bit)](https://img.shields.io/badge/requires-VLC%203%20(64--bit)-ff8800)
[![License: GPL v3 or later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

Watch a video fullscreen on one display and AmbiPlayer blacks out all the others, then lets the
colours at the edge of the picture glow softly into them. Think of LED backlighting behind a TV,
rendered on the monitors you already own. Or spread the film itself across several of them.

![AmbiPlayer on a four-monitor desk: ambilight, black, and one film spread across the screens](docs/demo.gif)

<sub>Screen capture of all four monitors, arranged as they stand. Film: *Big Buck Bunny*,
© Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).</sub>

[![Download for Windows](https://img.shields.io/badge/Download%20for-Windows-0078D6?style=for-the-badge)](https://github.com/giacomo/ambiplayer/releases/latest)

Ready to run, no build needed. See [Getting started](#getting-started), or watch the longer video on
the [website](https://giacomo.github.io/ambiplayer/).

## Features

- **Multi-monitor ambilight.** Each secondary screen is lit from the side facing the video, with
  a smooth falloff into black. Developed on a four-monitor setup.
- **Three modes for the other screens.** Ambilight, plain black, or off (left as they are).
- **Music with a visualizer.** MP3, FLAC, WAV, M4A, Opus and other songs play with a spectrum
  that moves to the sound, on one screen or spread over several, with the ambilight following it.
- **Playlists and live TV.** Opens M3U and M3U8 lists from a file or a network address, with a
  searchable list sorted into groups, channel switching from the keyboard, and single streams.
- **HbbTV (early).** The red button of smart TVs: a broadcaster's portal opens over the running
  channel, and videos from its media library play in AmbiPlayer itself.
- **Cinema mode.** Fills the black bars around the picture on the video screen with the same
  light, also bars that are part of the film. A bar with subtitles in it stays dark, along with the
  screen next to it. Station logos and song titles off the centre stay visible
  on the lit bar. A slider sets how bright the bars are; those screens follow it.
- **One film across several screens.** Alternatively, spread the picture over your monitors like
  a video wall: undistorted, stretched to a perfect fit or as a panorama, optionally without the
  film's black bars. The remaining screens keep their ambilight.
- **Custom monitor arrangement.** Drag the screens to where they physically stand on your desk,
  independently of the Windows display settings. Each monitor shows its number and a test light
  while you do it.
- **Plays what VLC plays.** MKV, MP4, AVI, WebM and many more, with audio track and subtitle
  selection.
- **Black bar detection.** Letterboxed films light the room with the picture, not with the black
  bars, even when subtitles sit inside them. A screen next to a bar stays dark, unless cinema
  mode lights the bar or the bar is cut off the spread film.
- **English and German.** The interface is English by default; switch the language in the
  settings.
- **Stays out of the way.** Controls and mouse pointer hide after 5 seconds in fullscreen, and
  the other screens are released as soon as you switch to another program.

## Requirements

- Windows (developed and tested on Windows 11)
- A graphics card with DirectX 12 support
- [VLC media player](https://www.videolan.org/) 3.x, **64-bit**. AmbiPlayer uses its
  `libvlc.dll` for decoding and audio output.
- For HbbTV: the Microsoft Edge WebView2 runtime (part of Windows 11)
- To build from source: [Rust](https://rustup.rs/) 1.95 or newer with the MSVC toolchain

## Getting started

### Download

1. Install [VLC media player](https://www.videolan.org/) 3.x, **64-bit**, if you do not have it.
2. Get the `setup.exe` from the [latest release](https://github.com/giacomo/ambiplayer/releases/latest)
   and run it. It installs for your user only, without administrator rights. If you prefer not to
   install anything, take the `windows-x64.zip`, unzip it anywhere and start `AmbiPlayer.exe`.
3. Neither is code-signed, so Windows SmartScreen may warn you: choose **More info**, then
   **Run anyway**.

Then open a video with the **Open** button or drag a file onto the window, and press
<kbd>F</kbd> for fullscreen. Several files opened or dropped together play one after another, sorted
by name. **Address** (<kbd>U</kbd>) opens a stream or a playlist from the network.

### Opening files from Explorer

The setup adds AmbiPlayer to **Open with** and, unless you untick it, **Play with AmbiPlayer** to
the right-click menu of videos and songs (on Windows 11 under **Show more options**). Files opened
this way go to the player that is already running, and several selected ones become one list.

To open them with <kbd>Enter</kbd> or a double-click, choose AmbiPlayer as the default for the file
types in the Windows settings under **Apps → Default apps**. Windows leaves that choice to you; no
installer can make it.

### Updating

Open the settings (<kbd>E</kbd>) and click **Check for updates**. If there is a newer version,
**Install and restart** downloads its setup, checks it against the SHA-256 that GitHub lists for it,
installs it and opens AmbiPlayer again. The zip version opens the download page instead. AmbiPlayer
never looks for updates on its own.

### Build from source

```powershell
git clone https://github.com/giacomo/ambiplayer.git
cd ambiplayer
cargo build --release
.\target\release\ambiplayer.exe
```

### Command line

```
ambiplayer.exe [FILES or ADDRESS] [--fullscreen] [--mute] [--settings] [--focus]
```

| Option | Effect |
|---|---|
| `--fullscreen` | Start in fullscreen |
| `--mute` | Start muted |
| `--settings` | Open the settings screen on start |
| `--focus` | Switch focus mode, in the running player if there is one |

## Controls

| Input | Action |
|---|---|
| <kbd>O</kbd> or drag and drop | Open videos or songs; several at once become a list |
| <kbd>F</kbd> or double-click | Toggle fullscreen |
| <kbd>Space</kbd> | Play / pause |
| <kbd>←</kbd> <kbd>→</kbd> | Seek 5 seconds |
| <kbd>Page Down</kbd> / <kbd>Page Up</kbd> | With a list: next / previous entry. Otherwise: seek 1 minute back / forward |
| <kbd>U</kbd> | Open an address |
| <kbd>R</kbd> | HbbTV page of the channel, if it has one |
| <kbd>I</kbd> | Show or hide the channel and programme card |
| <kbd>L</kbd> | Show the list; type to search, <kbd>↑</kbd> <kbd>↓</kbd> and <kbd>Enter</kbd> to choose |
| <kbd>↑</kbd> <kbd>↓</kbd> | Volume |
| <kbd>M</kbd> | Mute |
| <kbd>W</kbd> | Repeat on / off. With a list: off → whole list → this entry |
| <kbd>A</kbd> | Other screens: ambilight → black → off |
| <kbd>C</kbd> | Cinema mode: light the black bars on the video screen |
| <kbd>S</kbd> | Spread the film over several screens |
| <kbd>E</kbd> | Settings |
| <kbd>Esc</kbd> | Leave settings or fullscreen |

A live HLS stream has no seek bar, as it would always stand at its end.

Audio tracks and subtitles are selected in the control bar. The player always starts at 100 %
volume.

## Playlists and live TV

Open an `.m3u` or `.m3u8` file, drop it onto the window, or enter its address with **Address**
(<kbd>U</kbd>). A list of channels or songs appears on the left: type to search, pick a group, and
press <kbd>Enter</kbd> or click to play. <kbd>Page Up</kbd> and <kbd>Page Down</kbd> switch to the
neighbouring entry, also in fullscreen. The address and the last entry are remembered.

A stream that does not start is tried again a few times. Of the qualities a stream offers, the
best one that fits your screens is played; VLC 3 on its own tends to stay at a low one and can go
silent when switching. So a connection too slow for that quality will stutter. Files in a list play one after another;
live streams stay until you switch.

Channel logos are shown from the addresses in the list, so they are fetched from whatever servers
it names. Logos are kept on disk for 30 days and the guide for up to 3 hours, in
`%LOCALAPPDATA%\AmbiPlayer\cache`; the folder can be deleted at any time. If the list names a programme guide (`url-tvg`, XMLTV, also gzipped), the list shows what
is on, and switching brings up a card with the current and the next programme; <kbd>I</kbd> shows
it again.

## HbbTV

Many broadcasters offer a portal for smart TVs with their media library and programme guide. A TV
gets its address from the broadcast signal; internet streams do not carry it, so the playlist has
to name it:

```
#EXTINF:-1 hbbtv="http://hbbtv.example.org/start",Channel
https://example.org/live.m3u8
```

Some pages need to know which channel they belong to. A TV reads that from the broadcast signal,
here the playlist can name it: `hbbtv-triplet="onid.tsid.sid"`, the channel's DVB identifiers.

Once such a channel is running and its page has answered, the page starts by itself, as on a TV,
once neither the channel list nor the channel card is on screen. When it has loaded, the four
coloured keys of the remote appear as buttons in the control bar; while the channel list is open
they are gone. The page waits unseen or shows its hint; the red button or <kbd>R</kbd> opens its
menu. As on a TV, the page gets the keys it has asked for, and always the coloured ones; many pages
ask for the arrows, which then no longer change the volume. All other keys stay with the player.
Once you have used the page, it gets the arrow keys in any case. Move through it with the arrow
keys, <kbd>Enter</kbd> and <kbd>Backspace</kbd> (back). <kbd>R</kbd> <kbd>G</kbd> <kbd>Y</kbd>
<kbd>B</kbd> are the same keys on the keyboard. Digits are passed on too. There is never anything to
close: <kbd>Esc</kbd> puts away a page you have called up, which then starts over and waits unseen
again (with `autostart=0` it stays closed until you press the red button). The mouse does not reach
the page. The page sits above the control bar, which keeps its buttons but leaves out the seek bar.
In full screen the bar comes up when you move the mouse, and the page shrinks for as long as it is
there. While the channel list, the address field or a menu of the bar is open, the page steps aside.
A video started there is handed to the player and takes the place of the live channel until it is
stopped. Pages that use HTML5 video hand over their DASH and HLS streams the same way. Intros and
ads stay in the page: the channel pauses as long as the page itself can be heard, and the ambilight
takes its colours from the page while such a video fills it.

To decide whether to show the button, AmbiPlayer requests the page every time such a channel starts,
and then runs it, including whatever tracking it does, so the broadcaster sees your IP address even
if you never open its menu. To start pages only with the button, set `autostart=0` in `settings.txt`
while the player is closed. Cookies and other data of the pages are kept in
`%LOCALAPPDATA%\AmbiPlayer\cache\hbbtv`.

Browsers keep some features, such as service workers or the clipboard, for HTTPS pages. If a page
of your own in the local network is served over plain HTTP and needs them, name its address in
`settings.txt` while the player is closed, one line per address:

```
secure=http://box.lan:8080
```

HbbTV pages from that address then run as a secure context. The connection stays unencrypted, so
only do this for a server and a network you trust.

If a page needs something that only you can supply, name a script of your own the same way:
`script=C:\path\to\script.js`. It runs in every HbbTV page before the page's own scripts, with
the same rights as they have.

## One film across several screens

Open **Screens** in the control bar and tick the monitors that should show the picture, or press
<kbd>S</kbd> to use all monitors standing next to the video screen. This takes effect in
fullscreen. The screens you did not tick keep following the ambilight / black / off setting.

Three ways to map the picture, chosen in the same menu:

- **Keep proportions** (default) never distorts. The **Fill the screens** slider decides between showing
  the whole picture (left) and using every selected screen completely (right). A wide row of
  monitors is much wider than a film, so filling it cuts off a good part of the top and bottom,
  including subtitles.
- **Perfect fit** shows the whole picture across the chosen screens and fills each of
  them. Nothing is cut off; the picture is stretched to the shape of the screen arrangement.
- **Panorama** also shows the whole picture on the full screens, but stretches the middle less and
  the edges more, so faces on the video screen keep a more natural shape.

Many films carry black bars in the picture itself. **Remove black bars** cuts them off before
spreading, so a cinema-format film matches a wide row of monitors much better. Subtitles placed
inside the bars are cut off with them. The bars are removed after about two seconds, and content
that appears in them brings them back at once.

Monitors differ in pixel density, so the picture is mapped using the physical size each monitor
reports. A monitor that reports none is assumed to have the density of the main screen.

## Setting up your monitors

Windows' idea of your display layout often differs from how the screens really stand. Press
<kbd>E</kbd> (or **Settings**) and drag each monitor to its real position; they snap to each
other's edges. Nothing changes in Windows itself.

The same screen offers sliders for the brightness and reach of the light, the mode of the other
screens and the choice of language. Click a monitor there to tune it on its own: **Light
strength** (relative to the general brightness, 0 % leaves it dark) and **Light from**, the edge
of the film it takes its colours from. *Auto* follows the arrangement. Settings are saved to `%APPDATA%\AmbiPlayer\settings.txt`. Set the environment variable
`AMBIPLAYER_CONFIG` to use a different file.

## Focus mode

While nothing is playing, click the AmbiPlayer icon next to the clock: the other screens turn
completely black, their taskbars included, and AmbiPlayer itself disappears, also from the taskbar,
so you can work in any program on the remaining one. (Windows puts new icons behind the **^** arrow
at first; drag it next to the clock to keep it in view.) Another click brings the player back and
ends focus mode, and so does a double-click on a black screen. A right-click on the icon offers the
same as a menu entry. Which screens go black is set in the settings screen (click a monitor, tick
**Black in focus mode**); without any tick, every screen except the player's does. While something
is playing or paused, there is no focus mode.

## How it works

1. **libVLC** decodes the video into memory through its video callbacks and handles audio.
2. The frame is drawn with **wgpu** (DirectX 12); the controls are built with **egui**.
3. The picture is reduced to a small colour map, black bars are cropped and changes are smoothed
   over time.
4. For every secondary monitor, the light arriving from the edges of the picture is calculated on
   a coarse grid, based on where that monitor sits in your arrangement. A shader scales it up and
   applies the falloff in a borderless window covering that screen.
5. When the film is spread, each of those windows instead shows the part of the frame that belongs
   to its place in the arrangement.

AmbiPlayer looks for VLC in this order: a `vlc` folder next to the executable, the executable's
folder, the `VLC_DIR` environment variable, then the installed version.

## Project layout

| File | Responsibility |
|---|---|
| `src/app.rs` | Windows, input and application flow |
| `src/vlc.rs` | libVLC bindings and frame handover |
| `src/ambient.rs` | Colour analysis and light calculation |
| `src/visualizer.rs` | Spectrum picture for songs |
| `src/playlist.rs`, `src/playlist_ui.rs` | Playlists: reading them and the list on screen |
| `src/guide.rs`, `src/logos.rs`, `src/cache.rs` | Programme guide, channel logos and their disk cache |
| `src/hbbtv.rs`, `src/hbbtv.js` | HbbTV pages in WebView2 and what they expect of a TV |
| `src/layout.rs` | Monitor arrangement and saved settings |
| `src/gpu.rs`, `src/shader.wgsl` | Rendering |
| `src/ui.rs`, `src/settings_ui.rs` | Control bar and settings screen |
| `src/i18n.rs` | Interface texts (English, German) |
| `src/platform.rs` | Windows-specific helpers |
| `build.rs`, `assets/` | Application icon and the script that draws it |
| `scripts/`, `installer/`, `release.cmd` | Packaging, the setup and publishing releases |

Run the tests with `cargo test`.

## Making a release

```powershell
.\release patch      # 0.1.0 -> 0.1.1
.\release minor      # 0.1.0 -> 0.2.0
.\release major      # 0.1.0 -> 1.0.0
.\release 0.2.5      # exactly this version
```

One command raises the version number, runs the tests, builds, commits, tags and pushes. The
[release workflow](.github/workflows/release.yml) then builds the files from the tag and publishes
the GitHub release with the changes since the previous one. The command needs a clean `main` branch,
Python 3.9 or newer and Inno Setup. Add `--dry-run` to try it without committing or publishing
anything.

To only build the zip and the setup into `target/dist/`, run `python scripts/package.py`. The
setup needs [Inno Setup](https://jrsoftware.org/isinfo.php) 6
(`winget install JRSoftware.InnoSetup`). The executable needs no Visual C++ runtime, and the license
and the notices of all used libraries are included.

## Code signing policy

Releases are **not signed yet**; we are preparing an application to SignPath Foundation. Once it is
accepted: free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

- **Committers and reviewers:** [giacomo](https://github.com/giacomo). Changes by others are
  reviewed before they are merged.
- **Approvers:** [giacomo](https://github.com/giacomo). Every signing request is approved by hand.
- **Builds:** the release files are built by GitHub Actions from the tagged source.

### Privacy

AmbiPlayer collects no data and has no telemetry. It connects to other computers only for what you
open or ask for:

- GitHub, when you click **Check for updates** in the settings, and to download the setup when you
  click **Install and restart**
  ([GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)),
- the streams and playlists whose address or list you open,
- the programme guide and the channel logos such a list names,
- for a channel with an HbbTV address, the broadcaster's page. The address is contacted when the
  channel plays, and the page then loads by itself. With `autostart=0` in
  `%APPDATA%\AmbiPlayer\settings.txt` it opens only when you ask; the address is still contacted.

Those servers have their own privacy policies, as does the Microsoft Edge WebView2 runtime that
shows HbbTV pages ([Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement)).

## Known limitations

- Windows only. macOS and Linux are not supported yet.
- Spreading a film over monitors of different heights cannot line up perfectly in every mode:
  perfect fit and panorama show small steps at the seams.
- HbbTV has been tried on some real channels. Other pages may not work, and copy-protected
  videos will not play.
- Some pages take an address with a bare IP for a developer setup and do not start their videos.
  If a page comes through a proxy, name it by host in the playlist.
- Pausing or rewinding the running programme with the broadcaster's own HbbTV bar can show a black
  picture. Close the page with <kbd>Esc</kbd> and pause in the player instead.
- Some media libraries start in a lower quality. HD is then chosen in the settings of their video
  and may have to be chosen again the next time.
- HDR video has not been tested and may look washed out.
- 4K playback can use more than 1 GB of memory.
- The NVIDIA app may mistake the fullscreen windows for a game and show its overlay hint. You can
  turn that notification off in the NVIDIA overlay settings.

## Contributing

Contributions are welcome, whether it is a bug report, an idea or a pull request. Testing on other
monitor setups is especially helpful.

1. Open an issue first if you plan a larger change.
2. Keep pull requests focused and make sure `cargo test` passes.
3. New interface texts go into `src/i18n.rs`, in every language.

By contributing you agree that your work is licensed under the same terms as the project.

## License

Copyright (C) 2026 Giacomo Barbalinardo

AmbiPlayer is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. It is distributed without any warranty. See
[LICENSE](LICENSE) for the full text.

If you distribute a modified version, you have to make its source code available under the same
license.
