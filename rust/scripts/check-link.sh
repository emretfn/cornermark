#!/bin/bash
# Checks that a cornermark-dev:// link reaches the running bundled dev app (Launch Services does
# not deliver links to an unbundled `cargo run` binary on macOS).
#   rust/scripts/check-link.sh ["<path>/Cornermark Dev.app"]
# Starts the app with CORNERMARK_LINK_LOG set, opens a probe link with `open`, waits for the app
# to log it, then stops the app. Opens no window, captures nothing, asks for no permission.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
APP="$(cd "${1:-$RUST/target/bundle/Cornermark Dev.app}" && pwd)"
BIN="$APP/Contents/MacOS/Cornermark"
LOG="$(mktemp -t cornermark-link)"
PROBE="cornermark-dev://check-link/$$"
running() { pgrep -f "^$BIN" >/dev/null; }
stop() { pkill -TERM -f "^$BIN" 2>/dev/null || true; rm -f "$LOG"; }
trap stop EXIT

running && { echo "Cornermark Dev (Rust) is already running; quit it first." >&2; exit 1; }
# -n: this bundle, even if Launch Services knows another one with the same id (the Swift build).
open -n --env "CORNERMARK_LINK_LOG=$LOG" "$APP"
for _ in {1..100}; do running && break; sleep 0.1; done
running || { echo "FAIL: the app did not start" >&2; exit 1; }
sleep 1
# Only once our process runs: Launch Services then hands the link to the running app with the id.
open "$PROBE"
for _ in {1..100}; do grep -qx "$PROBE" "$LOG" && { echo "ok: $PROBE reached the running app"; exit 0; }; sleep 0.1; done
echo "FAIL: $PROBE did not reach the app" >&2
exit 1
