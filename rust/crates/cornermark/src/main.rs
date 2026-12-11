//! `cornermark`: the app. Agent tooling flags (`--snap`, `--tree`, `--script`) render the view
//! headless instead of starting the menu bar item.

// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let headless = std::env::args().any(|a| matches!(a.as_str(), "--snap" | "--tree" | "--script" | "--list-scenes"));
    if headless {
        cornermark::app().run();
    } else {
        cornermark::run();
    }
}
