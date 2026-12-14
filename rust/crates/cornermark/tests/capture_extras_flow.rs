//! The selection extras end to end through Rune's headless seam (C3): the all-in-one link,
//! the timer and its countdown, Escape from another app, Capture Previous Area, and the overlays
//! made at launch. The fake screen source answers every capture and a fake desktop stands in for
//! activation and the global Escape watch: nothing real is pictured, watched or activated.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::desktop::FakeDesktop;
use cornermark::capture::output::Outputs;
use cornermark::capture::{self, Capturer, Services, Timing};
use cornermark::hot_keys;
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark_capture::{Bitmap, FakeScreenSource, area, synthetic};
use cornermark_core::geometry::{Point, Rect};

#[derive(Default)]
struct Recorded {
    copied: Mutex<Vec<Vec<u8>>>,
    folder: PathBuf,
}

impl Outputs for Recorded {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.copied.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 9, 30, 0]
    }
    fn default_save_folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

struct Run {
    dir: PathBuf,
    capturer: Capturer,
    source: Arc<FakeScreenSource>,
    desktop: Arc<FakeDesktop>,
    result: Result<(), String>,
}

impl Run {
    fn saved(&self, name: &str) -> PathBuf {
        self.dir.join("Desktop").join(name)
    }
}

const FIRST: &str = "Cornermark 2026-12-12 at 09.30.00.png";
const SECOND: &str = "Cornermark 2026-12-12 at 09.30.00 2.png";

fn link(path: &str) -> String {
    format!("{}://{path}", cornermark::identity::current().url_scheme)
}

/// Runs the app headless with `events` over `source`. `during` runs on its own thread while the
/// app runs, with the capturer and the desktop (Escape pressed in another app, say).
fn run(name: &str, source: FakeScreenSource, timing: Timing, events: &str, during: Option<fn(Capturer, Arc<FakeDesktop>)>) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-capture-extras-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.after_capture = AfterCapture(AfterCapture::COPY.0 | AfterCapture::SAVE.0);
        v.timer_seconds = 3;
    });
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
    let source = Arc::new(source);
    let geometry = source.snapshots.iter().map(|d| d.geometry.clone()).collect();
    let desktop = Arc::new(FakeDesktop::new(geometry).with_front(42));
    let services = Services {
        source: source.clone(),
        outputs,
        screen_permission: Arc::new(|| true),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| {}),
        desktop: Arc::new(desktop.clone()),
    };
    let capturer = capture::install(&mut app, store, services);
    capturer.set_timing(timing);
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    // On the wall clock: the timer ticks on a thread, in real seconds.
    let args = ["--script", script.to_str().unwrap(), "--size", "600x400", "--realtime"];
    let side = during.map(|f| {
        let (c, d) = (capturer.clone(), desktop.clone());
        std::thread::spawn(move || f(c, d))
    });
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    if let Some(side) = side {
        side.join().unwrap();
    }
    Run { dir, capturer, source, desktop, result }
}

fn wait_for(path: &Path) -> bool {
    wait_until(|| path.exists())
}

