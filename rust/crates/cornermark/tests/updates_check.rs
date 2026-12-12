//! The update check in the running shell, headless (the scenarios of Swift
//! `HarnessShell/ChecksUpdates.swift`: flow, wiring, setting, launch notice). GitHub is a recorded
//! HTTP seam: the feed answers with real responses recorded from GitHub, and every request is kept,
//! so no test reaches the network.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::Shell;
use cornermark::actions::ActionId;
use cornermark::dispatch::{self, Outcome};
use cornermark::identity::{DEV, RELEASE};
use cornermark::menu::model::{self, PanelItem};
use cornermark::settings::{self, SettingsStore};
use cornermark::tray;
use cornermark::updates::feed::{Feed, HISTORY_URL, LATEST_URL, RecordedHttp};
use cornermark::updates::{FakeUi, StagedUpdate, UpdateError, UpdateService, UpdateState};
use cornermark::url_action::AppAction;
use cornermark_core::update::{AppRelease, AppVersion, ReleaseEntry};
use rune::{AppHandle, Env, Runtime};

const GITHUB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/updates/github");

fn recorded(name: &str) -> Vec<u8> {
    std::fs::read(format!("{GITHUB}/{name}")).expect("recorded response")
}

struct World {
    rt: Runtime<Shell>,
    handle: AppHandle<Shell>,
    http: Arc<RecordedHttp>,
    ui: Arc<FakeUi>,
}

/// The shell at `running`, its feed answering with GitHub's recorded latest release (0.6.0).
fn world(running: Option<AppVersion>) -> World {
    let app = cornermark::app();
    let handle = app.handle();
    let mut rt = app.headless_runtime((360.0, 160.0), Env::new(false, 1.0));
    let http = RecordedHttp::new();
    http.answer(LATEST_URL, 200, recorded("releases-latest.json"));
    http.answer(HISTORY_URL, 200, recorded("releases.json"));
    let ui = Arc::new(FakeUi::default());
    rt.state.settings = settings::shared(SettingsStore::memory());
    rt.state.updates.service = Arc::new(Feed::new(http.clone(), running));
    rt.state.updates.ui = ui.clone();
    rt.frame(0.0);
    World { rt, handle, http, ui }
}

fn v(major: u64, minor: u64, patch: u64) -> Option<AppVersion> {
    Some(AppVersion::new(major, minor, patch))
}

impl World {
    /// Runs frames until `done` holds, as the answer arrives from the request's thread.
    fn wait(&mut self, done: impl Fn(&Shell) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            self.rt.frame(1.0 / 60.0);
            if done(&self.rt.state) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    fn settle(&mut self) {
        assert!(self.wait(|s| !matches!(s.updates.state, UpdateState::Checking { .. })), "the check never finished");
    }

    fn run(&mut self, f: impl FnOnce(&mut Shell, &mut rune::Tx) + Send + 'static) {
        self.handle.update(f);
        self.rt.frame(1.0 / 60.0);
    }

    fn set(&mut self, f: impl FnOnce(&mut settings::Settings)) {
        settings::lock(&self.rt.state.settings).update(f);
    }

    fn version(&self) -> Option<String> {
        match &self.rt.state.updates.state {
            UpdateState::Available(r) => Some(r.version.to_string()),
            _ => None,
        }
    }
}

#[test]
fn with_the_setting_on_the_launch_check_finds_the_newer_release() {
    let mut w = world(v(0, 5, 0));
    w.run(|s, _| s.check_for_updates_if_wanted());
    w.settle();
    assert_eq!(w.version().as_deref(), Some("0.6.0"));
    assert_eq!(w.http.requests().len(), 1);
    assert_eq!(w.http.requests()[0].url, LATEST_URL);
    assert_eq!(w.ui.notices(), ["Cornermark 0.6.0 is available. Install it from the menu."]);
    assert!(w.ui.confirmations().is_empty() && w.ui.alerts().is_empty(), "an automatic find asks nothing");
    assert_eq!(w.rt.state.panel_inputs().update, model::UpdateState::Available { version: "0.6.0".into() }, "the panel offers it");
}

#[test]
fn with_the_setting_off_nothing_asks_github_but_a_manual_check_still_works() {
    let mut w = world(v(0, 5, 0));
    w.set(|s| s.check_for_updates_automatically = false);
    w.run(|s, _| s.check_for_updates_if_wanted());
    for _ in 0..10 {
        w.rt.frame(1.0 / 60.0);
    }
    assert!(w.http.requests().is_empty(), "the setting is off, yet GitHub was asked");
    assert_eq!(w.rt.state.updates.state, UpdateState::Idle);

    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.http.requests().len(), 1, "the menu's Check for Updates ignores the setting");
    assert_eq!(w.ui.confirmations().len(), 1, "a manual check that finds an update asks right away");
    assert_eq!(w.version().as_deref(), Some("0.6.0"), "Later keeps it available");
}

