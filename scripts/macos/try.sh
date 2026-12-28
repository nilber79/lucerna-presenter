#!/usr/bin/env bash
# Opens the disk image, starts the app from it with GStreamer's own
# installation out of the way, and looks whether it stays open and draws.
#
# Usage: scripts/macos/try.sh <disk image> <picture to make>
set -euo pipefail
image="$1" picture="$2"
place="$(mktemp -d)"
# The system can still be busy with an image that was just made.
for attempt in 1 2 3 4 5 6; do
  hdiutil attach "$image" -mountpoint "$place/disk" -nobrowse -readonly > /dev/null && break
  [ "$attempt" -lt 6 ] || exit 1
  sleep 10
done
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
screencapture -x "$picture" || echo "::warning::No picture of the screen"
# Its windows, as macOS knows them.
swift - $app <<'END'
import CoreGraphics
import Foundation
let app = Int(CommandLine.arguments[1])!
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
let own = all.filter { $0[kCGWindowOwnerPID as String] as? Int == app }
var shown = false
for window in own {
    let bounds = window[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let on = window[kCGWindowIsOnscreen as String] as? Bool ?? false
    let width = (bounds["Width"] as? NSNumber)?.intValue ?? 0
    print("Window: \(bounds), on the screen: \(on)")
    shown = shown || (on && width > 900)
}
if !shown {
    print("No window of Lucerna is on the screen. There are:")
    for window in all where window[kCGWindowIsOnscreen as String] as? Bool ?? false {
        print(window[kCGWindowOwnerName as String] ?? "?", window[kCGWindowBounds as String] ?? "")
    }
}
exit(shown ? 0 : 1)
END

# A crash: the watcher opens it again.
kill -9 $app
sleep 15
again="$(pgrep -f "$place/Lucerna Presenter.app/Contents/MacOS/lucerna" | wc -l | tr -d ' ')"
echo "After a crash, $again of its processes run"
pkill -f "$place/Lucerna Presenter.app/Contents/MacOS/lucerna" || true
if [ "$again" -lt 2 ]; then echo "It didn't start again after a crash" >&2; exit 1; fi

# A web page, in the finished app.
LUCERNA_CHECK_WEB=1 "$place/Lucerna Presenter.app/Contents/MacOS/lucerna" > web.log 2>&1 &
app=$!
sleep 15
ps -axo pid,ppid,command | grep "Lucerna Helper" | grep -v grep | cut -c1-200 || true
for _ in $(seq 30); do kill -0 $app 2> /dev/null || break; sleep 3; done
code=0
if kill -0 $app 2> /dev/null; then echo "The web page check hangs" >&2; kill -9 $app; code=1
else wait $app || code=$?; fi
cat web.log
if [ $code != 0 ]; then
  tail -n 60 ~/Library/Logs/lucerna_debug.log 2> /dev/null || true
  find ~/Library/Logs/DiagnosticReports -name '*ucerna*' -exec head -c 5000 {} \; 2> /dev/null || true
  echo "No web page in the finished app" >&2
  exit 1
fi
echo "Started from the disk image without trouble."
