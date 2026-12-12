//! The pure rules of a recording, ported from the Swift harness (`HarnessCapture/RecordingTests.swift`
//! "stream geometry" and "recording settings", `StreamSafetyTests.swift`).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use cornermark_core::geometry::Rect;
use cornermark_platform::media::{BgraFrame, Pixels};
use cornermark_record::exclusion::{App, ContentExclusion, ExclusionTracker, Window};
use cornermark_record::options::{FrameFormat, PixelDensity, RecordingOptions, bit_rate, frame_format, source_rect};
use cornermark_record::screen::pick_display;
use cornermark_record::source::{Link, VideoFrame};

#[test]
fn an_area_becomes_display_local_points_with_a_top_left_origin() {
    let main = Rect::new(0.0, 0.0, 1440.0, 900.0);
    assert_eq!(source_rect(&Rect::new(100.0, 50.0, 200.0, 100.0), &main), Some(Rect::new(100.0, 750.0, 200.0, 100.0)));
    let right = Rect::new(1440.0, -100.0, 1920.0, 1080.0);
    assert_eq!(
        source_rect(&Rect::new(1500.0, 900.0, 100.0, 200.0), &right),
        Some(Rect::new(60.0, 0.0, 100.0, 80.0)),
        "clipped at its top edge"
    );
    assert_eq!(
        source_rect(&Rect::new(-50.0, -50.0, 100.0, 100.0), &main),
        Some(Rect::new(0.0, 850.0, 50.0, 50.0)),
        "clipped to the display"
    );
    assert_eq!(source_rect(&Rect::new(3000.0, 0.0, 10.0, 10.0), &main), None, "off the display");
}

fn size(rect: Rect, scale: f64, options: RecordingOptions) -> String {
    let f = frame_format(&rect, scale, &options);
    format!("{}x{}@{}", f.width, f.height, f.fps)
}

#[test]
fn the_settings_decide_the_frame_size() {
    let area = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let o = RecordingOptions::default;
    assert_eq!(size(Rect::new(0.0, 0.0, 100.5, 50.0), 2.0, o()), "200x100@60", "a Retina area doubles in pixels with even sides");
    assert_eq!(size(area, 2.0, o()), "3840x2160@60", "Retina keeps every pixel of a 2x display");
    assert_eq!(size(area, 2.0, RecordingOptions { density: PixelDensity::Standard, ..o() }), "1920x1080@60");
    let full_hd = Some((1920.0, 1080.0));
    assert_eq!(size(area, 2.0, RecordingOptions { limit: full_hd, ..o() }), "1920x1080@60", "a 1080p limit scales 4K down");
    assert_eq!(
        size(Rect::new(0.0, 0.0, 1000.0, 2000.0), 2.0, RecordingOptions { limit: full_hd, ..o() }),
        "960x1920@60",
        "portrait fits the box turned"
    );
    assert_eq!(
        size(Rect::new(0.0, 0.0, 300.0, 200.0), 2.0, RecordingOptions { limit: Some((1280.0, 720.0)), ..o() }),
        "600x400@60",
        "never up"
    );
    assert_eq!(size(area, 1.0, RecordingOptions { fps: 30, limit: Some((3840.0, 2160.0)), ..o() }), "1920x1080@30");
    assert_eq!(FrameFormat::new(301, 151, 30), FrameFormat { width: 300, height: 150, fps: 30 }, "odd sides round down to even");
}

#[test]
fn a_lower_quality_asks_the_encoder_for_less() {
    let small = FrameFormat::new(64, 36, 30);
    assert_eq!([0.2, 0.1, 0.05].map(|bpp| bit_rate(small, bpp)), [2_000_000, 1_000_000, 500_000], "the floor of a small area");
    assert_eq!(bit_rate(FrameFormat::new(1920, 1080, 60), 0.2), 24_883_200);
}

#[test]
fn an_area_is_filmed_on_the_display_holding_most_of_it() {
    use cornermark_platform::screen::Display;
    let displays = vec![
        Display { id: 7, frame: [1440.0, 0.0, 1920.0, 1080.0], scale: 1.0 },
        Display { id: 1, frame: [0.0, 0.0, 1440.0, 900.0], scale: 2.0 },
    ];
    assert_eq!(pick_display(&displays, Some(7), None).map(|d| d.id), Some(7));
    assert_eq!(pick_display(&displays, None, Some(&Rect::new(1300.0, 100.0, 400.0, 100.0))).map(|d| d.id), Some(7));
    assert_eq!(pick_display(&displays, None, Some(&Rect::new(9000.0, 0.0, 10.0, 10.0))).map(|d| d.id), Some(1), "else the main display");
    assert_eq!(pick_display(&displays, None, None).map(|d| d.id), Some(1));
    assert_eq!(pick_display(&displays, Some(3), None), None);
}