#[test]
fn turning_the_setting_back_on_lets_the_daily_check_run() {
    let mut w = world(v(0, 5, 0));
    w.set(|s| s.check_for_updates_automatically = false);
    w.run(|s, _| s.check_for_updates_if_wanted());
    w.set(|s| s.check_for_updates_automatically = true);
    w.run(|s, _| s.check_for_updates_if_wanted());
    w.settle();
    assert_eq!(w.http.requests().len(), 1);
    assert_eq!(w.version().as_deref(), Some("0.6.0"));
}

#[test]
fn every_request_carries_only_the_app_name_and_version_as_its_user_agent() {
    let mut w = world(v(0, 5, 0));
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    let requests = w.http.requests();
    assert_eq!(requests.len(), 1);
    let headers: Vec<(&str, &str)> = requests[0].headers.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    assert_eq!(headers, [("User-Agent", "Cornermark/0.5.0"), ("Accept", "application/vnd.github+json")]);
}

#[test]
fn a_later_automatic_check_neither_asks_github_nor_announces_again() {
    let mut w = world(v(0, 5, 0));
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    w.run(|s, _| s.check_for_updates_automatically());
    w.rt.frame(1.0 / 60.0);
    assert_eq!(w.http.requests().len(), 1);
    assert_eq!(w.ui.notices().len(), 1);
}

#[test]
fn the_latest_version_is_up_to_date() {
    let mut w = world(v(0, 6, 0));
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.rt.state.updates.state, UpdateState::Idle);
    assert_eq!(w.ui.notices(), ["Cornermark is up to date"]);
    assert!(w.ui.confirmations().is_empty() && w.ui.alerts().is_empty());

    // A newer app than the latest release, and a project with no release yet, are up to date too.
    let mut w = world(v(0, 7, 0));
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.ui.notices(), ["Cornermark is up to date"]);
    let mut w = world(v(0, 5, 0));
    w.http.answer(LATEST_URL, 404, r#"{"message": "Not Found"}"#);
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.ui.notices(), ["Cornermark is up to date"]);
}

#[test]
fn a_release_whose_dmg_is_not_uploaded_yet_is_ignored() {
    let mut w = world(v(0, 5, 0));
    let mut latest: serde_json::Value = serde_json::from_slice(&recorded("releases-latest.json")).unwrap();
    latest["assets"] = serde_json::json!([]);
    w.http.answer(LATEST_URL, 200, latest.to_string());
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    assert_eq!(w.rt.state.updates.state, UpdateState::Idle);
    assert!(w.ui.notices().is_empty());
}

#[test]
fn an_automatic_failure_is_silent_and_a_manual_one_says_why() {
    let mut w = world(v(0, 5, 0));
    w.http.fail(LATEST_URL, "offline");
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    assert_eq!(w.rt.state.updates.state, UpdateState::Idle);
    assert!(w.ui.alerts().is_empty() && w.ui.notices().is_empty());

    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    let alerts = w.ui.alerts();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].title, "Cornermark could not check for updates");
    assert_eq!(alerts[0].message, "Cornermark could not reach GitHub. offline");
    assert!(!alerts[0].offers_release_page);

    w.http.answer(LATEST_URL, 500, "");
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.ui.alerts()[1].message, "Cornermark could not reach GitHub. GitHub answered 500.");

    w.http.answer(LATEST_URL, 200, "<html>");
    w.run(|s, tx| s.perform_update(tx));
    w.settle();
    assert_eq!(w.ui.alerts()[2].message, "GitHub sent an answer Cornermark could not read.");
}

