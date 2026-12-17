# Lucerna Presenter

Code for Lucerna Presenter, the project described in `../Project_Documentation`. Lucerna is Latin for "lamp".

## Status

Milestone M1 of `Project_Documentation/docs/TECHNICAL_PROPOSAL.md`: the headless presentation engine. There is no user interface, storage or media yet.

| Crate | What it holds |
| --- | --- |
| `crates/core` (`lucerna-core`) | Presentation model, live engine (commands in, events out, immutable snapshots), audience and stage projections. No UI, no I/O, no dependencies. |

## Build and test

Needs the stable Rust toolchain (`rustup`), on Windows, macOS or Linux.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`.github/workflows/ci.yml` runs the same three steps on Windows, macOS and Linux once this is in a GitHub repository.

## Licence

None yet (D-002). Do not add one until the owner decides.
