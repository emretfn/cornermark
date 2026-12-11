#!/bin/bash
# Puts a bundled Cornermark.app in a DMG the Swift updater accepts: named Cornermark.dmg (the
# release asset), volume "Cornermark", Cornermark.app at its root, beside an Applications link.
#   rust/scripts/dmg.sh <Cornermark.app> <out dir>     -> <out dir>/Cornermark.dmg
# The release job (M4) may dress it like scripts/build-dmg.sh (dmgbuild, background); the updater
# only reads <volume>/Cornermark.app.
set -euo pipefail

APP="${1:?usage: dmg.sh <Cornermark.app> <out dir>}"
OUT="${2:?usage: dmg.sh <Cornermark.app> <out dir>}"
[ "$(basename "$APP")" = Cornermark.app ] || { echo "the app must be named Cornermark.app" >&2; exit 2; }

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/cornermark-dmg.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Cornermark.app"
ln -s /Applications "$STAGE/Applications"
mkdir -p "$OUT"
hdiutil create -quiet -volname Cornermark -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$OUT/Cornermark.dmg"
hdiutil verify -quiet "$OUT/Cornermark.dmg"
echo "$OUT/Cornermark.dmg"
