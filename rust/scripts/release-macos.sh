#!/bin/bash
# Builds the macOS release assets (release CI, M4 #108) into <out dir>:
#   Cornermark.dmg         the installer, and the asset the Swift updater installs: universal,
#                          signed, Cornermark.app at its root, plist version = version.txt
#   Cornermark.app.tar.gz  the same app for cargo-packager-updater (one top folder Cornermark.app)
#
#   rust/scripts/release-macos.sh <out dir> [--ad-hoc]
#
# Signs with CORNERMARK_SIGN_IDENTITY (the "Cornermark Self-Signed" release certificate) and fails
# without it. --ad-hoc is for dry runs only (pull requests, local checks): an ad-hoc app must never
# be released, because the Swift updater refuses it and macOS would drop the users' permissions.
# The app is built with CORNERMARK_UPDATER_PUBKEY from the environment when it is set; without it
# the app never installs an update (fine for a dry run, wrong for a release: the workflow checks).
# Needs Xcode's swift (icon, DMG background) and pipx (dmgbuild), like scripts/build-dmg.sh.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$RUST/.." && pwd)"
OUT="${1:?usage: release-macos.sh <out dir> [--ad-hoc]}"
ADHOC=()
case "${2:-}" in
    "") ;;
    --ad-hoc) ADHOC=(--ad-hoc) ;;
    *) echo "unknown option: $2" >&2; exit 2 ;;
esac
fail() { echo "FAIL: $*" >&2; exit 1; }

VERSION="$(tr -d '[:space:]' < "$REPO/version.txt")"
CARGO_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$RUST/Cargo.toml" | head -1)"
[ "$VERSION" = "$CARGO_VERSION" ] || fail "version.txt says $VERSION but rust/Cargo.toml says $CARGO_VERSION"
if [ ${#ADHOC[@]} -eq 0 ] && [ -z "${CORNERMARK_SIGN_IDENTITY:-}" ]; then
    fail "CORNERMARK_SIGN_IDENTITY is not set: a release must be signed with the Cornermark Self-Signed certificate (or pass --ad-hoc for a dry run)"
fi
[ -n "${CORNERMARK_UPDATER_PUBKEY:-}" ] || echo "WARNING: CORNERMARK_UPDATER_PUBKEY is not set; this app will never install an update" >&2

"$RUST/scripts/bundle.sh" --release --universal ${ADHOC[@]+"${ADHOC[@]}"}
APP="$RUST/target/bundle/Cornermark.app"
PLIST="$APP/Contents/Info.plist"

echo "==> checking $APP"
"$RUST/scripts/check-bundle.sh" "$APP"
ARCHS="$(lipo -archs "$APP/Contents/MacOS/Cornermark")"
case " $ARCHS " in *" arm64 "*) ;; *) fail "no arm64 slice ($ARCHS)" ;; esac
case " $ARCHS " in *" x86_64 "*) ;; *) fail "no x86_64 slice ($ARCHS)" ;; esac
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$PLIST")" = "$VERSION" ] \
    || fail "CFBundleShortVersionString is not $VERSION"
# What the Swift updater checks: every slice, nested code, strict structure.
codesign --verify --strict --deep --all-architectures "$APP" || fail "codesign --verify --strict --deep --all-architectures"
codesign -d -r- "$APP"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
DMG="$OUT/Cornermark.dmg"
TARBALL="$OUT/Cornermark.app.tar.gz"

BACKGROUND="$RUST/target/bundle/cache/dmg-background.png"
if [ ! -f "$BACKGROUND" ] || [ "$REPO/scripts/make-dmg-background.swift" -nt "$BACKGROUND" ]; then
    echo "==> drawing the installer background"
    mkdir -p "$(dirname "$BACKGROUND")"
    swift "$REPO/scripts/make-dmg-background.swift" "$BACKGROUND"
fi

echo "==> building $DMG (as scripts/build-dmg.sh)"
rm -f "$DMG"
pipx run dmgbuild==1.6.7 -s "$REPO/scripts/dmg-settings.py" \
    -D app="$APP" -D icns="$APP/Contents/Resources/Cornermark.icns" -D background="$BACKGROUND" \
    Cornermark "$DMG"
hdiutil verify -quiet "$DMG"

echo "==> checking the DMG as the Swift updater reads it"
MNT="$(mktemp -d "${TMPDIR:-/tmp}/cornermark-release.XXXXXX")"
trap 'hdiutil detach -quiet -force "$MNT/mnt" 2>/dev/null || true; rm -rf "$MNT"' EXIT
hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$MNT/mnt" "$DMG"
[ -d "$MNT/mnt/Cornermark.app" ] || fail "Cornermark.app is not at the DMG's root"
ditto "$MNT/mnt/Cornermark.app" "$MNT/Cornermark.app"
hdiutil detach -quiet -force "$MNT/mnt"
codesign --verify --strict --deep --all-architectures "$MNT/Cornermark.app" || fail "the app in the DMG does not verify"
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$MNT/Cornermark.app/Contents/Info.plist")" = "$VERSION" ] \
    || fail "the app in the DMG is not version $VERSION"
[ "$(codesign -d -r- "$MNT/Cornermark.app" 2>&1 | sed -n 's/^designated => //p')" = \
  "$(codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => //p')" ] || fail "the app in the DMG has another requirement"

echo "==> building $TARBALL"
# No AppleDouble (._) files: they break strict signature validation after unpacking.
rm -f "$TARBALL"
COPYFILE_DISABLE=1 tar -czf "$TARBALL" -C "$(dirname "$APP")" Cornermark.app
[ "$(tar -tzf "$TARBALL" | grep -v '^Cornermark.app/' | grep -cv '^Cornermark.app$' || true)" = 0 ] \
    || fail "the tarball holds more than Cornermark.app"
mkdir "$MNT/tar"
tar -xzf "$TARBALL" -C "$MNT/tar"
codesign --verify --strict --deep --all-architectures "$MNT/tar/Cornermark.app" || fail "the unpacked tarball does not verify"

echo "built $DMG ($ARCHS, $VERSION)"
echo "built $TARBALL"
