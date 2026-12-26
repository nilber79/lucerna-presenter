#!/usr/bin/env bash
# Installs the Linux package, starts Lucerna on a virtual display, looks
# whether it stays open and draws, and removes it.
#
# Usage: scripts/linux/try.sh <package.deb> <picture to make>
set -euo pipefail
package="$(realpath "$1")" picture="$2"
sudo apt-get install -y "$package" xvfb imagemagick mesa-vulkan-drivers > /dev/null
missing="$(ldd /opt/lucerna-presenter/lucerna | grep "not found" || true)"
if [ -n "$missing" ]; then echo "Missing: $missing" >&2; exit 1; fi

Xvfb :87 -screen 0 1440x900x24 > /dev/null 2>&1 &
screen=$!
trap 'kill $screen 2> /dev/null || true' EXIT
sleep 2
home="$(mktemp -d)"
HOME="$home" XDG_DATA_HOME="$home/data" DISPLAY=:87 WAYLAND_DISPLAY= lucerna-presenter > lucerna.log 2>&1 &
app=$!
sleep 25
if ! kill -0 $app 2> /dev/null; then echo "It didn't stay open:" >&2; cat lucerna.log >&2; exit 1; fi
DISPLAY=:87 import -window root "$picture"
kill $app
colors="$(identify -format '%k' "$picture")"
echo "The picture has $colors colors"
if [ "$colors" -lt 50 ]; then echo "It didn't draw" >&2; exit 1; fi
sudo apt-get remove -y lucerna-presenter > /dev/null
if [ -e /opt/lucerna-presenter/lucerna ]; then echo "It wasn't removed" >&2; exit 1; fi
echo "Installed, started and removed without trouble."