#[test]
fn an_app_with_no_known_version_does_not_ask_github() {
    let mut w = world(None);
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    assert!(w.http.requests().is_empty());
    assert_eq!(w.rt.state.updates.state, UpdateState::Idle);
}

#[test]
fn checking_shows_in_the_panel_and_choosing_it_again_meanwhile_does_nothing() {
    let mut w = world(v(0, 5, 0));
    w.http.delay(Duration::from_millis(200));
    w.run(|s, tx| s.perform_update(tx));
    assert_eq!(w.rt.state.updates.state, UpdateState::Checking { manual: true });
    // The panel draws this as a disabled "Checking for Updates…" row (tests/menu_model.rs).
    assert_eq!(w.rt.state.panel_inputs().update, model::UpdateState::Checking { manual: true });
    w.run(|s, tx| s.perform_update(tx));
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    assert_eq!(w.http.requests().len(), 1);
}

/// The feed's check, with installing as the test says: staging answers `stage` (after
/// `delay`), and every install is kept.
struct Installs {
    feed: Feed,
    stage: Mutex<Result<(), UpdateError>>,
    install: Mutex<Result<(), UpdateError>>,
    delay: Duration,
    staged: Mutex<Vec<String>>,
    installed: Mutex<Vec<String>>,
}

impl UpdateService for Installs {
    fn current_version(&self) -> Option<AppVersion> {
        self.feed.current_version()
    }
    fn latest_release(&self) -> Result<Option<AppRelease>, UpdateError> {
        self.feed.latest_release()
    }
    fn release_history(&self) -> Result<Vec<ReleaseEntry>, UpdateError> {
        self.feed.release_history()
    }
    fn stage(&self, release: &AppRelease) -> Result<StagedUpdate, UpdateError> {
        std::thread::sleep(self.delay);
        self.staged.lock().unwrap().push(release.version.to_string());
        self.stage.lock().unwrap().clone().map(|()| StagedUpdate::fake(release.clone()))
    }
    fn install_and_relaunch(&self, staged: StagedUpdate) -> Result<(), UpdateError> {
        self.installed.lock().unwrap().push(staged.release.version.to_string());
        self.install.lock().unwrap().clone()
    }
}

/// The shell at 0.5.0 with GitHub's 0.6.0 available, installing through `installs`.
fn installing(stage: Result<(), UpdateError>, install: Result<(), UpdateError>, delay: Duration) -> (World, Arc<Installs>) {
    let mut w = world(v(0, 5, 0));
    let installs = Arc::new(Installs {
        feed: Feed::new(w.http.clone(), v(0, 5, 0)),
        stage: Mutex::new(stage),
        install: Mutex::new(install),
        delay,
        staged: Mutex::default(),
        installed: Mutex::default(),
    });
    w.rt.state.updates.service = installs.clone();
    w.run(|s, _| s.check_for_updates_automatically());
    w.settle();
    w.ui.notices.lock().unwrap().clear();
    (w, installs)
}

#[test]
fn declining_the_install_question_changes_nothing() {
    let (mut w, installs) = installing(Ok(()), Ok(()), Duration::ZERO);
    w.run(|s, tx| s.perform_update(tx));
    assert_eq!(w.ui.confirmations().len(), 1, "an available update asks without a new check");
    for _ in 0..10 {
        w.rt.frame(1.0 / 60.0);
    }
    assert!(installs.staged.lock().unwrap().is_empty());
    assert_eq!(w.version().as_deref(), Some("0.6.0"), "Later keeps it available");
    assert!(w.rt.take_url_requests().is_empty());
}

