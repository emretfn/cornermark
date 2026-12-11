#!/bin/bash
# Measures the Swift release build's performance-budget metrics that need no permission, on this Mac.
#   scripts/perf/baseline.sh [runs]
# Prints one line per run and a median. The numbers belong in the port notes / umbrella PR, not in CI:
# hosted runners are too noisy (spec #64, Performance).
#
# Measured: export time of a fixed one-minute project with zoom and motion blur (HarnessExport `heavy`, release build,
# over a synthetic 2560x1440 60 fps movie). Nothing is captured from the screen and no permission is asked for.
#
# Not measured here, because each needs something the agent permission rules in #64 forbid (display capture, a real
# input tap or posted keystrokes, a real recording, or running the user's installed app): cold start, idle CPU and
# memory, shortcut-to-overlay latency, capture-to-Quick-Access latency, CPU while recording 1080p60.
set -euo pipefail
cd "$(dirname "$0")/../.."
RUNS="${1:-3}"
OUT=build/perf
mkdir -p "$OUT"

# HarnessExport uses @testable imports, so its release build needs testing enabled; the export code is still optimized.
swift build -c release -Xswiftc -enable-testing --product HarnessExport >/dev/null
BIN="$(swift build -c release -Xswiftc -enable-testing --show-bin-path)/HarnessExport"
if [ ! -x "$OUT/make-movie" ] || [ scripts/perf/make-movie.swift -nt "$OUT/make-movie" ]; then
    swiftc -O scripts/perf/make-movie.swift -o "$OUT/make-movie"
fi
MOVIE="$OUT/one-minute-2560x1440-60.mov"
[ -f "$MOVIE" ] || "$OUT/make-movie" "$MOVIE" 60 2560 1440 60

echo "mac: $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GB, macOS $(sw_vers -productVersion)"
walls=()
for i in $(seq 1 "$RUNS"); do
    line="$("$BIN" run heavy "$MOVIE" "$OUT/exports" | tail -1)"
    echo "run $i: $line"
    walls+=("$(echo "$line" | tr ' ' '\n' | sed -n 's/^wall_s=//p')")
    rm -f "$OUT"/exports/out-heavy-*.mp4
done
printf '%s\n' "${walls[@]}" | sort -n | awk '{a[NR]=$1} END {print "one-minute export wall_s median=" a[int((NR+1)/2)] " runs=" NR}'
