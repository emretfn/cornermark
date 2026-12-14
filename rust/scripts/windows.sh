#!/bin/zsh
# Builds Cornermark for Windows (x64) from this Mac with cargo-xwin, as Pano's scripts/windows.sh
# does, and wraps it in the NSIS installer (installer/cornermark.nsi):
#
#   scripts/windows.sh            → target/windows/Cornermark-Dev-<version>-x64-setup.exe
#   scripts/windows.sh --release  → target/windows/Cornermark-<version>-x64-setup.exe
#
# Needs, once:
#   brew install llvm lld makensis
#   cargo install --locked cargo-xwin
#   rustup target add x86_64-pc-windows-msvc
# The first build downloads Microsoft's CRT and Windows SDK (cargo-xwin accepts their licence).
# CI builds on windows-latest instead (scripts/windows-installer.ps1).
set -euo pipefail
cd "${0:A:h}/.."
export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH"
command -v cargo-xwin >/dev/null || { echo "cargo-xwin missing: cargo install --locked cargo-xwin"; exit 1; }
command -v makensis >/dev/null || { echo "makensis missing: brew install makensis"; exit 1; }
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TARGET=x86_64-pc-windows-msvc

if [[ "${1:-}" == --release ]]; then
  export CORNERMARK_RELEASE=1
  NAME="Cornermark"; ID="local.emretufan.cornermark"; SCHEME="cornermark"; PROGID="Cornermark"
  ICO=crates/cornermark/assets/cornermark.ico; FILE="Cornermark-$VERSION-x64"
else
  unset CORNERMARK_RELEASE
  NAME="Cornermark Dev"; ID="local.emretufan.cornermark.dev"; SCHEME="cornermark-dev"; PROGID="CornermarkDev"
  ICO=crates/cornermark/assets/cornermark-dev.ico; FILE="Cornermark-Dev-$VERSION-x64"
fi

echo "→ windows build: $NAME ($TARGET)"
cargo xwin build --locked --release -p cornermark --target $TARGET
BIN=target/$TARGET/release/cornermark.exe

echo "→ installer"
mkdir -p target/windows
LC_ALL=en_US.UTF-8 makensis -V2 -NOCD -INPUTCHARSET UTF8 \
  -DNAME="$NAME" -DAPPID="$ID" -DSCHEME="$SCHEME" -DPROGID="$PROGID" -DEXE="$NAME.exe" \
  -DSRC="$BIN" -DICON="$ICO" -DVERSION="$VERSION" -DOUT="target/windows/$FILE-setup.exe" \
  installer/cornermark.nsi
echo "✓ $(pwd)/target/windows/$FILE-setup.exe ($(du -h "target/windows/$FILE-setup.exe" | cut -f1))"
