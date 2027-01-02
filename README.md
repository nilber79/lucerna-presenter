# Lucerna Presenter

Presentation software for live events: song lyrics, slides, videos, web pages, timers and stage screens, on as many displays as you have. It is made for churches first and useful for any event that puts words and pictures on a screen. *Lucerna* is Latin for "lamp".

It is a native app for Windows, macOS and Linux, written in Rust with [GPUI](https://github.com/zed-industries/gpui). It is free and always will be.

**[Download Lucerna](https://github.com/nilber79/lucerna-presenter/releases/latest)** and try it at your next rehearsal. The [documentation](https://nilber79.github.io/lucerna-presenter/documentation/) shows how, from the first install to a full service.

| System | Download |
| --- | --- |
| Windows 10 and 11 | Installer (`-setup.exe`) |
| Ubuntu 24.04, Debian 13 and newer | Package (`.deb`) |
| macOS 12 and newer, Apple processors | Disk image (`.dmg`) |

Windows has been used and tested the most. The downloads aren't signed yet, so Windows and macOS may warn about an unknown publisher; the [release notes](https://github.com/nilber79/lucerna-presenter/releases/latest) say what to do then.

**Lucerna is still actively developed.** New versions come out often, and some basic features may still move or change. Your songs and runs of show open in newer versions. If something breaks or confuses you, please [open an issue](https://github.com/nilber79/lucerna-presenter/issues).

## What it does

- **Run of show.** Songs, presentations, playlists, headings and actions in one list. Click a slide to show it.
- **Outputs.** Any number of screens, each with its own layout: the slides, a stage screen with the current and next words, a clock, a timer, or a layout you design. Looks switch every output at once.
- **Slides.** A slide editor with text, pictures, shapes, templates, alignment, layers and entrances.
- **Songs.** Parts, arrangements, credits and lines per slide, made from words you type, paste or find online. 258 hymns in the public domain come with it.
- **Media.** Video, pictures, music, cameras, screen capture, web pages and playlists, with a sound mixer that sends to any device.
- **Scripture, if you want it.** Get a free translation or add your own file, type a reference and show it.
- **Overlays and messages.** Logos, lower thirds and running credits over any screen; notes to the stage alone.
- **Calendar.** Events that repeat and start a run of show, music or any action by themselves.
- **Import.** ProPresenter, EasyWorship, OpenLP, OpenSong, FreeShow, ChordPro, PowerPoint, PDF and more.
- **Control.** A phone remote, a stage screen in any browser, an API over HTTP, WebSocket and OSC, keyboard shortcuts, timers and automatic actions. Commands to OBS, Companion and other equipment over HTTP, OSC, MIDI, TCP and UDP, and the power and input of TVs and projectors (LG, Sony Bravia, Roku, PJLink).
- **Add-ons.** Off until you want them: Planning Center, chords, live captions, questions and polls, visual and audio effects, a metronome, lighting, timecode, NDI, OMT and Blackmagic. Some still need testing with real equipment.

## Where things are

| Folder | What it holds |
| --- | --- |
| `crates/core` | The presentation model and the live engine: commands in, events out, immutable snapshots. No interface, no files. |
| `crates/storage` | Saving and opening, the library and the settings. |
| `crates/media` | Video, sound, cameras and web pages. GStreamer plays media; Chromium (CEF) draws web pages. |
| `crates/import` | Reading other programs' files. |
| `crates/bible` | Reading Bible translations and finding passages. |
| `crates/remote` | The phone remote, the browser stage screen and the API. |
| `crates/sync` | Combining changes made on several computers, with their history. |
| `crates/control` | Commands to other equipment, and TVs and projectors. |
| `apps/desktop` | The app itself. |
| `brand` | Logos and colors. |

## Build it

You need Rust 1.100 or newer and a recent GStreamer (1.20 or newer) with its development files.

- **Debian and Ubuntu:** `scripts/linux/get-libraries.sh` installs them.
- **macOS:** GStreamer's own installers, the runtime and the development one (`scripts/macos/get-gstreamer.sh` shows how CI does it).
- **Windows:** the Visual Studio Build Tools and GStreamer's MSVC installer (`scripts/get-gstreamer-windows.ps1` shows how CI does it).

Chromium's runtime, about 300 MB, is downloaded by the build. Set `CEF_PATH` to keep one copy between builds, or build without web pages with `--no-default-features`.

```
cargo run -p lucerna-desktop
```

Before sending a change:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Before a build on GitHub, run `scripts/before-build.sh`. It updates Rust, says whether GPUI has a newer version, and runs the first two checks.

## Questions, ideas and problems

Open an issue. Please report a security problem privately, with "Report a vulnerability" on the repository's Security tab.

## Privacy

No account, no tracking. [PRIVACY.md](PRIVACY.md) says what stays on your computer and which features use the internet.

## License

Copyright © 2026 The Lucerna Presenter contributors.

Lucerna Presenter is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License](LICENSE) as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version. It comes without any warranty. Contributions are accepted under the same license.

It builds on the work of others, listed with their licenses in [THIRD_PARTY.md](THIRD_PARTY.md).

Lucerna Presenter is not affiliated with any of the programs or services it can import from or show. Their names belong to their owners.
