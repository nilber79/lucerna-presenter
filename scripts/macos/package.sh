#!/usr/bin/env bash
# Makes the macOS app and its disk image (.dmg) from a release build.
#
# Usage: scripts/macos/package.sh <version> <folder with the build> <output folder>
# Needs GSTREAMER_ROOT (scripts/macos/get-gstreamer.sh).
set -euo pipefail
version="$1" build="$2" out="$3"
arch="$(uname -m)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/disk/Lucerna Presenter.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources/licenses" "$contents/PlugIns/gstreamer"

cp "$build/lucerna" "$contents/MacOS/"
cp "$GSTREAMER_ROOT/libexec/gstreamer-1.0/gst-plugin-scanner" "$contents/MacOS/"
cp "$GSTREAMER_ROOT"/lib/gstreamer-1.0/*.dylib "$contents/PlugIns/gstreamer/"
# This one is for plugins written in Python, and wants Python itself.
rm -f "$contents/PlugIns/gstreamer/libgstpython.dylib"
python3 scripts/macos/bundle.py "$GSTREAMER_ROOT" "$app"

# The official GStreamer is for both kinds of Mac; this app is for one.
find "$contents/MacOS" "$contents/PlugIns" "$contents/Frameworks" -type f | while read -r file; do
  if [ "$(lipo -archs "$file" | wc -w)" -gt 1 ]; then lipo "$file" -thin "$arch" -output "$file"; fi
done

# Chromium (CEF), and the small apps it runs its helper processes in: one
# program under the names it looks for.
frameworks="$contents/Frameworks"
cef="$(find "${CEF_PATH:-$build/build}" -type d -name 'Chromium Embedded Framework.framework' -print -quit)"
[ -n "$cef" ] || { echo "Chromium is missing from the build" >&2; exit 1; }
cp -R "$cef" "$frameworks/"
for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  name="Lucerna Helper$kind"
  helper="$frameworks/$name.app/Contents"
  mkdir -p "$helper/MacOS"
  cp "$build/lucerna-web-helper" "$helper/MacOS/$name"
  cat > "$helper/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>io.github.nilber79.lucerna-presenter.helper$(echo "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]' | sed 's/^./.&/')</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET:-12.0}</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
END
  plutil -lint "$helper/Info.plist"
done
echo "Chromium runs on macOS from:"
vtool -show-build "$frameworks/$(basename "$cef")/Chromium Embedded Framework" | grep -E "minos|sdk"

icons="$work/lucerna.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size brand/logos/lucerna-app-icon.png --out "$icons/icon_${size}x$size.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) brand/logos/lucerna-app-icon.png \
    --out "$icons/icon_${size}x$size@2x.png" > /dev/null
done
iconutil -c icns "$icons" -o "$contents/Resources/lucerna.icns"

cat > "$contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>lucerna</string>
  <key>CFBundleIconFile</key><string>lucerna</string>
  <key>CFBundleIdentifier</key><string>io.github.nilber79.lucerna-presenter</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Lucerna Presenter</string>
  <key>CFBundleDisplayName</key><string>Lucerna Presenter</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET:-12.0}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>To show a camera on your screens.</string>
  <key>NSMicrophoneUsageDescription</key><string>To play the sound of a camera or a sound input.</string>
  <key>NSLocalNetworkUsageDescription</key><string>For the phone remote, the stage screen in a browser, and the TVs and equipment you set up.</string>
</dict>
</plist>
END
plutil -lint "$contents/Info.plist"

licenses="$contents/Resources/licenses"
cp LICENSE "$licenses/LICENSE.txt"
cp THIRD_PARTY.md "$licenses/"
cp apps/desktop/assets/fonts/OFL.txt "$licenses/Inter.txt"
cp apps/desktop/assets/icons/LICENSE.txt "$licenses/Lucide.txt"
cp apps/desktop/assets/dictionaries/LICENSE.txt "$licenses/SCOWL dictionary.txt"
python3 scripts/collect-licenses.py "$(rustc -vV | sed -n 's/^host: //p')" "$licenses/rust-libraries.txt"
gst="$(find "$GSTREAMER_ROOT/share" -type d -name licenses -print -quit)"
if [ -n "$gst" ]; then cp -R "$gst" "$licenses/gstreamer"
else echo "::warning::GStreamer brought no license files"; fi
for name in LICENSE.txt CREDITS.html; do
  text="$(find "$(dirname "$(dirname "$cef")")" -maxdepth 2 -name "$name" -print -quit)"
  if [ -n "$text" ]; then cp "$text" "$licenses/Chromium-$name"
  else echo "::warning::Chromium brought no $name"; fi
done

# Signed without a certificate, from the inside out: Apple's own processors
# run nothing unsigned, and all of the above changed the files.
find "$contents/Frameworks" "$contents/PlugIns" -name '*.dylib' -exec codesign --force --sign - {} +
codesign --force --sign - "$contents/MacOS/gst-plugin-scanner"
codesign --force --sign - "$frameworks/Chromium Embedded Framework.framework"
for helper in "$frameworks/Lucerna Helper"*.app; do codesign --force --sign - "$helper"; done
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

ln -s /Applications "$work/disk/Applications"
mkdir -p "$out"
du -sh "$app"
# "Resource busy" comes and goes on GitHub's machines.
for try in 1 2 3; do
  if hdiutil create -volname "Lucerna Presenter" -srcfolder "$work/disk" -ov -format UDZO \
    "$out/Lucerna-Presenter-v$version-macos-$arch.dmg"; then exit 0; fi
  sleep 10
done
exit 1