fn wait_until(f: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn fast() -> Timing {
    Timing { tick: Duration::from_millis(150), settle: Duration::from_millis(10) }
}

/// Fresh captures show every display in one green: what the screen shows after the countdown.
fn changing_screen() -> FakeScreenSource {
    let displays = synthetic::golden_displays();
    let sizes: Vec<(u32, u32, u32)> = displays.iter().map(|d| (d.geometry.id, d.image.width(), d.image.height())).collect();
    FakeScreenSource::new(displays).with_live_frames(Box::new(move |id, _| {
        sizes.iter().find(|s| s.0 == id).map(|&(_, w, h)| Bitmap::filled(w, h, [10, 200, 30, 255]))
    }))
}

#[test]
fn the_overlays_are_made_at_launch_without_picturing_anything() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let run = run("prewarm", synthetic::golden_source(), Timing::default(), r#"[{"t": 0.3, "type": "move", "x": 5, "y": 5}]"#, None);
    run.result.as_ref().unwrap();
    let ids: Vec<u32> = synthetic::golden_displays().iter().map(|d| d.geometry.id).collect();
    assert_eq!(run.capturer.pane_displays(), ids, "one pane per display, before any capture");
    assert!(run.source.calls().is_empty(), "nothing was pictured: {:?}", run.source.calls());
    assert!(run.desktop.log().is_empty(), "nothing activated or watched: {:?}", run.desktop.log());
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_all_in_one_link_opens_the_overlay_activates_the_app_and_return_captures_the_selection() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 200, "dy": 150, "dur": 0.2}},
            {{"t": 1.0, "window": "capture-1", "type": "key", "name": "Enter"}},
            {{"t": 1.2, "window": "capture-1", "type": "move", "x": 5, "y": 5}}]"#,
        link("all-in-one")
    );
    let run = run("all-in-one", FakeScreenSource::new(displays.clone()), fast(), &events, None);
    run.result.as_ref().unwrap();
    let saved = run.saved(FIRST);
    assert!(wait_for(&saved), "no capture saved");
    // The adjustable selection waits for Return; the drag alone did not capture.
    let rect = Rect::new(100.0, 200.0, 200.0, 150.0);
    assert_eq!(Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(), area::composite(&rect, &displays).unwrap().image);
    assert_eq!(run.source.calls(), vec!["displays", "windows"], "the all-in-one overlay also lists windows");
    assert_eq!(run.desktop.log(), vec!["activate", "watch escape", "stop watching escape"], "captured: the focus is not handed back");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_timer_shows_a_countdown_and_captures_the_display_as_it_is_at_zero() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    static SEEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    SEEN.lock().unwrap().clear();
    // The app stays open until the capture's HUD shows, however late a slow machine (CI's
    // software renderer) opens the countdown: its ticks need the app running.
    let events =
        format!(r#"[{{"t": 0.1, "open_url": "{}"}}, {{"t": 1.2, "type": "move", "key": "hud", "wait_s": 30}}]"#, link("timer?seconds=3"));
    let run = run(
        "timer",
        changing_screen(),
        fast(),
        &events,
        Some(|capturer, _| {
            // The app starts its GPU first (seconds on CI's software renderer), so this watches
            // until the countdown has come and gone, not for a fixed time.
            let start = Instant::now();
            let mut counted = false;
            while start.elapsed() < Duration::from_secs(60) {
                match capturer.countdown() {
                    Some(n) => {
                        counted = true;
                        let mut seen = SEEN.lock().unwrap();
                        if seen.last() != Some(&n) {
                            seen.push(n);
                        }
                    }
                    None if counted => return,
                    None => {}
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }),
    );
    run.result.as_ref().unwrap();
    assert_eq!(
        *SEEN.lock().unwrap(),
        vec![3, 2, 1],
        "the countdown shows every second; desktop {:?}, source {:?}",
        run.desktop.log(),
        run.source.calls()
    );
    let saved = run.saved(FIRST);
    assert!(wait_for(&saved), "the capture fired at zero");
    let first = &synthetic::golden_displays()[0];
    let want = Bitmap::filled(first.image.width(), first.image.height(), [10, 200, 30, 255]);
    assert_eq!(Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(), want, "the display under the pointer, pictured afresh");
    assert_eq!(run.source.calls(), vec!["displays".to_owned(), format!("display {}", first.geometry.id)]);
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn escape_pressed_in_another_app_cancels_the_countdown_and_gives_the_focus_back() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(r#"[{{"t": 0.1, "open_url": "{}"}}, {{"t": 1.5, "type": "move", "x": 5, "y": 5}}]"#, link("timer?seconds=5"));
    let run = run(
        "escape",
        changing_screen(),
        Timing::default(),
        &events,
        Some(|capturer, desktop| {
            // The app starts its GPU first (seconds on CI's software renderer): a generous bound.
            let start = Instant::now();
            while capturer.countdown().is_none() {
                assert!(start.elapsed() < Duration::from_secs(60), "the countdown started; desktop {:?}", desktop.log());
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(desktop.press_escape(), "the Escape watch runs during the countdown");
        }),
    );
    run.result.as_ref().unwrap();
    assert!(wait_until(|| !run.capturer.is_open()), "Escape ended the capture");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!run.saved(FIRST).exists(), "nothing captured");
    assert_eq!(run.desktop.log(), vec!["activate", "watch escape", "stop watching escape", "reactivate 42"]);
    assert!(!run.desktop.watching());
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn escape_on_the_countdown_cancels_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.6, "window": "{}", "type": "key", "name": "Escape"}},
            {{"t": 0.9, "type": "move", "x": 5, "y": 5}}]"#,
        link("timer?seconds=5"),
        capture::COUNTDOWN
    );
    let run = run("countdown-escape", changing_screen(), Timing::default(), &events, None);
    run.result.as_ref().unwrap();
    assert!(!run.capturer.is_open());
    assert_eq!(run.capturer.countdown(), None);
    assert!(run.desktop.log().contains(&"reactivate 42".to_owned()));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn capture_previous_area_takes_the_last_area_again_without_an_overlay() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 200, "dy": 150, "dur": 0.2}},
            {{"t": 1.4, "open_url": "{}"}},
            {{"t": 1.8, "type": "move", "x": 5, "y": 5}}]"#,
        link("capture-area"),
        link("previous-area")
    );
    let run = run("previous", FakeScreenSource::new(displays.clone()), fast(), &events, None);
    run.result.as_ref().unwrap();
    assert!(wait_for(&run.saved(SECOND)), "the second capture saved");
    let want = area::composite(&Rect::new(100.0, 200.0, 200.0, 150.0), &displays).unwrap().image;
    for name in [FIRST, SECOND] {
        assert_eq!(Bitmap::decode_png(&std::fs::read(run.saved(name)).unwrap()).unwrap(), want, "{name}");
    }
    assert_eq!(run.desktop.log().iter().filter(|l| *l == "activate").count(), 1, "the second capture opened no overlay");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn capture_previous_area_with_nothing_captured_yet_picks_an_area() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(r#"[{{"t": 0.1, "open_url": "{}"}}, {{"t": 0.6, "type": "move", "x": 5, "y": 5}}]"#, link("previous-area"));
    let run = run("previous-none", synthetic::golden_source(), fast(), &events, None);
    run.result.as_ref().unwrap();
    assert!(run.capturer.is_open(), "the area overlay is open");
    std::fs::remove_dir_all(&run.dir).unwrap();
}
