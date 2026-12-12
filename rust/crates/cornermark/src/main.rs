//! `cornermark`: the app. Agent tooling flags (`--snap`, `--tree`, `--script`) render the view
//! headless instead of starting the menu bar item; with `--menu-panel` they render the menu panel
//! (scenes `menu`, `menu-update`, `menu-full`, `menu-recording`); with `--capture-overlay` the
//! capture overlay over a synthetic display (`capture-armed`, `capture-dragging`, `capture-across`,
//! `capture-all-in-one`, …); with `--capture-countdown` the timer's countdown; with
//! `--permission-window` the Screen Recording permission window; with `--quick-access` a Quick
//! Access card (`card`, `card-hover`, `card-large-hover`); with `--pin` a pinned screenshot (`pin`,
//! `pin-hover`, `pin-faded`); with `--recording-bar` the recording control bar (`bar-recording`,
//! `bar-paused`, `bar-armed`, `bar-countdown`).

// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let headless = args.iter().any(|a| matches!(a.as_str(), "--snap" | "--tree" | "--script" | "--list-scenes"));
    if let Some(i) = args.iter().position(|a| a == "--capture-self-test") {
        let report = args.get(i + 1).map_or_else(|| std::env::temp_dir().join("cornermark-capture-self-test.txt"), Into::into);
        cornermark::capture::self_test::run(report);
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--record-self-test") {
        let report = args.get(i + 1).map_or_else(|| std::env::temp_dir().join("cornermark-record-self-test.txt"), Into::into);
        cornermark::recording::self_test::run(report);
        return;
    }
    if headless && args.iter().any(|a| a == "--menu-panel") {
        cornermark::menu::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--menu-panel")).run();
    } else if headless && args.iter().any(|a| a == "--capture-overlay") {
        cornermark::capture::overlay::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--capture-overlay")).run();
    } else if headless && args.iter().any(|a| a == "--capture-countdown") {
        cornermark::capture::countdown::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--capture-countdown")).run();
    } else if headless && args.iter().any(|a| a == "--quick-access") {
        cornermark::quick_access::card::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--quick-access")).run();
    } else if headless && args.iter().any(|a| a == "--pin") {
        cornermark::pins::view::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--pin")).run();
    } else if headless && args.iter().any(|a| a == "--recording-bar") {
        cornermark::recording::controls::preview_app().args(args.into_iter().skip(1).filter(|a| a != "--recording-bar")).run();
    } else if headless && args.iter().any(|a| a == "--permission-window") {
        cornermark::permission::app().args(args.into_iter().skip(1).filter(|a| a != "--permission-window")).run();
    } else if headless {
        cornermark::app().run();
    } else {
        cornermark::run();
    }
}
