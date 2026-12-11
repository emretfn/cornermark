//! What's New drawn headless (the window scenarios of Swift `HarnessShell/ChecksUpdates.swift`
//! `checkWhatsNew`). The release notes come from GitHub's recorded history (six releases, 0.2.0 to
//! 0.6.0) through the recorded HTTP seam; nothing reaches GitHub, nothing is shown on screen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cornermark::updates::feed::{Feed, HISTORY_URL, RecordedHttp};
use cornermark::whats_new::{self, HEIGHT, OPEN_RELEASES_KEY, RELEASES_PAGE, SCROLL_KEY, WIDTH, WhatsNewWindow};
use cornermark_core::update::{AppVersion, WhatsNewContent};
use rune::{ElementInfo, Env, Runtime};

const GITHUB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/updates/github");

struct World {
    rt: Runtime<WhatsNewWindow>,
    http: Arc<RecordedHttp>,
}

fn world(running: Option<AppVersion>, answer: impl FnOnce(&RecordedHttp)) -> World {
    let http = RecordedHttp::new();
    answer(&http);
    let app = whats_new::app(Arc::new(Feed::new(http.clone(), running)));
    let mut rt = app.headless_runtime((WIDTH, HEIGHT), Env::new(false, 1.0));
    rt.frame(0.0);
    World { rt, http }
}

fn recorded(http: &RecordedHttp) {
    http.answer(HISTORY_URL, 200, std::fs::read(format!("{GITHUB}/releases.json")).unwrap());
}

impl World {
    fn open(&mut self) {
        self.rt.state.reload();
        self.rt.frame(1.0 / 60.0);
    }

