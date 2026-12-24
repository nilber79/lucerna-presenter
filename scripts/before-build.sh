#!/usr/bin/env bash
# Run this before starting a build on GitHub. GitHub always takes the newest
# stable Rust, whose new lints can stop a build that passes here with an
# older one. So this updates Rust, says whether GPUI has a newer version,
# and then runs the checks that GitHub runs.
#
# For a computer without Chromium (CEF), give the features to check with:
#   scripts/before-build.sh --no-default-features --features ...
set -euo pipefail
cd "$(dirname "$0")/.."

rustup update stable
rustc --version

for crate in gpui gpui_platform; do
  used=$(sed -n "s/^name = \"$crate\"$/found/;/^found$/{n;s/^version = \"\(.*\)\"$/\1/p;}" Cargo.lock)
  newest=$(cd / && cargo info --color never "$crate" 2> /dev/null | sed -n 's/^version: \([^ ]*\).*/\1/p')
  if [ -z "$newest" ]; then
    echo "$crate: could not look up the newest version" >&2
    exit 1
  elif [ "$used" = "$newest" ]; then
    echo "$crate $used is the newest"
  else
    # Pinned on purpose: an update can change how things are called.
    echo "$crate $used is used; $newest is out. Update it as a change of its own."
  fi
done

cargo fmt --all --check
cargo clippy --workspace --all-targets --keep-going "$@" -- -D warnings
echo "Ready to build."
