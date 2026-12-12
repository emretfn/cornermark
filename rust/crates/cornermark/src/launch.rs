//! Files the system opens with the app. macOS hands them to the running app (`App::on_open_files`).
//! Windows starts a process with each file as an argument (`"Cornermark.exe" "%1"`, which the
//! installer registers for Open With); the first process reads its own arguments, and a later
//! one passes its arguments to the first (`App::on_open_args`). Either way each file runs as
//! Swift's `perform(.openFile(url))`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::dispatch::{self, Outcome};
use crate::url_action::AppAction;
use crate::{Shell, links};

/// The files among a launch's arguments: every argument that is neither a flag nor a link,
/// made absolute against the launching process's folder `cwd`.
pub fn files(args: &[OsString], cwd: Option<&Path>) -> Vec<PathBuf> {
    args.iter()
        .filter(|a| {
            let text = a.to_string_lossy();
            !text.is_empty() && !text.starts_with('-') && !is_link(&text)
        })
        .map(|a| {
            let path = PathBuf::from(a);
            match cwd {
                Some(cwd) if path.is_relative() => cwd.join(path),
                _ => path,
            }
        })
        .collect()
}

/// `scheme://…` with a scheme of two or more characters (a drive letter is not a scheme).
fn is_link(arg: &str) -> bool {
    arg.split_once("://").is_some_and(|(scheme, _)| {
        scheme.len() >= 2
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// `App::on_open_files`: opens each file, as Swift `application(_:open:)` does a file URL.
pub(crate) fn on_open_files(s: &mut Shell, files: &[PathBuf], _: &mut rune::Tx) {
    open(s, files);
}

/// `App::on_open_args` (Windows): a later launch's files.
pub(crate) fn on_open_args(s: &mut Shell, launch: rune::LaunchArgs, _: &mut rune::Tx) {
    let files = files(&launch.args, launch.cwd.as_deref());
    open(s, &files);
}

pub(crate) fn open(s: &mut Shell, files: &[PathBuf]) {
    for file in files {
        let shown = file.display();
        let report = match dispatch::perform(&AppAction::OpenFile(file.clone()), s.features.as_mut()) {
            Outcome::Done => {
                // The dev build's link log says each file arrived (the installer check reads it).
                links::log(&format!("opened file {shown}"));
                None
            }
            Outcome::NotAvailableYet(feature) => {
                links::log(&format!("opened file {shown}: not available yet ({})", feature.name()));
                Some(format!("Not available yet: {}", feature.name()))
            }
        };
        s.last_link_report = report;
    }
}
