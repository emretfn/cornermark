#!/bin/bash
# Launch time (until the menu bar item shows) and idle CPU and memory of a Cornermark build, read from outside the app
# with scripts/perf/launch-probe.swift (docs/perf-report.md):
#   scripts/perf/launch.sh <App.app> [runs] [--isolated]
#
# Each run starts the app in the background with `open -n -g`, notes when its process appears and when it owns a status
# item, then stops that process (SIGTERM, by the PID the probe found). The last run also waits 5 s and samples idle CPU
# and memory over 60 s. Prints every run and the median launch time.
#
# --isolated (the Rust dev bundle built with debug assertions in the `cornermark` crate, see perf-report.md): the app
#   runs with CORNERMARK_ISOLATED_ROOT in a scratch folder, seeded with every global shortcut off and no update check,
#   so it registers no hot key, reads and writes nothing of the developer's, and makes no network request. It still
#   shows its menu bar item while it runs.
# Without --isolated the app runs as itself, with your settings, shortcuts and history: quit the running copy first
# (the script refuses to start while that executable already runs). Use this for the Swift and Rust release apps.
#
# Nothing is captured from the screen and no input is read; the probe reads only window owners and levels.
set -euo pipefail
cd "$(dirname "$0")/../.."
APP="$(cd "${1:?usage: launch.sh <App.app> [runs] [--isolated]}" && pwd)"
RUNS="${2:-5}"
ISOLATED=0
[ "${3:-}" = "--isolated" ] && ISOLATED=1
OUT=build/perf
mkdir -p "$OUT"
if [ ! -x "$OUT/launch-probe" ] || [ scripts/perf/launch-probe.swift -nt "$OUT/launch-probe" ]; then
    swiftc -O scripts/perf/launch-probe.swift -o "$OUT/launch-probe"
fi
EXE="$APP/Contents/MacOS/$(defaults read "$APP/Contents/Info.plist" CFBundleExecutable)"
if pgrep -f "^$EXE" >/dev/null 2>&1; then
    echo "$EXE is already running: quit it first, so this launch is not handed to it." >&2
    exit 1
fi

ENV_ARGS=()
if [ "$ISOLATED" -eq 1 ]; then
    ROOT="$(mktemp -d -t cornermark-perf)"
    trap 'rm -rf "$ROOT"' EXIT
    ids='"allInOne","area","window","fullscreen","previousArea","scrolling","ocr","timer","recordScreen","restoreOverlay","hideOverlays","history","settings","checkForUpdates","whatsNew","openFile","quit","record","stopRecording","recordTestWindow","pauseRecording","resumeRecording","restartRecording","discardRecording","editRecording","recordingCamera"'
    printf '{"checkForUpdatesAutomatically":false,"launchAtLogin":false,"disabledShortcuts":[%s]}\n' "$ids" > "$ROOT/settings.json"
    ENV_ARGS=(--env "CORNERMARK_ISOLATED_ROOT=$ROOT" --stderr "$ROOT/stderr.txt")
fi

echo "app: $APP ($(defaults read "$APP/Contents/Info.plist" CFBundleShortVersionString)) isolated=$ISOLATED"
echo "mac: $(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion), load $(sysctl -n vm.loadavg | awk '{print $2}')"
trays=()
for i in $(seq 1 "$RUNS"); do
    idle=()
    [ "$i" -eq "$RUNS" ] && idle=(--idle 60)
    line="$("$OUT/launch-probe" "$APP" ${idle[@]+"${idle[@]}"} ${ENV_ARGS[@]+"${ENV_ARGS[@]}"})"
    echo "run $i: $line"
    pid="$(echo "$line" | sed -n 's/^pid=\([0-9]*\).*/\1/p')"
    trays+=("$(echo "$line" | tr ' ' '\n' | sed -n 's/^tray_ms=//p')")
    if [ -n "$pid" ]; then
        kill -TERM "$pid" 2>/dev/null || true
        for _ in $(seq 1 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
        kill -0 "$pid" 2>/dev/null && kill -KILL "$pid"
    fi
    sleep 3
done
printf '%s\n' "${trays[@]}" | sort -n | awk '{a[NR]=$1} END {print "launch to menu bar item ms median=" a[int((NR+1)/2)] " runs=" NR}'
if [ "$ISOLATED" -eq 1 ] && [ -s "$ROOT/stderr.txt" ]; then
    echo "app stderr (last lines):"; tail -5 "$ROOT/stderr.txt"
fi
