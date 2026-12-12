#!/bin/bash
# The budget metrics only the maintainer can measure (docs/perf-report.md, "Maintainer measures"), for one app:
#   scripts/perf/maintainer.sh <App.app> <scheme> [--dev]
#     <scheme>  the app's URL scheme: cornermark (release) or cornermark-dev (dev build)
#     --dev     the dev build's default shortcuts (⌃⌥⇧ instead of ⌃⇧)
# Run it once for the Swift release app and once for the Rust release app, on the baseline Mac, with nothing else busy.
#
# Needs, for the terminal running it: Accessibility (the probe posts the shortcuts). Needs, for the app: Screen
# Recording. The app records and captures the real screen: keep nothing private on it. Default settings assumed
# (shortcuts, After capture shows the card, no countdown, 60 fps, Retina density), on a 2x display.
#
#  1. Launch to menu bar item (7 runs, median) and idle CPU and memory over 60 s: scripts/perf/launch.sh. Quit the app
#     first; it starts and stops it itself, with your own settings.
#  2. Shortcut to capture overlay: the Area shortcut (⌃⇧2), 10 times; the probe posts Escape after each.
#  3. Capture to Quick Access card: the full-display shortcut (⌃⇧4), 10 times, 10 s apart so cards time out.
#  4. CPU while recording 1080p60: a 960 x 540 pt area (1920 x 1080 px at 2x) at the top left, 30 s, while a video plays
#     there (open one in QuickTime Player first and place it there), then stop.
set -euo pipefail
cd "$(dirname "$0")/../.."
APP="$(cd "${1:?usage: maintainer.sh <App.app> <scheme> [--dev]}" && pwd)"
SCHEME="${2:?scheme}"
MODS="ctrl+shift"
[ "${3:-}" = "--dev" ] && MODS="ctrl+option+shift"
OUT=build/perf
mkdir -p "$OUT"
swiftc -O scripts/perf/maintainer-probe.swift -o "$OUT/maintainer-probe"
P="$OUT/maintainer-probe"
median() { sort -n | awk '{a[NR]=$1} END {print a[int((NR+1)/2)]}'; }

echo "== 1. launch and idle"
scripts/perf/launch.sh "$APP" 7

echo "== starting the app for 2-4"
open -g "$APP"
sleep 8

echo "== 2. shortcut -> overlay (Area, key code 19)"
o=()
for i in $(seq 1 10); do line="$("$P" overlay "$APP" 19 "$MODS")"; echo "run $i: $line"; o+=("$(echo "$line" | sed -n 's/^overlay_ms=\([0-9.]*\).*/\1/p')"); sleep 2; done
echo "shortcut to overlay ms median=$(printf '%s\n' "${o[@]}" | median)"

echo "== 3. capture -> card (full display, key code 21)"
c=()
for i in $(seq 1 10); do line="$("$P" card "$APP" 21 "$MODS")"; echo "run $i: $line"; c+=("$(echo "$line" | sed -n 's/^card_ms=\([0-9.]*\).*/\1/p')"); sleep 10; done
echo "capture to card ms median=$(printf '%s\n' "${c[@]}" | median)"

echo "== 4. CPU while recording 1080p60"
open -g "$SCHEME://record?x=0&y=0&width=960&height=540&style=video"
sleep 3
"$P" cpu "$APP" 30
open -g "$SCHEME://record/stop"
echo "done: the test recording is in your save folder; delete it."
