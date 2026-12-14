#!/bin/bash
# Checks that every version of the release agrees (release CI, M4 #108):
#   rust/scripts/check-version.sh [<tag>]
# version.txt (release-please's own file) = rust/Cargo.toml's workspace version (the app's
# CARGO_PKG_VERSION, which the updaters compare against, and the Windows exe and setup version)
# = every workspace crate in rust/Cargo.lock (else `cargo build --locked` fails) = the tag without
# its "v". release-please bumps all of them (release-please-config.json, extra-files).
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$RUST/.." && pwd)"
python3 -I - "$REPO" "${1:-}" <<'EOF'
import sys, tomllib, pathlib
repo, tag = pathlib.Path(sys.argv[1]), sys.argv[2]
want = (repo / "version.txt").read_text().strip()
errors = []
cargo = tomllib.loads((repo / "rust/Cargo.toml").read_text())["workspace"]["package"]["version"]
if cargo != want:
    errors.append(f"rust/Cargo.toml workspace version is {cargo}")
lock = tomllib.loads((repo / "rust/Cargo.lock").read_text())
for p in lock["package"]:
    if "source" not in p and p["version"] != want:
        errors.append(f"rust/Cargo.lock has {p['name']} {p['version']}")
if tag and tag != f"v{want}":
    errors.append(f"the tag is {tag}")
if errors:
    sys.exit(f"version.txt says {want}, but: " + "; ".join(errors))
print(f"ok: version {want} everywhere" + (f", tag {tag}" if tag else ""))
EOF
