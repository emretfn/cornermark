#!/bin/zsh
# Draws the Windows icons, crates/cornermark/assets/cornermark{,-dev}.ico, from the same drawing
# the macOS app uses (scripts/make-icon.swift at the repository root: a lemon viewfinder on a
# graphite plate, amber for the dev build). The .ico files are committed; run this after the
# drawing changes. build.rs embeds them in the Windows executable, and the installer uses them.
set -euo pipefail
setopt extendedglob
cd "${0:A:h}/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for variant in release dev; do
  flag=(); name=cornermark
  [[ $variant == dev ]] && { flag=(--dev); name=cornermark-dev; }
  swift ../scripts/make-icon.swift "$work/$variant.png" $flag
  sizes=(16 20 24 32 40 48 64 256)
  for s in $sizes; do sips -s format png -z $s $s "$work/$variant.png" --out "$work/$variant-$s.png" >/dev/null; done
  python3 -I scripts/ico.py "crates/cornermark/assets/$name.ico" ${sizes/(#m)*/$work/$variant-$MATCH.png}
  echo "wrote crates/cornermark/assets/$name.ico"
done
