#!/bin/bash
# The last Swift release installs the first Rust release (M3, #107). A fake release on 127.0.0.1
# offers the Rust app as Cornermark.dmg; the Swift updater's own code (UpdateInstaller: feed,
# stage, hdiutil, ditto, designated-requirement and version checks, swap) installs it over a Swift
# release app in a scratch folder. Nothing outside the scratch folder is installed or opened.
#   rust/scripts/check-swift-update.sh [--swift-app <Cornermark.app>] [--rust-app <Cornermark.app>]
# Builds what it is not given: the Swift release app (scripts/build-app.sh --release) and the
# universal Rust release app (rust/scripts/bundle.sh --release --universal), both signed with the
# same certificate. Given apps must be release builds signed with that certificate.
#
# Certificate: CORNERMARK_TEST_SIGN_IDENTITY, else "Cornermark Dev Self-Signed"
# (scripts/make-dev-signing-cert.sh); on CI (CI=true) a scratch certificate in a temporary
# keychain. With none of these it skips. The release certificate is never needed: what matters is
# that both builds share one, as the real releases do.
#
# Checks:
#   - an ad-hoc signed Rust app is refused and the Swift app stays;
#   - the release-signed Rust app is installed: its plist version is the release's, its executable
#     is the Rust one, every architecture is there, the signature verifies strictly with nested code;
#   - permissions survive: the installed app has the Swift app's bundle id and designated
#     requirement, which is what macOS keys Screen Recording and the other grants to.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$RUST/.." && pwd)"
SWIFT_APP=""
RUST_APP=""
while [ $# -gt 0 ]; do
    case "$1" in
        --swift-app) SWIFT_APP="$2"; shift 2 ;;
        --rust-app) RUST_APP="$2"; shift 2 ;;
        -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }
