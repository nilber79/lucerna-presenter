#!/usr/bin/env bash
# Opens the disk image, starts the app from it with GStreamer's own
# installation out of the way, and looks whether it stays open and draws.
#
# Usage: scripts/macos/try.sh <disk image> <picture to make>
set -euo pipefail
image="$1" picture="$2"
place="$(mktemp -d)"
hdiutil attach "$image" -mountpoint "$place/disk" -nobrowse -readonly > /dev/null
cp -R "$place/disk/Lucerna Presenter.app" "$place/"
hdiutil detach "$place/disk" > /dev/null
if [ -d /Library/Frameworks/GStreamer.framework ]; then
  sudo mv /Library/Frameworks/GStreamer.framework /Library/Frameworks/GStreamer.away
  trap 'sudo mv /Library/Frameworks/GStreamer.away /Library/Frameworks/GStreamer.framework' EXIT
fi

"$place/Lucerna Presenter.app/Contents/MacOS/lucerna" > lucerna.log 2>&1 &
app=$!
sleep 30
cat lucerna.log
if ! kill -0 $app 2> /dev/null; then echo "It didn't stay open" >&2; exit 1; fi
# Its windows, as macOS knows them, and a picture of the screen.
swift - $app <<'END'
import CoreGraphics
import Foundation
let app = Int(CommandLine.arguments[1])!
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let own = all.filter { $0[kCGWindowOwnerPID as String] as? Int == app }
for window in own { print("Window:", window[kCGWindowBounds as String] ?? "") }
exit(own.isEmpty ? 1 : 0)
END
screencapture -x "$picture" || echo "::warning::No picture of the screen"
kill $app
echo "Started from the disk image without trouble."