#[test]
fn install_downloads_while_the_menu_says_installing_then_installs_and_relaunches() {
    let (mut w, installs) = installing(Ok(()), Ok(()), Duration::from_millis(300));
    *w.ui.confirm_answer.lock().unwrap() = true;
    w.run(|s, tx| s.perform_update(tx));
    assert!(matches!(&w.rt.state.updates.state, UpdateState::Installing(r) if r.version.to_string() == "0.6.0"));
    assert_eq!(w.rt.state.panel_inputs().update, model::UpdateState::Installing { version: "0.6.0".into() });
    assert_eq!(w.ui.notices(), ["Downloading Cornermark 0.6.0"]);
    w.run(|s, tx| s.perform_update(tx));
    assert_eq!(w.ui.confirmations().len(), 1, "choosing it again while installing does nothing");

    assert!(w.wait(|_| !installs.installed.lock().unwrap().is_empty()), "never installed");
    assert_eq!(*installs.staged.lock().unwrap(), ["0.6.0"]);
    assert_eq!(*installs.installed.lock().unwrap(), ["0.6.0"]);
    assert!(w.ui.alerts().is_empty());
    assert!(w.rt.take_url_requests().is_empty());
}

#[test]
fn a_failed_download_keeps_the_update_available_and_offers_the_release_page() {
    let (mut w, installs) = installing(Err(UpdateError::SignatureMismatch), Ok(()), Duration::ZERO);
    *w.ui.confirm_answer.lock().unwrap() = true;
    *w.ui.alert_answer.lock().unwrap() = true;
    w.run(|s, tx| s.perform_update(tx));
    assert!(w.wait(|s| matches!(s.updates.state, UpdateState::Available(_))), "the update must stay available");
    assert!(installs.installed.lock().unwrap().is_empty(), "nothing installed");
    let alerts = w.ui.alerts();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].title, "Cornermark could not install the update");
    assert_eq!(alerts[0].message, "The downloaded app is not signed by the same certificate as this one, so it was not installed.");
    assert!(alerts[0].offers_release_page);
    w.rt.frame(1.0 / 60.0);
    assert_eq!(w.rt.take_url_requests(), ["https://github.com/emretfn/cornermark/releases/tag/v0.6.0"]);
}

#[test]
fn a_failed_swap_says_where_and_cancel_opens_nothing() {
    let path = "/Applications/Cornermark.app";
    let (mut w, installs) = installing(Ok(()), Err(UpdateError::CannotReplace(path.into())), Duration::ZERO);
    *w.ui.confirm_answer.lock().unwrap() = true;
    w.run(|s, tx| s.perform_update(tx));
    assert!(w.wait(|_| !installs.installed.lock().unwrap().is_empty()), "never tried to install");
    assert!(w.wait(|s| matches!(s.updates.state, UpdateState::Available(_))));
    assert_eq!(
        w.ui.alerts()[0].message,
        "Cornermark cannot replace itself at /Applications/Cornermark.app. Move it to the Applications folder, or install the update by hand."
    );
    w.rt.frame(1.0 / 60.0);
    assert!(w.rt.take_url_requests().is_empty());
}

#[test]
fn the_feed_installs_the_announced_release_s_own_manifest_and_needs_its_dmg() {
    let http = RecordedHttp::new();
    http.answer(LATEST_URL, 200, recorded("releases-latest.json"));
    let feed = Feed::new(http, v(0, 5, 0));
    let release = feed.latest_release().unwrap().unwrap();
    assert_eq!(feed.manifest_url(&release), "https://github.com/emretfn/cornermark/releases/download/v0.6.0/latest.json");
    // A feed with no installer (not running from a bundle) cannot tell a genuine update.
    assert_eq!(feed.stage(&release).err(), Some(UpdateError::SelfNotReleaseSigned));
    let mut no_dmg = release.clone();
    no_dmg.dmg_url = None;
    assert_eq!(feed.stage(&no_dmg).err(), Some(UpdateError::NoDownload));
}

