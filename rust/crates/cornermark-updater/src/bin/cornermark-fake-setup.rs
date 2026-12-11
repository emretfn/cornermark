//! A stand-in for the Windows installer in the updater's tests (tests/install_windows.rs): it
//! writes the arguments it was started with to the file `CORNERMARK_TEST_FAKE_SETUP_OUT` names,
//! one per line, and installs nothing. Without that variable it does nothing. Never shipped.

fn main() {
    if let Some(out) = std::env::var_os("CORNERMARK_TEST_FAKE_SETUP_OUT") {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = std::fs::write(out, args.join("\n"));
    }
}
