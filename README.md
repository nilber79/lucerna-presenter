# Lucerna Presenter

Code for Lucerna Presenter, the project described in `../Project_Documentation`. Lucerna is Latin for "lamp".

## Status

Milestone M2 of `Project_Documentation/docs/TECHNICAL_PROPOSAL.md`: a spike that puts an audience output and a stage output on chosen displays and drives them from the core engine. There is no editing, storage or media yet; the app opens a built-in demo presentation.

| Folder | What it holds |
| --- | --- |
| `crates/core` (`lucerna-core`) | Presentation model, live engine (commands in, events out, immutable snapshots), audience and stage projections. No UI, no I/O, no dependencies. |
| `apps/desktop` (`lucerna-desktop`, program `lucerna`) | GPUI 0.3.0 app: operator window, full-screen audience and stage windows, display picker, display event log. |
| `brand` | Brand kit v0.1 (logos, colours, guidelines). |

## Build and test

Needs the latest stable Rust toolchain (`rustup update stable`; GPUI 0.3.0 needs Rust 1.100 or newer), on Windows, macOS or Linux. Linux also needs the libraries listed in `.github/workflows/ci.yml`.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p lucerna-desktop
```

CI runs the checks on Windows, macOS and Linux, and builds `lucerna.exe` for Windows as a downloadable artifact (`lucerna-windows`).

## Using the M2 app

- Click a slide to show it (the first click goes live). The gold outline marks the live slide.
- Keys work in any of the app's windows: Enter goes live, Right/Down/Space/Page Down next, Left/Up/Page Up previous, C clear, B blank.
- Under Outputs, pick a display for Audience and for Stage, then Turn on. Outputs open full screen without borders and never take focus from the operator window.
- If an output's display is unplugged, its window closes (so slides never jump onto the operator's screen) and the output shows "Display lost". When the display comes back, the output reopens on it.
- Displays and the event log at the bottom of the side panel record what the system reported. Copy it into the M2 findings.

## Licence

None yet (D-002). Do not add one until the owner decides. Bundled third-party files: Inter font (SIL Open Font License 1.1, `apps/desktop/assets/fonts/OFL.txt`).