    fn settle(&mut self) {
        let start = Instant::now();
        while self.rt.state.content == WhatsNewContent::Loading && start.elapsed() < Duration::from_secs(5) {
            self.rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
        assert_ne!(self.rt.state.content, WhatsNewContent::Loading, "the notes never arrived");
    }

    fn texts(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    fn find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }
}

fn versions(texts: &[String]) -> Vec<&str> {
    texts.iter().filter(|t| t.starts_with("Version ")).map(String::as_str).collect()
}

#[test]
fn nothing_is_fetched_until_it_opens_then_it_loads_and_shows_the_notes() {
    let mut w = world(Some(AppVersion::new(0, 5, 0)), |h| {
        recorded(h);
        h.delay(Duration::from_millis(150));
    });
    assert!(w.http.requests().is_empty(), "nothing is fetched until it is asked for");
    w.open();
    assert_eq!(w.rt.state.content, WhatsNewContent::Loading);
    assert_eq!(w.texts(), ["Loading release notes\u{2026}"], "opening shows loading straight away");
    w.settle();

    let texts = w.texts();
    assert_eq!(
        versions(&texts),
        ["Version 0.5.0", "Version 0.4.0", "Version 0.3.0", "Version 0.2.1", "Version 0.2.0"],
        "newest first, nothing above the running 0.5.0"
    );
    for t in
        ["New", "Fixed", "Show the interface in 40 languages and switch without a restart", "Give development builds their own identity"]
    {
        assert!(texts.iter().any(|x| x == t), "{t:?} is not shown: {texts:?}");
    }
    assert!(
        !texts.iter().any(|t| t.contains("**") || t.contains("http") || t.contains("](")),
        "no markup or URL reaches the screen: {texts:?}"
    );
    assert_eq!(w.http.requests().len(), 1);
    assert_eq!(w.http.requests()[0].header("User-Agent"), Some("Cornermark/0.5.0"));
}

#[test]
fn each_version_shows_its_date_and_only_the_running_one_is_marked_installed() {
    let mut w = world(Some(AppVersion::new(0, 5, 0)), recorded);
    w.open();
    w.settle();
    let installed = w.find("whatsnew.installed").expect("an Installed badge");
    assert_eq!(installed.label.as_deref(), Some("Installed"));
    assert_eq!(w.rt.elements().iter().filter(|e| e.key.as_deref() == Some("whatsnew.installed")).count(), 1);
    let heading = w.find("whatsnew.version.0.5.0").unwrap();
    let (b, h) = (installed.rect, heading.rect);
    assert!(
        (b[1] + b[3] / 2.0 - (h[1] + h[3] / 2.0)).abs() <= 2.0 && b[0] > h[0] + h[2],
        "the badge sits beside the 0.5.0 heading: {b:?} {h:?}"
    );
    assert!((h[1] - 24.0).abs() <= 1.0, "the first version starts s24 below the top edge: {h:?}");

    // 0.5.0 was published 2026-11-09T06:57:09Z.
    let date = w.find("whatsnew.date.0.5.0").expect("a date").text.unwrap();
    assert_eq!(date, cornermark_platform::long_date(1_794_207_429.0, "en", false));
    for v in ["0.4.0", "0.3.0", "0.2.1", "0.2.0"] {
        assert!(w.find(&format!("whatsnew.date.{v}")).is_some(), "{v} has its date");
    }
    assert!(w.find(OPEN_RELEASES_KEY).is_none(), "the loaded state has no button");
}

#[test]
fn a_failed_or_empty_answer_offers_the_releases_page_and_reopening_fetches_again() {
    let mut w = world(Some(AppVersion::new(0, 6, 0)), |h| h.fail(HISTORY_URL, "offline"));
    w.open();
    w.settle();
    assert_eq!(w.rt.state.content, WhatsNewContent::Failed);
    assert_eq!(w.texts(), ["Cornermark could not load the release notes.", "Open Releases Page"]);
    let [x, y, bw, bh] = w.find(OPEN_RELEASES_KEY).expect("the button").rect;
    w.rt.pointer_down(x + bw / 2.0, y + bh / 2.0);
    w.rt.pointer_up(x + bw / 2.0, y + bh / 2.0);
    w.rt.frame(1.0 / 60.0);
    assert_eq!(w.rt.take_url_requests(), [RELEASES_PAGE]);

    recorded(&w.http);
    w.open();
    w.settle();
    assert!(matches!(w.rt.state.content, WhatsNewContent::Loaded(_)), "it recovers once GitHub answers");
    assert!(w.find(OPEN_RELEASES_KEY).is_none());
    assert_eq!(w.http.requests().len(), 2, "every opening fetches again");

    w.http.answer(HISTORY_URL, 200, "[]");
    w.open();
    w.settle();
    assert_eq!(w.rt.state.content, WhatsNewContent::Failed, "an empty answer behaves like a failure");
    assert!(w.find(OPEN_RELEASES_KEY).is_some());

    // Nothing at or below the running version is a failure too.
    let mut old = world(Some(AppVersion::new(0, 1, 0)), recorded);
    old.open();
    old.settle();
    assert_eq!(old.rt.state.content, WhatsNewContent::Failed);
}

#[test]
fn a_version_with_no_notes_says_small_fixes_and_long_items_wrap_and_scroll() {
    let mut list = Vec::new();
    for patch in (0..=12).rev() {
        list.push(serde_json::json!({
            "tag_name": format!("v0.1.{patch}"),
            "published_at": "2026-11-03T10:15:00Z",
            "body": if patch == 0 { String::new() } else { format!("### New\n* {}", "A long line that has to wrap. ".repeat(6)) },
        }));
    }
    let body = serde_json::Value::Array(list).to_string();
    let mut w = world(Some(AppVersion::new(0, 1, 12)), |h| h.answer(HISTORY_URL, 200, body));
    w.open();
    w.settle();
    let texts = w.texts();
    assert_eq!(texts.iter().filter(|t| *t == "Small fixes and improvements.").count(), 1);
    let item = w.rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("A long line"))).unwrap();
    assert!(item.rect[3] > 2.0 * 18.0, "long items wrap onto more lines: {:?}", item.rect);
    assert!(item.rect[0] + item.rect[2] <= WIDTH - 24.0 + 0.5, "and stay inside the margin: {:?}", item.rect);
    let scroll = w.find(SCROLL_KEY).unwrap();
    let last = w.find("whatsnew.version.0.1.0").unwrap();
    assert!(last.rect[1] > scroll.rect[1] + scroll.rect[3], "a long history runs past the window and scrolls");
}
