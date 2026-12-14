//! The app's log (Swift `Log.shell`: `Logger(subsystem: "local.emretufan.cornermark", category:
//! "shell")`). Each line keeps Swift's wording (`launch pid=… isolated=… screenPermission=…`), goes
//! to the unified log on macOS, where the verify scripts read it, and to standard error.

use cornermark_platform::LogLevel;

/// Swift's subsystem, the same for the release and dev builds.
pub const SUBSYSTEM: &str = "local.emretufan.cornermark";

fn write(level: LogLevel, line: &str) {
    cornermark_platform::system_log(SUBSYSTEM, "shell", level, line);
    eprintln!("cornermark: {line}");
}

/// Swift `Log.shell.info`.
pub fn info(line: &str) {
    write(LogLevel::Info, line);
}

/// Swift `Log.shell.notice`.
pub fn notice(line: &str) {
    write(LogLevel::Notice, line);
}

/// Swift `Log.shell.error`.
pub fn error(line: &str) {
    write(LogLevel::Error, line);
}

/// Swift `Log.shell.fault`.
pub fn fault(line: &str) {
    write(LogLevel::Fault, line);
}