WORK="$(mktemp -d "${TMPDIR:-/tmp}/cornermark-swift-update.XXXXXX")"
SERVER=""
KEYCHAIN=""
OLD_KEYCHAINS=()
cleanup() {
    [ -n "$SERVER" ] && kill "$SERVER" 2>/dev/null || true
    if [ -n "$KEYCHAIN" ]; then
        security list-keychains -d user -s ${OLD_KEYCHAINS[@]+"${OLD_KEYCHAINS[@]}"} || true
        security delete-keychain "$KEYCHAIN" || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

# --- the certificate both builds share -------------------------------------------------------
IDENTITY="${CORNERMARK_TEST_SIGN_IDENTITY:-}"
if [ -z "$IDENTITY" ]; then
    IDENTITY="$(security find-identity -p codesigning | awk '/"Cornermark Dev Self-Signed"/ { print $2; exit }')"
fi
if [ -z "$IDENTITY" ] && [ "${CI:-}" = true ]; then
    echo "==> scratch certificate in a temporary keychain (CI)"
    KEYCHAIN="$WORK/test.keychain-db"
    PASSWORD="$(/usr/bin/openssl rand -hex 16)"
    while IFS= read -r k; do OLD_KEYCHAINS+=("$(echo "$k" | tr -d ' "')"); done < <(security list-keychains -d user)
    security create-keychain -p "$PASSWORD" "$KEYCHAIN"
    security set-keychain-settings -lut 21600 "$KEYCHAIN"
    security unlock-keychain -p "$PASSWORD" "$KEYCHAIN"
    printf '[req]\ndistinguished_name=dn\nx509_extensions=v3\nprompt=no\n[dn]\nCN=Cornermark Test Self-Signed\n[v3]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n' > "$WORK/cert.cnf"
    /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$WORK/cert.cnf" -keyout "$WORK/key.pem" -out "$WORK/cert.pem" 2>/dev/null
    /usr/bin/openssl pkcs12 -export -name "Cornermark Test Self-Signed" -inkey "$WORK/key.pem" -in "$WORK/cert.pem" -out "$WORK/cert.p12" -passout "pass:$PASSWORD"
    security import "$WORK/cert.p12" -k "$KEYCHAIN" -P "$PASSWORD" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$PASSWORD" "$KEYCHAIN" >/dev/null
    security list-keychains -d user -s "$KEYCHAIN" ${OLD_KEYCHAINS[@]+"${OLD_KEYCHAINS[@]}"}
    IDENTITY="$(security find-identity -p codesigning "$KEYCHAIN" | awk '/\)/ { print $2; exit }')"
fi
if [ -z "$IDENTITY" ]; then
    echo "skip: no signing certificate (set CORNERMARK_TEST_SIGN_IDENTITY or run scripts/make-dev-signing-cert.sh)"
    exit 0
fi
echo "==> both builds signed with $IDENTITY"
export CORNERMARK_SIGN_IDENTITY="$IDENTITY"

# --- the two apps ------------------------------------------------------------------------------
VERSION="$(tr -d '[:space:]' < "$REPO/version.txt")"
if [ -z "$SWIFT_APP" ]; then
    "$REPO/scripts/build-app.sh" --release
    SWIFT_APP="$REPO/build/Cornermark.app"
fi
if [ -z "$RUST_APP" ]; then
    "$RUST/scripts/bundle.sh" --release --universal
    RUST_APP="$RUST/target/bundle/Cornermark.app"
fi
"$RUST/scripts/check-bundle.sh" "$RUST_APP" "$SWIFT_APP"
plist() { /usr/libexec/PlistBuddy -c "Print :$2" "$1/Contents/Info.plist"; }
requirement() { codesign -d -r- "$1" 2>&1 | sed -n 's/^designated => //p'; }
[ "$(plist "$RUST_APP" CFBundleShortVersionString)" = "$VERSION" ] || fail "the Rust app's version is not $VERSION (version.txt)"

# The running Swift app: one release older than the Rust one, re-signed after the version change.
IFS=. read -r MAJOR MINOR PATCH <<< "$VERSION"
if [ "$PATCH" -gt 0 ]; then OLD="$MAJOR.$MINOR.$((PATCH - 1))"; elif [ "$MINOR" -gt 0 ]; then OLD="$MAJOR.$((MINOR - 1)).0"; else OLD="$((MAJOR - 1)).0.0"; fi
install_swift_app() {
    rm -rf "$WORK/Applications"
    mkdir -p "$WORK/Applications"
    ditto "$SWIFT_APP" "$WORK/Applications/Cornermark.app"
    /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $OLD" "$WORK/Applications/Cornermark.app/Contents/Info.plist"
    codesign --force --sign "$IDENTITY" --timestamp=none "$WORK/Applications/Cornermark.app"
}
install_swift_app
SWIFT_REQ="$(requirement "$WORK/Applications/Cornermark.app")"
SWIFT_EXE="$(shasum "$WORK/Applications/Cornermark.app/Contents/MacOS/Cornermark" | cut -d' ' -f1)"

# --- the Swift updater, signed as the running release -----------------------------------------
echo "==> swift build --product GoldenFixtures (debug: the updater takes CORNERMARK_UPDATE_FEED)"
(cd "$REPO" && swift build --product GoldenFixtures)
mkdir -p "$WORK/harness"
cp "$(cd "$REPO" && swift build --show-bin-path)/GoldenFixtures" "$WORK/harness/GoldenFixtures"
# Its requirement is the one the Swift app checks updates against: the release's identifier and
# this certificate.
codesign --force --sign "$IDENTITY" --identifier local.emretufan.cornermark --timestamp=none "$WORK/harness/GoldenFixtures"
[ "$(requirement "$WORK/harness/GoldenFixtures")" = "$SWIFT_REQ" ] || fail "the harness's requirement is not the Swift app's"

# --- the fake release --------------------------------------------------------------------------
PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
mkdir -p "$WORK/release"
python3 -m http.server --bind 127.0.0.1 --directory "$WORK/release" "$PORT" >/dev/null 2>&1 &
SERVER=$!
cat > "$WORK/release/latest" <<JSON
{
  "tag_name": "v$VERSION",
  "html_url": "https://github.com/emretfn/cornermark/releases/tag/v$VERSION",
  "body": "### New\n\n* The Rust app",
  "draft": false,
  "prerelease": false,
  "published_at": "2026-12-12T10:00:00Z",
  "assets": [{ "name": "Cornermark.dmg", "browser_download_url": "http://127.0.0.1:$PORT/Cornermark.dmg" }]
}
JSON
for _ in $(seq 1 50); do curl -sf "http://127.0.0.1:$PORT/latest" >/dev/null && break; sleep 0.1; done
run_updater() {
    CORNERMARK_UPDATE_FEED="http://127.0.0.1:$PORT/latest" "$WORK/harness/GoldenFixtures" install-update "$WORK/Applications/Cornermark.app"
}

# --- 1. an ad-hoc Rust app is refused ----------------------------------------------------------
echo "==> an ad-hoc signed Rust app"
ditto "$RUST_APP" "$WORK/adhoc/Cornermark.app"
codesign --force --sign - --timestamp=none "$WORK/adhoc/Cornermark.app"
"$RUST/scripts/dmg.sh" "$WORK/adhoc/Cornermark.app" "$WORK/release" >/dev/null
set +e
OUT="$(run_updater)"
STATUS=$?
set -e
echo "$OUT"
[ "$STATUS" -eq 2 ] || fail "the Swift updater did not refuse it (status $STATUS)"
echo "$OUT" | grep -q "not signed by the same certificate" || fail "refused for another reason"
[ "$(plist "$WORK/Applications/Cornermark.app" CFBundleShortVersionString)" = "$OLD" ] || fail "the Swift app changed"
ok "refused; the Swift app stays"

# --- 2. the release-signed Rust app is installed -----------------------------------------------
echo "==> the release-signed Rust app"
install_swift_app
"$RUST/scripts/dmg.sh" "$RUST_APP" "$WORK/release" >/dev/null
run_updater || fail "the Swift updater did not install it"
INSTALLED="$WORK/Applications/Cornermark.app"
[ "$(plist "$INSTALLED" CFBundleShortVersionString)" = "$VERSION" ] || fail "installed version is not $VERSION"
cmp -s "$INSTALLED/Contents/MacOS/Cornermark" "$RUST_APP/Contents/MacOS/Cornermark" || fail "the installed executable is not the Rust one"
[ "$(shasum "$INSTALLED/Contents/MacOS/Cornermark" | cut -d' ' -f1)" != "$SWIFT_EXE" ] || fail "still the Swift executable"
ARCHS="$(lipo -archs "$INSTALLED/Contents/MacOS/Cornermark")"
ok "installed $VERSION over $OLD; architectures: $ARCHS"
case "$ARCHS" in *arm64*x86_64*|*x86_64*arm64*) ;; *) echo "note: not universal (given --rust-app?); the release must be" ;; esac
codesign --verify --strict --deep --all-architectures "$INSTALLED" || fail "the installed app does not verify"
[ "$(ls -A "$WORK/Applications")" = Cornermark.app ] || fail "leftovers beside the app: $(ls -A "$WORK/Applications")"

# --- 3. permissions survive --------------------------------------------------------------------
[ "$(plist "$INSTALLED" CFBundleIdentifier)" = local.emretufan.cornermark ] || fail "bundle id changed"
[ "$(requirement "$INSTALLED")" = "$SWIFT_REQ" ] || fail "designated requirement changed: $(requirement "$INSTALLED") vs $SWIFT_REQ"
ok "same bundle id and designated requirement as the Swift app: $SWIFT_REQ"
echo "the Swift updater installs the Rust app"
