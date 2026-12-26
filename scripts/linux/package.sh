#!/usr/bin/env bash
# Makes the Linux package (.deb, for Debian, Ubuntu and their relatives) from
# a release build.
#
# Usage: scripts/linux/package.sh <version> <folder with the build> <output folder>
set -euo pipefail
version="$1" build="$2" out="$3"
name=lucerna-presenter
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
root="$work/$name"
app="$root/opt/$name"
mkdir -p "$app" "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/applications" \
  "$root/usr/share/doc/$name" "$root/usr/share/icons/hicolor/scalable/apps" \
  "$root/usr/share/icons/hicolor/512x512/apps"

cp "$build/lucerna" "$app/"
strip "$app/lucerna"
# Chromium (CEF): the build script copied its runtime beside the app. A build
# without web pages has none.
if [ -e "$build/libcef.so" ]; then
  cp "$build"/{libcef.so,icudtl.dat,v8_context_snapshot.bin} "$build"/*.pak "$app/"
  for file in libEGL.so libGLESv2.so libvk_swiftshader.so vk_swiftshader_icd.json libvulkan.so.1; do
    if [ -e "$build/$file" ]; then cp "$build/$file" "$app/"; fi
  done
  cp -r "$build/locales" "$app/"
  # It comes with about a gigabyte of names for debuggers.
  strip "$app"/*.so*
elif [ "${WITHOUT_WEB:-}" != 1 ]; then
  echo "Chromium is missing from the build" >&2
  exit 1
fi
ln -s "/opt/$name/lucerna" "$root/usr/bin/$name"

cat > "$root/usr/share/applications/$name.desktop" <<END
[Desktop Entry]
Type=Application
Name=Lucerna Presenter
Comment=Songs, slides, videos and more on every screen
Exec=$name
Icon=$name
Terminal=false
Categories=AudioVideo;Office;Presentation;
StartupWMClass=$name
END
cp brand/logos/lucerna-app-icon.svg "$root/usr/share/icons/hicolor/scalable/apps/$name.svg"
cp brand/logos/lucerna-symbol-512.png "$root/usr/share/icons/hicolor/512x512/apps/$name.png"

licenses="$root/usr/share/doc/$name"
cp LICENSE "$licenses/copyright"
cp THIRD_PARTY.md "$licenses/"
cp apps/desktop/assets/fonts/OFL.txt "$licenses/Inter.txt"
cp apps/desktop/assets/icons/LICENSE.txt "$licenses/Lucide.txt"
cp scripts/licenses/*.txt "$licenses/"
python3 scripts/collect-licenses.py x86_64-unknown-linux-gnu "$licenses/rust-libraries.txt"
if [ -n "${CEF_PATH:-}" ]; then
  credits="$(find "$CEF_PATH" -name CREDITS.html -print -quit)"
  if [ -n "$credits" ]; then cp "$credits" "$licenses/Chromium-credits.html"; fi
fi

# What it is linked with, looked up in this system's packages.
mkdir -p "$work/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: amd64\n' "$name" "$name" > "$work/debian/control"
linked=("$app/lucerna")
if [ -e "$app/libcef.so" ]; then linked+=("$app/libcef.so"); fi
depends="$(cd "$work" && dpkg-shlibdeps -O --ignore-missing-info "-l$app" "${linked[@]}" 2> /dev/null |
  sed -n 's/^shlibs:Depends=//p')"
[ -n "$depends" ] || { echo "Could not tell what the package needs" >&2; exit 1; }
# What it loads while it runs, which nothing can look up.
depends+=", libvulkan1, libwayland-client0, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-libav"

# A test version comes before its finished one: 0.2.0~test.3 < 0.2.0.
cat > "$root/DEBIAN/control" <<END
Package: $name
Version: ${version/-test./~test.}
Architecture: amd64
Maintainer: Lucerna Presenter <noreply@github.com>
Installed-Size: $(du -sk "$root" | cut -f1)
Depends: $depends
Recommends: mesa-vulkan-drivers, gstreamer1.0-plugins-bad, gstreamer1.0-pipewire | gstreamer1.0-pulseaudio, xdg-desktop-portal
Section: video
Priority: optional
Homepage: https://github.com/nilber79/lucerna-presenter
Description: Presentation software for live events
 Song lyrics, slides, videos, web pages, timers and stage screens, on as many
 displays as you have. Made for churches first.
END
find "$root" -type d -exec chmod 755 {} +
find "$root" -type f -exec chmod 644 {} +
chmod 755 "$app/lucerna"
mkdir -p "$out"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out/Lucerna-Presenter-v$version-linux-x86_64.deb"
