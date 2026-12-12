#!/bin/bash
# Checks the real recording pipeline (ScreenCaptureKit stream + VideoToolbox) as the bundled dev
# app, against a window the app opens itself:
#   rust/scripts/check-real-recording.sh ["<path>/Cornermark Dev.app"]
# The app runs `--record-self-test` launched through Launch Services, so Screen Recording is
# Cornermark Dev's own grant. Without it the app prints SKIPPED: it only reads the permission
# (CGPreflightScreenCaptureAccess) and never asks, so no prompt opens. With it, the app records
# its own window for about a second through a single-window stream into a scratch MP4, decodes it,
# checks the colours, deletes the file and writes only the verdict (and the CPU it used). No display and no other app's window is ever pictured.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
APP="$(cd "${1:-$RUST/target/bundle/Cornermark Dev.app}" && pwd)"
REPORT="$(mktemp -t cornermark-record-self-test)"
trap 'rm -f "$REPORT"' EXIT
: > "$REPORT"

# -n: this bundle, even if Launch Services knows another with the same id; -W: wait for it.
open -n -W "$APP" --args --record-self-test "$REPORT"
cat "$REPORT"
head -1 "$REPORT" | grep -Eq '^(PASS|SKIPPED)'
