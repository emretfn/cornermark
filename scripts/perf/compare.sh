#!/bin/bash
# Measures, on this Mac, the performance-budget metrics that need no permission, for the Swift and the Rust build side by
# side (docs/perf-report.md):
#   scripts/perf/compare.sh [runs]          (default 5)
#   SKIP_SWIFT=1 / SKIP_RUST=1              one side only
#
# - export: the one-minute project with three follow-cursor zooms, the pointer with clicks and motion blur at 180°
#   (Swift `HarnessExport run heavy`, Rust `export_bench`) over a synthetic 60 s 2560 x 1440 60 fps movie;
# - gif: that movie to a GIF at the app's standard options, 15 fps and longest side 960
#   (Swift `HarnessExport run gif`, Rust `gif_bench`);
# - voice: a one-minute 48 kHz mono AAC microphone file (`say` speech plus noise) through a new recording's Voice
#   cleanup into an .m4a, with and without Noise removal (Swift `HarnessExport voice`, Rust `voice_bench`).
#
# Each run of each tool goes under /usr/bin/time -l, so both sides report peak memory the same way. Runs interleave
# Rust and Swift, and every run waits for a one-minute load average under 3 (up to 30 minutes), then prints the load it
# started at. Nothing is captured from the screen, no input is read, and no permission is asked for. The numbers belong
# in docs/perf-report.md, not in CI: hosted runners are too noisy (spec #64, Performance).
set -euo pipefail
cd "$(dirname "$0")/../.."
RUNS="${1:-5}"
OUT=build/perf
mkdir -p "$OUT/exports"

load() { sysctl -n vm.loadavg | awk '{print $2}'; }
wait_idle() {
    local tries=0
    until awk "BEGIN { exit !($(load) < 3) }"; do
        tries=$((tries + 1))
        if [ "$tries" -gt 60 ]; then echo "warning: load still $(load) after 30 minutes, measuring anyway" >&2; return; fi
        sleep 30
    done
}

# Inputs.
if [ ! -x "$OUT/make-movie" ] || [ scripts/perf/make-movie.swift -nt "$OUT/make-movie" ]; then
    swiftc -O scripts/perf/make-movie.swift -o "$OUT/make-movie"
fi
MOVIE="$OUT/one-minute-2560x1440-60.mov"
[ -f "$MOVIE" ] || "$OUT/make-movie" "$MOVIE" 60 2560 1440 60
MIC="$OUT/mic-60s.m4a"
if [ ! -f "$MIC" ]; then
    say -o "$OUT/speech.aiff" "This is a one minute narration for the voice cleanup benchmark. The quick brown fox jumps over the lazy dog, and the recording keeps going while the pointer moves across the screen. Cornermark cleans the microphone with low cut, noise removal, a noise gate and leveling, in that order."
    afconvert -f WAVE -d LEI16@48000 -c 1 "$OUT/speech.aiff" "$OUT/speech.wav"
    python3 -I - "$OUT/speech.wav" "$OUT/mic-60s.wav" <<'EOF'
import array, random, sys, wave
w = wave.open(sys.argv[1]); s = array.array('h', w.readframes(w.getnframes())); w.close()
total = 48000 * 60; random.seed(7); out = array.array('h', bytes(2 * total))
for i in range(total):
    out[i] = max(-32768, min(32767, int(s[i % len(s)] * 0.7 + random.uniform(-330, 330))))
o = wave.open(sys.argv[2], 'wb'); o.setnchannels(1); o.setsampwidth(2); o.setframerate(48000); o.writeframes(out.tobytes()); o.close()
EOF
    afconvert -f m4af -d aac@48000 -c 1 -b 128000 "$OUT/mic-60s.wav" "$MIC"
fi

# Builds.
if [ -z "${SKIP_SWIFT:-}" ]; then
    swift build -c release -Xswiftc -enable-testing --product HarnessExport >/dev/null
    SWIFT="$(swift build -c release -Xswiftc -enable-testing --show-bin-path)/HarnessExport"
fi
if [ -z "${SKIP_RUST:-}" ]; then
    (cd rust && CARGO_INCREMENTAL=0 cargo build --release --locked -p cornermark-video --examples)
    RUST_BIN=rust/target/release/examples
fi

echo "mac: $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GB, macOS $(sw_vers -productVersion)"

# Runs one measurement: prints the tool's last line plus peak_rss_mb and the load it started at.
measure() {
    local name="$1"; shift
    wait_idle
    local start_load; start_load="$(load)"
    local timing="$OUT/time.txt" line
    line="$( { /usr/bin/time -l "$@" 2>"$timing"; } | tail -1)"
    local rss; rss="$(awk '/maximum resident set size/ { printf "%.0f", $1 / 1048576 }' "$timing")"
    echo "$name: $line peak_rss_mb=$rss load=$start_load"
}

for i in $(seq 1 "$RUNS"); do
    if [ -n "${RUST_BIN:-}" ]; then
        measure "rust export run $i" "$RUST_BIN/export_bench" "$MOVIE" "$OUT/exports"
        rm -f "$OUT"/exports/out-heavy-rust.mp4
        measure "rust gif run $i" "$RUST_BIN/gif_bench" "$MOVIE" "$OUT/exports/out-rust.gif"
        measure "rust voice run $i" "$RUST_BIN/voice_bench" "$MIC" "$OUT/exports/voice-rust.m4a"
        measure "rust voice-no-nr run $i" "$RUST_BIN/voice_bench" "$MIC" "$OUT/exports/voice-rust-nonr.m4a" --no-noise-removal
    fi
    if [ -n "${SWIFT:-}" ]; then
        measure "swift export run $i" "$SWIFT" run heavy "$MOVIE" "$OUT/exports"
        rm -f "$OUT"/exports/out-heavy-*.mp4
        measure "swift gif run $i" "$SWIFT" run gif "$MOVIE" "$OUT/exports"
        rm -f "$OUT"/exports/out-*.gif
        measure "swift voice run $i" "$SWIFT" voice "$MIC" "$OUT/exports/voice-swift.m4a"
        measure "swift voice-no-nr run $i" "$SWIFT" voice "$MIC" "$OUT/exports/voice-swift-nonr.m4a" --no-noise-removal
    fi
done
