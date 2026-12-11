//! The update check (Swift `UpdateController`, `UpdateState`, `UpdateError`): at launch and once
//! a day when Settings > General allows it, and on demand from the menu panel or a link. What it
//! finds shows in the menu panel and beside the menu bar icon.
//!
//! - [`feed`]: GitHub's release feed over HTTP, behind the [`feed::Http`] seam.
//! - [`controller`]: the check itself, as methods of [`crate::Shell`].
//!
//! Installing (download, verify, swap, relaunch) is milestone 8 (M3). Until then, choosing
//! Install opens the release page, where the DMG can be downloaded.

pub mod controller;
pub mod feed;

use std::sync::{Arc, Mutex};

use cornermark_core::update::{AppRelease, AppVersion, ReleaseEntry, ReleaseNotes};
use cornermark_l10n::{tr, tr_args};
use rune::{AppHandle, MessageButton, MessageDialog};

use crate::Shell;
use crate::menu::model;

/// Where the updater is (Swift `UpdateState`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking {
        manual: bool,
    },
    Available(AppRelease),
    Installing(AppRelease),
}

impl UpdateState {
    /// The state as the menu panel draws it.
    pub fn panel(&self) -> model::UpdateState {
        match self {
            UpdateState::Idle => model::UpdateState::Idle,
            UpdateState::Checking { manual } => model::UpdateState::Checking { manual: *manual },
            UpdateState::Available(r) => model::UpdateState::Available { version: r.version.to_string() },
            UpdateState::Installing(r) => model::UpdateState::Installing { version: r.version.to_string() },
        }
    }
}

/// Why a check failed (Swift `UpdateError`; the install errors arrive with the installer, M3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    BadResponse,
    /// No answer, or an answer other than 200/404; the words say which.
    Network(String),
}

impl UpdateError {
    /// What the alert says.
    pub fn message(&self) -> String {
        match self {
            UpdateError::BadResponse => tr("GitHub sent an answer Cornermark could not read."),
            UpdateError::Network(detail) => tr_args("Cornermark could not reach GitHub. {detail}", &[("detail", detail.as_str().into())]),
        }
    }
}

/// Finds releases (Swift `UpdateServicing`, the reading half).
pub trait UpdateService: Send + Sync {
    /// The running app's version; none when unknown, and then nothing is checked.
    fn current_version(&self) -> Option<AppVersion>;
    /// None when the project has no release yet.
    fn latest_release(&self) -> Result<Option<AppRelease>, UpdateError>;
    /// The published releases, newest first.
    fn release_history(&self) -> Result<Vec<ReleaseEntry>, UpdateError>;
}

/// The development build's updater: it never asks GitHub (Swift `NoUpdates`), so What's New has
/// nothing to show there either.
pub struct NoUpdates;

impl UpdateService for NoUpdates {
    fn current_version(&self) -> Option<AppVersion> {
        running_version()
    }
    fn latest_release(&self) -> Result<Option<AppRelease>, UpdateError> {
        Ok(None)
    }
    fn release_history(&self) -> Result<Vec<ReleaseEntry>, UpdateError> {
        Ok(Vec::new())
    }
}

/// This build's version (Swift `CFBundleShortVersionString`).
pub fn running_version() -> Option<AppVersion> {
    AppVersion::parse(env!("CARGO_PKG_VERSION"))
}

/// The updater the running app uses: GitHub for the release build, none for the dev build.
pub fn live_service() -> Arc<dyn UpdateService> {
    if crate::identity::current() == crate::identity::RELEASE { Arc::new(feed::Feed::live(running_version())) } else { Arc::new(NoUpdates) }
}

/// A section title as a reader sees it: the app's two names follow the language, any other is
/// the release's own text (Swift `ReleaseNotes.Section.displayTitle`).
pub fn display_title(title: &str) -> String {
    match title {
        "New" => tr("New"),
        "Fixed" => tr("Fixed"),
        other => other.to_owned(),
    }
}