#[test]
fn the_panel_row_and_the_link_run_a_check_through_the_app_s_features() {
    let mut w = world(v(0, 6, 0));
    w.run(|s, tx| s.perform(PanelItem::Action(ActionId::CheckForUpdates), tx));
    w.settle();
    assert!(w.wait(|_| true));
    assert_eq!(w.http.requests().len(), 1, "the panel row runs a check");

    let mut features = std::mem::take(&mut w.rt.state.features);
    assert_eq!(dispatch::perform(&AppAction::CheckForUpdates, features.as_mut()), Outcome::Done);
    w.rt.state.features = features;
    w.rt.frame(1.0 / 60.0);
    w.settle();
    assert_eq!(w.http.requests().len(), 2, "cornermark://check-for-updates runs one too");
    assert_eq!(w.ui.notices(), ["Cornermark is up to date", "Cornermark is up to date"]);
}

#[test]
fn an_update_puts_its_label_beside_the_menu_bar_icon() {
    let available = model::UpdateState::Available { version: "0.6.0".into() };
    let installing = model::UpdateState::Installing { version: "0.6.0".into() };
    assert_eq!(tray::status_title(RELEASE, &model::UpdateState::Idle, None), "");
    assert_eq!(tray::status_title(RELEASE, &model::UpdateState::Checking { manual: false }, None), "");
    assert_eq!(tray::status_title(RELEASE, &available, None), "Update");
    assert_eq!(tray::status_title(RELEASE, &installing, None), "Updating\u{2026}");
    assert_eq!(tray::status_title(DEV, &model::UpdateState::Idle, None), "DEV");
    assert_eq!(tray::status_title(DEV, &available, None), "DEV Update");
    assert_eq!(tray::accessibility_label(RELEASE, &available, None), "Cornermark, update available");
    assert_eq!(tray::accessibility_label(RELEASE, &model::UpdateState::Idle, None), "Cornermark");
    assert_eq!(tray::accessibility_label(DEV, &installing, None), "Cornermark Dev, update available");
}

#[test]
fn after_an_update_the_next_launch_says_so_once() {
    let launch = |stored: Option<&str>, running: Option<AppVersion>| {
        let mut w = world(running);
        let stored = stored.map(str::to_owned);
        w.set(move |s| s.last_run_version = stored);
        w.run(|s, _| s.announce_update_if_needed());
        (w.ui.notices(), settings::lock(&w.rt.state.settings).value().last_run_version.clone())
    };
    assert_eq!(launch(Some("0.2.1"), v(0, 3, 0)), (vec!["Updated to Cornermark 0.3.0".to_owned()], Some("0.3.0".into())));
    assert_eq!(launch(None, v(0, 2, 1)), (vec![], Some("0.2.1".into())), "a first run shows nothing");
    assert_eq!(launch(Some("0.2.1"), v(0, 2, 1)), (vec![], Some("0.2.1".into())));
    assert_eq!(launch(Some("0.3.0"), v(0, 2, 1)), (vec![], Some("0.2.1".into())), "an older version is remembered");
    assert_eq!(launch(Some("next"), v(0, 2, 1)), (vec![], Some("0.2.1".into())));
    assert_eq!(launch(Some("0.2.1"), None), (vec![], Some("0.2.1".into())), "no known version changes nothing");
}

#[test]
fn the_shell_on_its_own_never_reaches_the_network() {
    // A shell nobody gave a feed (every other test of the app) has the development build's
    // updater, which answers without a request.
    let app = cornermark::app();
    let handle = app.handle();
    let mut rt = app.headless_runtime((360.0, 160.0), Env::new(false, 1.0));
    rt.state.settings = settings::shared(SettingsStore::memory());
    handle.update(|s, tx| s.perform_update(tx));
    for _ in 0..200 {
        rt.frame(1.0 / 60.0);
        if rt.state.updates.state == UpdateState::Idle {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(rt.state.updates.state, UpdateState::Idle);
}