fn frame() -> VideoFrame {
    VideoFrame { pixels: Pixels::Bgra(BgraFrame::packed(2, 2, vec![0u8; 16])), time_ns: 0 }
}

#[test]
fn no_frame_reaches_the_recorder_after_stop_returns() {
    for _ in 0..300 {
        let link = Arc::new(Link::<u32>::default());
        let delivered = Arc::new(AtomicUsize::new(0));
        let d = delivered.clone();
        link.open(Arc::new(move |_| {
            d.fetch_add(1, Ordering::SeqCst);
        }));
        link.attach(1);
        let running = Arc::new(AtomicBool::new(true));
        let (l, r) = (link.clone(), running.clone());
        let sender = std::thread::spawn(move || {
            while r.load(Ordering::SeqCst) {
                l.send(frame());
            }
        });
        while delivered.load(Ordering::SeqCst) < 3 {
            std::thread::yield_now();
        }
        assert_eq!(link.close(), Some(1));
        let at_stop = delivered.load(Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_micros(50));
        running.store(false, Ordering::SeqCst);
        sender.join().unwrap();
        assert_eq!(delivered.load(Ordering::SeqCst), at_stop, "a frame arrived after close returned");
    }
}

#[test]
fn stop_racing_the_streams_own_error_hands_the_stream_to_exactly_one() {
    for _ in 0..300 {
        let link = Arc::new(Link::<u32>::default());
        link.open(Arc::new(|_| {}));
        link.attach(7);
        let won = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = [true, false]
            .into_iter()
            .map(|stop| {
                let (l, w) = (link.clone(), won.clone());
                std::thread::spawn(move || {
                    if (if stop { l.close() } else { l.fail() }).is_some() {
                        w.fetch_add(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(won.load(Ordering::SeqCst), 1);
        assert_eq!(link.fail(), None, "an error after stop is not reported");
    }
}

#[test]
fn the_exclusion_list_follows_notification_center_and_finder() {
    let me = 99;
    let center = App { pid: 10, bundle_id: ContentExclusion::NOTIFICATION_CENTER.into() };
    let editor = App { pid: 12, bundle_id: "local.test.editor".into() };
    let finder = App { pid: 11, bundle_id: ContentExclusion::FINDER.into() };
    let both = ContentExclusion { hides_notifications: false, hides_desktop_icons: true };
    assert!(ContentExclusion::default().needs_refresh());
    assert!(both.needs_refresh());
    assert!(!ContentExclusion { hides_notifications: false, hides_desktop_icons: false }.needs_refresh());

    let exclusion = ContentExclusion::default();
    let mut tracker = ExclusionTracker { exclusion, own_pid: me, plan: exclusion.plan(std::slice::from_ref(&editor), &[], me) };
    assert_eq!(tracker.plan.excluded_apps, BTreeSet::from([me]), "Cornermark itself is always left out");
    assert_eq!(tracker.observe(std::slice::from_ref(&editor), &[]), None);
    let other = App { pid: 13, bundle_id: "local.test.other".into() };
    assert_eq!(tracker.observe(&[editor.clone(), other], &[Window { id: 5, owner_pid: 13, layer: 0 }]), None);
    let joined = tracker.observe(&[editor.clone(), center.clone()], &[Window { id: 1, owner_pid: 10, layer: 23 }]).expect("a new plan");
    assert_eq!(joined.excluded_apps, BTreeSet::from([me, 10]));
    assert!(!joined.films(&Window { id: 1, owner_pid: 10, layer: 23 }));
    assert_eq!(tracker.observe(&[editor.clone(), center.clone()], &[Window { id: 2, owner_pid: 10, layer: 23 }]), None);
    let restarted = App { pid: 20, bundle_id: ContentExclusion::NOTIFICATION_CENTER.into() };
    assert_eq!(tracker.observe(&[editor, restarted], &[]).map(|p| p.excluded_apps), Some(BTreeSet::from([me, 20])));

    let icons = ContentExclusion { hides_notifications: true, hides_desktop_icons: true };
    let apps = [finder, center];
    let mut with_icons = ExclusionTracker { exclusion: icons, own_pid: me, plan: icons.plan(&apps, &[], me) };
    assert_eq!(with_icons.observe(&apps, &[]), None);
    let opened = with_icons.observe(&apps, &[Window { id: 30, owner_pid: 11, layer: 0 }]).map(|p| p.excepted_windows);
    assert_eq!(opened, Some(BTreeSet::from([30])), "a Finder window opened mid-recording is filmed");
}
