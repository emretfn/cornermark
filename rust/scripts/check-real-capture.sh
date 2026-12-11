#!/bin/bash
# Checks the real Capture boundary (ScreenCaptureKit) as the bundled dev app, against a window
# the app opens itself:
#   rust/scripts/check-real-capture.sh ["<path>/Cornermark Dev.app"]
# The app runs `--capture-self-test` launched through Launch Services, so Screen Recording is
# Cornermark Dev's own grant. Without it the app prints SKIPPED: it only reads the permission
# (CGPreflightScreenCaptureAccess) and never asks, so no prompt opens. With it, the app pictures
# its own window through a single-window filter, checks the pixels in memory and writes only the
# verdict. No display and no other app's window is ever pictured.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
APP="$(cd "${1:-$RUST/target/bundle/Cornermark Dev.app}" && pwd)"
REPORT="$(mktemp -t cornermark-capture-self-test)"
trap 'rm -f "$REPORT"' EXIT
: > "$REPORT"

# -n: this bundle, even if Launch Services knows another with the same id; -W: wait for it.
open -n -W "$APP" --args --capture-self-test "$REPORT"
cat "$REPORT"
head -1 "$REPORT" | grep -Eq '^(PASS|SKIPPED)'
