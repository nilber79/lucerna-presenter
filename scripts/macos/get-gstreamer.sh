#!/usr/bin/env bash
# Installs the official GStreamer for macOS (the library and its development
# files) for CI, and tells later steps where it is. It works on older versions
# of macOS too, unlike Homebrew's, which only fits the one it was made for.
#
# Usage: scripts/macos/get-gstreamer.sh [version]
set -euo pipefail
version="${1:-1.28.9}"
from="https://gstreamer.freedesktop.org/data/pkg/osx/$version"
for name in "gstreamer-1.0-$version-universal.pkg" "gstreamer-1.0-devel-$version-universal.pkg"; do
  curl --fail --location --silent --show-error --retry 3 -o "$RUNNER_TEMP/$name" "$from/$name"
  shasum -a 256 "$RUNNER_TEMP/$name"
  sudo installer -pkg "$RUNNER_TEMP/$name" -target /
  rm "$RUNNER_TEMP/$name"
done
root=/Library/Frameworks/GStreamer.framework/Versions/1.0
[ -f "$root/lib/pkgconfig/gstreamer-1.0.pc" ] || { echo "No GStreamer in $root" >&2; exit 1; }
command -v pkg-config > /dev/null || brew install pkgconf
{
  echo "GSTREAMER_ROOT=$root"
  echo "PKG_CONFIG_PATH=$root/lib/pkgconfig"
  # Programs built here, such as the tests, find it without being packaged.
  echo "RUSTFLAGS=-C link-arg=-Wl,-rpath,$root/lib"
} >> "$GITHUB_ENV"
