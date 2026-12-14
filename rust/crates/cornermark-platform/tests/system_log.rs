//! The unified log carries a line under Cornermark's subsystem, as Swift's `Log.shell` does, so
//! the verify scripts read it with `log show`.

#[cfg(target_os = "macos")]
#[test]
fn a_line_reaches_the_unified_log_under_the_subsystem() {
    use cornermark_platform::{LogLevel, system_log};
    let subsystem = "local.emretufan.cornermark";
    let line = format!("platform test line pid={} at={:?}", std::process::id(), std::time::Instant::now());
    system_log(subsystem, "shell", LogLevel::Notice, &line);
    let predicate = format!("subsystem == \"{subsystem}\" AND category == \"shell\" AND eventMessage == \"{line}\"");
    // The log store takes a moment to show a new line.
    for _ in 0..20 {
        let out = std::process::Command::new("/usr/bin/log")
            .args(["show", "--last", "2m", "--style", "compact", "--predicate", &predicate])
            .output()
            .expect("log show runs");
        if String::from_utf8_lossy(&out.stdout).contains(&line) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    panic!("the line is not in the unified log: {line}");
}