/// Each section title on its own line, then one `•` line per item (Swift `ReleaseNotes.plainText`).
pub fn plain_text(notes: &ReleaseNotes) -> String {
    notes
        .sections
        .iter()
        .map(|s| {
            let mut lines = Vec::new();
            if !s.title.is_empty() {
                lines.push(display_title(&s.title));
            }
            lines.extend(s.items.iter().map(|i| format!("\u{2022} {i}")));
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The notes as readable text, cut at a line break so a long changelog still fits in an alert
/// (Swift `AppRelease.notesSummary`).
pub fn notes_summary(release: &AppRelease, max_characters: usize) -> String {
    let text = plain_text(&ReleaseNotes::parse(&release.notes));
    if text.chars().count() <= max_characters {
        return text;
    }
    let end = text.char_indices().nth(max_characters).map_or(text.len(), |(i, _)| i);
    let head = &text[..end];
    let cut = head.rfind('\n').or_else(|| head.rfind(' ')).unwrap_or(head.len());
    format!("{}\u{2026}", head[..cut].trim())
}

/// What the app tells the user when an update step fails (Swift `UpdateAlert`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateAlert {
    pub title: String,
    pub message: String,
    /// Whether the alert has a button that opens the release page.
    pub offers_release_page: bool,
}

/// What the updater shows outside the menu: short notices (Swift's HUD), the install question and
/// failure alerts.
pub trait UpdateUi: Send + Sync {
    fn notice(&self, text: &str);
    /// Asks whether to install `release`; true for Install and Relaunch.
    fn confirm(&self, release: &AppRelease, running: Option<AppVersion>) -> bool;
    /// Shows a failure; true when the user asks for the release page.
    fn alert(&self, alert: &UpdateAlert) -> bool;
}

/// The running app's: native message dialogs. Notices go to the log until the HUD is ported (C2).
pub struct LiveUi;

impl UpdateUi for LiveUi {
    fn notice(&self, text: &str) {
        eprintln!("cornermark: {text}");
    }

    fn confirm(&self, release: &AppRelease, running: Option<AppVersion>) -> bool {
        let installed = running
            .map_or_else(|| tr("You have an unknown version."), |v| tr_args("You have {version}.", &[("version", v.to_string().into())]));
        let notes = notes_summary(release, 600);
        let detail = if notes.is_empty() { installed } else { format!("{installed}\n\n{notes}") };
        MessageDialog::info(tr_args("Cornermark {version} is available", &[("version", release.version.to_string().into())]))
            .detail(detail)
            .button(MessageButton::default_action(tr("Install and Relaunch")))
            .button(MessageButton::cancel(tr("Later")))
            .show()
            == Some(0)
    }

    fn alert(&self, alert: &UpdateAlert) -> bool {
        let mut dialog = MessageDialog::warning(alert.title.clone()).detail(alert.message.clone());
        if alert.offers_release_page {
            dialog = dialog.button(MessageButton::default_action(tr("Open Release Page"))).button(MessageButton::cancel(tr("Cancel")));
        } else {
            dialog = dialog.button(MessageButton::default_action(tr("OK")));
        }
        dialog.show() == Some(0) && alert.offers_release_page
    }
}

/// Keeps what the updater showed, and answers its questions as told (tests).
#[derive(Default)]
pub struct FakeUi {
    pub notices: Mutex<Vec<String>>,
    pub confirmations: Mutex<Vec<AppRelease>>,
    pub alerts: Mutex<Vec<UpdateAlert>>,
    pub confirm_answer: Mutex<bool>,
    pub alert_answer: Mutex<bool>,
}

impl FakeUi {
    pub fn notices(&self) -> Vec<String> {
        self.notices.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn confirmations(&self) -> Vec<AppRelease> {
        self.confirmations.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn alerts(&self) -> Vec<UpdateAlert> {
        self.alerts.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl UpdateUi for FakeUi {
    fn notice(&self, text: &str) {
        self.notices.lock().unwrap_or_else(|e| e.into_inner()).push(text.to_owned());
    }
    fn confirm(&self, release: &AppRelease, _: Option<AppVersion>) -> bool {
        self.confirmations.lock().unwrap_or_else(|e| e.into_inner()).push(release.clone());
        *self.confirm_answer.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn alert(&self, alert: &UpdateAlert) -> bool {
        self.alerts.lock().unwrap_or_else(|e| e.into_inner()).push(alert.clone());
        *self.alert_answer.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The updater's part of the shell's state.
pub struct Updates {
    pub state: UpdateState,
    pub service: Arc<dyn UpdateService>,
    pub ui: Arc<dyn UpdateUi>,
    /// Posts a finished check back to the shell. Set by [`crate::app`].
    pub(crate) handle: Option<AppHandle<Shell>>,
}

impl Default for Updates {
    /// Never touches the network: the running app swaps in [`live_service`], tests a recorded feed.
    fn default() -> Self {
        Updates { state: UpdateState::Idle, service: Arc::new(NoUpdates), ui: Arc::new(FakeUi::default()), handle: None }
    }
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updates").field("state", &self.state).finish_non_exhaustive()
    }
}
