//! Unsafe code is forbidden outside the platform modules (spec #64). The compiler enforces it
//! through `[workspace.lints]`; this test keeps a new crate from opting out of those lints.

use std::path::Path;

/// The one crate with its own policy: unsafe denied at its root, allowed in its per-OS modules.
const PLATFORM: &str = "cornermark-platform";

#[test]
fn the_workspace_forbids_unsafe_code() {
    let root = read(&workspace().join("Cargo.toml"));
    assert!(root.contains("[workspace.lints.rust]\nunsafe_code = \"forbid\""), "rust/Cargo.toml must forbid unsafe_code");
}

#[test]
fn every_crate_but_the_platform_one_takes_the_workspace_lints() {
    let crates = workspace().join("crates");
    let mut checked = 0;
    for entry in std::fs::read_dir(&crates).unwrap() {
        let dir = entry.unwrap().path();
        if !dir.join("Cargo.toml").is_file() {
            continue;
        }
        let manifest = read(&dir.join("Cargo.toml"));
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if name == PLATFORM {
            assert!(manifest.contains("[lints.rust]\nunsafe_code = \"deny\""), "{name} must deny unsafe_code at its root");
        } else {
            assert!(manifest.contains("[lints]\nworkspace = true"), "{name} must take the workspace lints ([lints] workspace = true)");
        }
        checked += 1;
    }
    assert!(checked >= 2, "no crates found under {}", crates.display());
}

#[test]
fn the_platform_crate_allows_unsafe_only_on_its_os_modules() {
    let lib = read(&workspace().join("crates").join(PLATFORM).join("src/lib.rs"));
    let lines: Vec<&str> = lib.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.trim() == "#[allow(unsafe_code)]" {
            let next = lines.get(i + 1).map(|l| l.trim()).unwrap_or("");
            assert!(next == "mod macos;" || next == "mod windows;", "unsafe allowed on `{next}`, not a per-OS module");
        }
    }
}

/// A file's text with `\n` line ends (a Windows checkout may have `\r\n`).
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
}
