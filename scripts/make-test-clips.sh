#!/usr/bin/env bash
# Makes the M3 test clips with FFmpeg: a moving test pattern, a running
# timecode, and a white flash with a beep at the start of every second, so
# frame drops and audio/video sync are easy to see and hear. Everything is
# generated, so there are no rights questions.
#
# Usage: scripts/make-test-clips.sh [output folder] [seconds]
set -euo pipefail

out="${1:-clips}"
seconds="${2:-30}"
mkdir -p "$out"

# drawtext needs a font file; DejaVu ships with most Linux systems.
font="$(fc-match -f '%{file}' 'DejaVu Sans Mono:bold' 2>/dev/null || true)"

make() {
  local name="$1" size="$2" rate="$3"
  shift 3
  local fontsize=$(( ${size#*x} / 20 ))
  local label="${name%.*}"
  local text="drawtext=fontfile='${font}':fontsize=${fontsize}:fontcolor=white:box=1:boxcolor=black@0.6:boxborderw=12:x=(w-tw)/2:y=h-th-h/10:text='${label}  %{pts\\:hms}  frame %{n}'"
  # Dimmed, so white slide text stays readable on top.
  local dim="colorlevels=romax=0.5:gomax=0.5:bomax=0.5"
  local flash="drawbox=x=0:y=0:w=iw:h=ih/20:color=white:t=fill:enable='lt(mod(t\\,1)\\,0.1)'"
  ffmpeg -hide_banner -loglevel error -y \
    -f lavfi -i "testsrc2=size=${size}:rate=${rate}:duration=${seconds}" \
    -f lavfi -i "aevalsrc='0.4*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d=${seconds}" \
    -vf "${dim},${flash},${text},format=yuv420p" \
    "$@" -shortest "$out/$name"
  echo "made $out/$name"
}

make 1080p30-h264.mp4 1920x1080 30 -c:v libx264 -preset veryfast -crf 23 -movflags +faststart -c:a aac -b:a 128k
make 1080p60-h264.mp4 1920x1080 60 -c:v libx264 -preset veryfast -crf 23 -movflags +faststart -c:a aac -b:a 128k
make 2160p30-h264.mp4 3840x2160 30 -c:v libx264 -preset veryfast -crf 25 -movflags +faststart -c:a aac -b:a 128k
make 1080p30-hevc.mp4 1920x1080 30 -c:v libx265 -preset fast -crf 28 -x265-params log-level=error -tag:v hvc1 -movflags +faststart -c:a aac -b:a 128k
make 1080p30-vp9.webm 1920x1080 30 -c:v libvpx-vp9 -b:v 3M -deadline realtime -cpu-used 8 -c:a libopus -b:a 128k
