#!/bin/bash
# Checks that a bundled Rust app carries the Swift build's identity.
#   rust/scripts/check-bundle.sh "<path>.app" [reference.app]
# Always: bundle id, URL scheme, executable, LSUIElement (no Dock icon), the app icon.
# When signed with a certificate (not ad-hoc): the designated requirement is the one the Swift
#   build gets, `identifier "<id>" and certificate leaf = H"<sha1>"`. With a reference .app (the
#   Swift build from scripts/build-app.sh), the two requirements must be identical.
set -euo pipefail

APP="${1:?usage: check-bundle.sh <app> [reference.app]}"
REF="${2:-}"
PLIST="$APP/Contents/Info.plist"
fail() { echo "FAIL: $*" >&2; exit 1; }
read_key() { /usr/libexec/PlistBuddy -c "Print :$1" "$PLIST"; }

ID="$(read_key CFBundleIdentifier)"
case "$(read_key CFBundleName)" in
    "Cornermark Dev") WANT_ID=local.emretufan.cornermark.dev; WANT_SCHEME=cornermark-dev ;;
    "Cornermark") WANT_ID=local.emretufan.cornermark; WANT_SCHEME=cornermark ;;
    *) fail "unexpected CFBundleName" ;;
esac
[ "$ID" = "$WANT_ID" ] || fail "CFBundleIdentifier is $ID, want $WANT_ID"
[ "$(read_key 'CFBundleURLTypes:0:CFBundleURLSchemes:0')" = "$WANT_SCHEME" ] || fail "URL scheme is not $WANT_SCHEME"
[ "$(read_key LSUIElement)" = true ] || fail "LSUIElement is not true"
[ -x "$APP/Contents/MacOS/$(read_key CFBundleExecutable)" ] || fail "executable missing"
[ -s "$APP/Contents/Resources/$(read_key CFBundleIconFile).icns" ] || fail "app icon $(read_key CFBundleIconFile).icns missing"
codesign --verify --strict "$APP" || fail "signature does not verify"
echo "ok: $ID, $WANT_SCHEME://, LSUIElement, icon"

REQ="$(codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => //p')"
# Read it whole first: grep -q stops early, and pipefail then reports codesign's SIGPIPE.
SIGNATURE="$(codesign -dv "$APP" 2>&1)"
if grep -q '^Signature=adhoc' <<<"$SIGNATURE"; then
    echo "skip: ad-hoc signature, no certificate requirement to compare"
    exit 0
fi
case "$REQ" in
    "identifier \"$WANT_ID\" and certificate leaf = H\""*) echo "ok: designated => $REQ" ;;
    *) fail "designated requirement is $REQ" ;;
esac
if [ -n "$REF" ]; then
    REF_REQ="$(codesign -d -r- "$REF" 2>&1 | sed -n 's/^designated => //p')"
    [ "$REQ" = "$REF_REQ" ] || fail "requirement differs from $REF: $REF_REQ"
    echo "ok: same designated requirement as $REF"
fi
