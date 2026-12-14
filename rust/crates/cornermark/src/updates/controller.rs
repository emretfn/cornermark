//! The check, as the shell runs it (Swift `UpdateController` and `AppCoordinator`'s
//! `checkForUpdatesIfWanted`, `announceUpdateIfNeeded`). The request runs on a thread of its own;
//! its answer comes back to the shell on the UI thread.

use crate::capture::output::Hud;
use std::sync::Arc;
use std::time::Duration;

use cornermark_core::update::{AppRelease, AppVersion};
use cornermark_l10n::{tr, tr_args};
use rune::{AppHandle, Tx};

use super::{StagedUpdate, UpdateAlert, UpdateError, UpdateService, UpdateState};
use crate::Shell;
use crate::settings::lock;

/// How often the running app checks again (Swift's 24 h maintenance timer).
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// A release counts only when it is newer than this app and its DMG is already uploaded. An app
/// with no known version asks nothing.
fn newer_release(service: &dyn UpdateService) -> Result<Option<AppRelease>, UpdateError> {
    let Some(current) = service.current_version() else { return Ok(None) };
    Ok(service.latest_release()?.filter(|r| r.version > current && r.dmg_url.is_some()))
}

impl Shell {
    /// The launch and daily check: runs only when Settings > General allows it.
    pub fn check_for_updates_if_wanted(&mut self) {
        if lock(&self.settings).value().check_for_updates_automatically {
            self.check_for_updates_automatically();
        }
    }

    /// The background check. Only starts from idle and never bothers the user with a failure.
    pub fn check_for_updates_automatically(&mut self) {
        if self.updates.state != UpdateState::Idle {
            return;
        }
        self.set_update_state(UpdateState::Checking { manual: false });
        self.run_check(false);
    }

    /// The menu and link entry (Swift `UpdateController.perform`): idle checks, an available
    /// update asks to install, anything else is busy. Works whatever the setting says.
    pub fn perform_update(&mut self, tx: &mut Tx) {
        match self.updates.state.clone() {
            UpdateState::Idle => {
                self.set_update_state(UpdateState::Checking { manual: true });
                self.run_check(true);
            }
            UpdateState::Available(release) => self.confirm_and_install(release, tx),
            UpdateState::Checking { .. } | UpdateState::Installing(_) => {}
        }
    }

    fn run_check(&mut self, manual: bool) {
        let service = Arc::clone(&self.updates.service);
        let Some(handle) = self.updates.handle.clone() else {
            // Only a shell built outside `app()` has no handle; it cannot hear back.
            self.set_update_state(UpdateState::Idle);
            return;
        };
        std::thread::spawn(move || {
            let result = newer_release(service.as_ref());
            handle.update(move |s, tx| s.finish_check(manual, result, tx));
        });
    }

    fn finish_check(&mut self, manual: bool, result: Result<Option<AppRelease>, UpdateError>, tx: &mut Tx) {
        let ui = Arc::clone(&self.updates.ui);
        match result {
            Err(error) => {
                self.set_update_state(UpdateState::Idle);
                crate::log::error(&format!("{}update check failed: {error:?}", if manual { "" } else { "automatic " }));
                if manual {
                    ui.alert(&UpdateAlert {
                        title: tr("Cornermark could not check for updates"),
                        message: error.message(),
                        offers_release_page: false,
                    });
                }
            }
            Ok(None) => {
                self.set_update_state(UpdateState::Idle);
                if manual {
                    ui.notice(Hud::done(&tr("Cornermark is up to date")));
                }
            }
            Ok(Some(release)) => {
                self.set_update_state(UpdateState::Available(release.clone()));
                if manual {
                    self.confirm_and_install(release, tx);
                } else {
                    ui.notice(Hud {
                        message: tr_args(
                            "Cornermark {version} is available. Install it from the menu.",
                            &[("version", release.version.to_string().into())],
                        ),
                        symbol: "arrow.down.circle.fill",
                    });
                }
            }
        }
    }

    /// Asks, then installs (Swift `confirmAndInstall`): the download and its checks run on a thread
    /// of their own; then the update goes in place, the app relaunches and this copy quits. A
    /// failure keeps the update available and offers the release page.
    fn confirm_and_install(&mut self, release: AppRelease, tx: &mut Tx) {
        let running = self.updates.service.current_version();
        if !self.updates.ui.confirm(&release, running) {
            return;
        }
        let Some(handle) = self.updates.handle.clone() else {
            // Only a shell built outside `app()` has no handle; it cannot hear back.
            return self.fail_install(release, UpdateError::RelaunchFailed, tx);
        };
        self.set_update_state(UpdateState::Installing(release.clone()));
        self.updates.ui.notice(Hud {
            message: tr_args("Downloading Cornermark {version}", &[("version", release.version.to_string().into())]),
            symbol: "arrow.down.circle.fill",
        });
        let service = Arc::clone(&self.updates.service);
        std::thread::spawn(move || {
            let staged = service.stage(&release);
            handle.update(move |s, tx| s.finish_install(release, staged, tx));
        });
    }

    fn finish_install(&mut self, release: AppRelease, staged: Result<StagedUpdate, UpdateError>, tx: &mut Tx) {
        // Swift closes open editors here; no editor is ported yet.
        match staged.and_then(|staged| self.updates.service.install_and_relaunch(staged)) {
            Ok(()) => tx.quit(),
            Err(error) => self.fail_install(release, error, tx),
        }
    }

    fn fail_install(&mut self, release: AppRelease, error: UpdateError, tx: &mut Tx) {
        crate::log::error(&format!("update failed: {error:?}"));
        self.set_update_state(UpdateState::Available(release.clone()));
        let alert =
            UpdateAlert { title: tr("Cornermark could not install the update"), message: error.message(), offers_release_page: true };
        if self.updates.ui.alert(&alert)
            && let Err(e) = tx.open_url(&release.page_url)
        {
            crate::log::error(&format!("could not open the release page: {e:?}"));
        }
    }

    /// Says so after an update, then remembers the running version. A first run has nothing to
    /// compare with (Swift `announceUpdateIfNeeded`).
    pub fn announce_update_if_needed(&mut self) {
        let Some(current) = self.updates.service.current_version() else { return };
        let previous = lock(&self.settings).value().last_run_version.clone();
        if previous.as_deref().and_then(AppVersion::parse).is_some_and(|p| current > p) {
            self.updates.ui.notice(Hud::done(&tr_args("Updated to Cornermark {version}", &[("version", current.to_string().into())])));
        }
        lock(&self.settings).update(|s| s.last_run_version = Some(current.to_string()));
    }

    /// Changes the state; a change shows in the menu bar and in an open menu panel.
    fn set_update_state(&mut self, state: UpdateState) {
        if self.updates.state == state {
            return;
        }
        self.updates.state = state;
        crate::tray::show_update(&self.updates.state.panel());
        crate::panel::refresh(self.panel_inputs());
    }
}

/// What the running app does at launch (Swift `startMaintenance`, its update half): announce an
/// update that just landed, check, then check again every day.
pub(crate) fn start(handle: &AppHandle<Shell>) {
    handle.update(|s, _| {
        s.announce_update_if_needed();
        s.check_for_updates_if_wanted();
    });
    let handle = handle.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(CHECK_INTERVAL);
            handle.update(|s, _| s.check_for_updates_if_wanted());
        }
    });
}
