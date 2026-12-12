#!/bin/bash
# Bundles the Rust app as a macOS .app with the Swift build's identity (Info.plist from
# ../Resources/Info.plist, the same template scripts/build-app.sh fills), and signs it.
#   rust/scripts/bundle.sh [--release] [--universal] [--ad-hoc]
# Development (default): target/bundle/Cornermark Dev.app, local.emretufan.cornermark.dev,
#   cornermark-dev://, signed with "Cornermark Dev Self-Signed" (scripts/make-dev-signing-cert.sh).
# Release: target/bundle/Cornermark.app, signed with CORNERMARK_SIGN_IDENTITY.
# --ad-hoc signs ad-hoc (CI has no certificate). macOS ties Screen Recording and the other
#   permissions to the certificate, so an ad-hoc build does not share the Swift build's grants.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$RUST/.." && pwd)"
RELEASE=0
UNIVERSAL=0
ADHOC=0
for arg in "$@"; do
    case "$arg" in
        --release) RELEASE=1 ;;
        --universal) UNIVERSAL=1 ;;
        --ad-hoc) ADHOC=1 ;;
        -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

if [ "$RELEASE" -eq 1 ]; then
    export CORNERMARK_RELEASE=1
    APP_NAME="Cornermark"; BUNDLE_ID="local.emretufan.cornermark"; URL_SCHEME="cornermark"
    ICON_ARGS=()
else
    unset CORNERMARK_RELEASE
    APP_NAME="Cornermark Dev"; BUNDLE_ID="local.emretufan.cornermark.dev"; URL_SCHEME="cornermark-dev"
    ICON_ARGS=(--dev)
fi
VERSION="$(tr -d '[:space:]' < "$REPO/version.txt")"
BUILD_NUMBER="$(date +%Y%m%d%H%M)"
APP="$RUST/target/bundle/$APP_NAME.app"

cd "$RUST"
if [ "$UNIVERSAL" -eq 1 ]; then
    echo "==> cargo build --release (arm64 + x86_64)"
    cargo build --release -p cornermark --target aarch64-apple-darwin
    cargo build --release -p cornermark --target x86_64-apple-darwin
    mkdir -p target/universal
    lipo -create -output target/universal/cornermark \
        target/aarch64-apple-darwin/release/cornermark target/x86_64-apple-darwin/release/cornermark
    BIN=target/universal/cornermark
else
    echo "==> cargo build --release"
    cargo build --release -p cornermark
    BIN=target/release/cornermark
fi

echo "==> assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/Cornermark"
# The app icon (Info.plist's CFBundleIconFile), drawn by the same script as the Swift build's.
ICON_CACHE="$RUST/target/bundle/cache/$APP_NAME.icns"
if [ ! -f "$ICON_CACHE" ] || [ "$REPO/scripts/make-icon.swift" -nt "$ICON_CACHE" ]; then
    echo "==> drawing the app icon"
    mkdir -p "$(dirname "$ICON_CACHE")"
    swift "$REPO/scripts/make-icon.swift" "$ICON_CACHE" ${ICON_ARGS[@]+"${ICON_ARGS[@]}"}
fi
cp "$ICON_CACHE" "$APP/Contents/Resources/Cornermark.icns"
sed -e "s/__APP_NAME__/${APP_NAME}/g" -e "s/__URL_SCHEME__/${URL_SCHEME}/g" -e "s/__BUNDLE_ID__/${BUNDLE_ID}/g" \
    -e "s/__VERSION__/${VERSION}/g" -e "s/__BUILD__/${BUILD_NUMBER}/g" \
    "$REPO/Resources/Info.plist" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"

if [ "$ADHOC" -eq 1 ]; then
    IDENTITY="-"
elif [ "$RELEASE" -eq 1 ]; then
    IDENTITY="${CORNERMARK_SIGN_IDENTITY:?CORNERMARK_SIGN_IDENTITY is not set (or pass --ad-hoc)}"
else
    # The certificate is self-signed and untrusted, so find-identity -v would hide it.
    IDENTITY="$(security find-identity -p codesigning | awk '/"Cornermark Dev Self-Signed"/ { print $2; exit }')"
    if [ -z "$IDENTITY" ]; then
        echo "No development certificate. Run scripts/make-dev-signing-cert.sh once (or pass --ad-hoc)." >&2
        exit 1
    fi
fi

echo "==> signing with identity $IDENTITY (hardened runtime off, no sandbox, as the Swift build)"
codesign --force --sign "$IDENTITY" --timestamp=none "$APP"
codesign --verify --verbose=2 "$APP"
echo "built $APP"
