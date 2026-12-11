//! `cornermark`: the app. Agent tooling flags (`--snap`, `--tree`, `--script`) render the view
//! headless instead of starting the menu bar item; with `--menu-panel` they render the menu panel
//! (scenes `menu`, `menu-update`, `menu-full`, `menu-recording`); with `--capture-overlay` the
//! capture overlay over a synthetic display (`capture-armed`, `capture-dragging`, `capture-across`); with `--permission-window` the Screen Recording permission window.

// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let headless = args.iter().any(|a| matches!(a.as_str(), "--snap" | "--tree" | "--script" | "--list-scenes"));
    if headless && args.iter().any(|a| a == "--menu-panel") {
        cornermark::menu::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--menu-panel")).run();
    } else if headless && args.iter().any(|a| a == "--capture-overlay") {
        cornermark::capture::overlay::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--capture-overlay")).run();
    } else if headless && args.iter().any(|a| a == "--permission-window") {
        cornermark::permission::app().args(args.into_iter().skip(1).filter(|a| a != "--permission-window")).run();
    } else if headless {
        cornermark::app().run();
    } else {
        cornermark::run();
    }
}
