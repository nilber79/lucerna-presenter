# Lucerna Presenter

Code for Lucerna Presenter, the project described in `../Project_Documentation`. Lucerna is Latin for "lamp".

Lucerna Presenter is a native cross-platform app for Windows, macOS and Linux. CI builds and tests it on all three. Today, testing on real hardware happens on Windows first, and web pages on outputs are not built on macOS yet (see `crates/media`).

## Status

Milestone M3 (step 3 of 4) of `Project_Documentation/docs/TECHNICAL_PROPOSAL.md`, following `docs/M3_PROPOSAL.md`: video behind slide text, played through libmpv or GStreamer (switchable, to compare them), and live web pages drawn offscreen by Chromium (CEF), with a measurement overlay. M2 added the audience and stage outputs. There is no editing or storage yet; the app opens a built-in demo presentation.

| Folder | What it holds |
| --- | --- |
| `crates/core` (`lucerna-core`) | Presentation model, live engine (commands in, events out, immutable snapshots), audience and stage projections. No UI, no I/O, no dependencies. |
| `crates/media` (`lucerna-media`) | A player interface that hands out decoded frames, with no GPUI types, and two backends: libmpv (raw `libmpv2-sys` bindings to mpv's software renderer) and GStreamer (`playbin` into an `appsink`); plus web pages through Chromium's offscreen rendering (`cef` crate, feature `web`, Windows and Linux only for now). |
| `apps/desktop` (`lucerna-desktop`, program `lucerna`) | GPUI 0.3.0 app: operator window, full-screen audience and stage windows, display picker, display event log. |
| `brand` | Brand kit v0.1 (logos, colours, guidelines). |
| `scripts` | `make-test-clips.sh` (generates the test videos with FFmpeg) and `get-libmpv-windows.ps1` and `get-gstreamer-windows.ps1` (CI's libmpv and GStreamer for Windows). |

## Build and test

Needs the latest stable Rust toolchain (`rustup update stable`; GPUI 0.3.0 needs Rust 1.100 or newer), on Windows, macOS or Linux. Linux also needs the libraries listed in `.github/workflows/ci.yml`. Every system needs libmpv and GStreamer: on Debian and Ubuntu the `libmpv-dev`, `libgstreamer*` and `gstreamer1.0-*` packages in the CI file; `brew install mpv gstreamer` on macOS (and `RUSTFLAGS="-L native=$(brew --prefix)/lib"`); on Windows see the two scripts. Chromium's runtime (about 200–300 MB) is downloaded by the `cef-dll-sys` build script; set `CEF_PATH` to keep one copy between builds, and on Linux it also needs `ninja-build` and Chromium's usual libraries (see the CI file). To build without one, use `--no-default-features --features mpv` (or `gstreamer`) on `lucerna-media`.

The demo's video slides look for the clips in a `clips` folder next to the app, or in the current folder. Make them with `scripts/make-test-clips.sh clips` (needs FFmpeg) and copy the folder next to the built program.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p lucerna-desktop
```

CI runs the checks on Windows, macOS and Linux, generates the test clips, and packs `lucerna.exe`, `libmpv-2.dll`, GStreamer's libraries and plugins, and the clips for Windows as a downloadable artifact (`lucerna-windows`). That libmpv build is GPL, so the artifact is for private testing only; publishing needs an LGPL build first.

## Using the app

- Click a slide to show it (the first click goes live). The gold outline marks the live slide.
- Keys work in any of the app's windows: Enter goes live, Right/Down/Space/Page Down next, Left/Up/Page Up previous, C clear, B blank.
- Under Outputs, pick a display for Audience and for Stage, then Turn on. Outputs open full screen without borders and never take focus from the operator window.
- If an output's display is unplugged, its window closes (so slides never jump onto the operator's screen) and the output shows "Display lost". When the display comes back, the output reopens on it.
- Displays and the event log at the bottom of the side panel record what the system reported. Copy it into the M2 findings.
- The "Video tests" slides have background videos (marked VIDEO). Clear takes the text off and leaves the video; Blank hides the video but keeps it playing. Two slides in a row with the same video keep playing without a restart.
- Under Video, Engine switches between libmpv and GStreamer; the playing video restarts with the chosen one.
- "Web page test" shows a live clock page we wrote; "Show copied web address" plays whatever web address is on the clipboard behind every slide.
- "Open video…" plays a file of your own behind every slide until "Use slide backgrounds".
- F9, or "Measurements (F9)", shows frames shown per second, skipped and dropped frames, frame cost, time from decode to screen and the app's CPU use, on the audience output and in the side panel. "Copy measurements" copies them.

## Licence

None yet (D-002). Do not add one until the owner decides. Bundled third-party files: Inter font (SIL Open Font License 1.1, `apps/desktop/assets/fonts/OFL.txt`). The Windows test artifact also carries a GPL build of libmpv (see above).
