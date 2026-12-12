//! The recording shell's pure rules, ported from `HarnessShell/ChecksRecordingControls.swift`
//! ("control bar placement", "bar looks") and `RecordingOutput`.

use cornermark::recording::controls::{BarLook, bar_origin, overlay_options};
use cornermark::recording::{Phase, Status, base_name, duration_text, options, unique_file};
use cornermark::settings::{PixelDensity, RecordingPreferences, SizeLimit, VideoQuality};
use cornermark::url_action::RecordingStyle;
use cornermark_core::geometry::Rect;

#[test]
fn the_bar_sits_under_the_area_else_over_it_else_inside_it() {
    let visible = Rect::new(0.0, 0.0, 1440.0, 875.0);
    let size = (260.0, 36.0);
    assert_eq!(bar_origin(size, &Rect::new(200.0, 300.0, 600.0, 400.0), &visible, None), (370.0, 248.0), "16 pt under");
    assert_eq!(bar_origin(size, &Rect::new(200.0, 20.0, 600.0, 400.0), &visible, None), (370.0, 436.0), "over an area at the bottom");
    assert_eq!(bar_origin(size, &Rect::new(0.0, 0.0, 1440.0, 900.0), &visible, None), (590.0, 16.0), "inside a whole display");
    assert_eq!(bar_origin(size, &Rect::new(1300.0, 300.0, 100.0, 100.0), &visible, None).0, 1440.0 - 16.0 - 260.0, "never past the edge");
    assert_eq!(
        bar_origin(size, &Rect::new(0.0, 0.0, 0.0, 0.0), &visible, Some((50.0, 60.0))),
        (50.0, 60.0),
        "where the user dragged it, while it fits"
    );
    assert_eq!(
        bar_origin(size, &Rect::new(200.0, 300.0, 600.0, 400.0), &visible, Some((1400.0, 60.0))),
        (370.0, 248.0),
        "a dragged place that no longer fits is forgotten"
    );
}

#[test]
fn pause_turns_into_resume_and_only_kept_frames_can_be_thrown_away() {
    let phases = [Phase::Idle, Phase::Starting, Phase::CountingDown(2), Phase::Recording, Phase::Paused, Phase::Stopping];
    assert_eq!(phases.into_iter().filter(|p| BarLook::of(*p).can_discard).collect::<Vec<_>>(), [Phase::Recording, Phase::Paused]);
    let paused = BarLook::of(Phase::Paused);
    assert!(
        !paused.stop_is_danger && paused.shows_resume && paused.time_is_muted && paused.can_stop,
        "paused: muted, Resume in Pause's place"
    );
    assert!(!BarLook::of(Phase::Recording).shows_resume && BarLook::of(Phase::Recording).can_pause);
    assert!(!BarLook::of(Phase::CountingDown(1)).can_pause, "nothing to pause before the first frame");
    let status = Status { phase: Phase::Paused, seconds: 65.0, area: None, dims: false, hears_microphone: false, microphone: None };
    assert_eq!(status.spoken(), "Recording paused at 1:05");
}

#[test]
fn an_armed_button_makes_the_bar_wider_and_only_one_waits() {
    use cornermark::recording::controls::{Armed, Bar, BarActions, bar_width};
    let plain = bar_width(None);
    assert!(
        bar_width(Some(Armed::Restart)) > plain && bar_width(Some(Armed::Delete)) > plain,
        "Discard take and Delete recording are wider"
    );
    let widths = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = widths.clone();
    let mut bar =
        Bar::new(BarActions { armed: std::sync::Arc::new(move |w, turn| seen.lock().unwrap().push((w, turn))), ..BarActions::default() });
    bar.show(Status { phase: Phase::Recording, seconds: 0.0, area: None, dims: false, hears_microphone: false, microphone: None });
    bar.arm(Some(Armed::Restart));
    bar.arm(Some(Armed::Delete));
    assert_eq!(bar.armed, Some(Armed::Delete), "arming Delete disarms Restart");
    bar.show(Status { phase: Phase::Stopping, seconds: 0.0, area: None, dims: false, hears_microphone: false, microphone: None });
    assert_eq!(bar.armed, None, "nothing waits once there is nothing to throw away");
    let widths = widths.lock().unwrap().clone();
    assert_eq!(widths.last(), Some(&(plain, None)), "back to the plain width, with no timer");
    assert_eq!(widths[0], (bar_width(Some(Armed::Restart)), Some(1)), "an arming starts its timer");
}

#[test]
fn only_a_running_recording_is_stopped_in_the_danger_colour() {
    let phases = [Phase::Idle, Phase::Starting, Phase::CountingDown(2), Phase::Recording, Phase::Stopping];
    assert_eq!(phases.into_iter().filter(|p| BarLook::of(*p).stop_is_danger).collect::<Vec<_>>(), [Phase::Recording]);
    let countdown = BarLook::of(Phase::CountingDown(2));
    assert_eq!(
        (countdown.stop_title(), countdown.stop_symbol),
        ("Cancel".to_string(), "xmark.circle"),
        "a countdown turns stop into cancel"
    );
    assert!(!BarLook::of(Phase::Stopping).can_stop && !BarLook::of(Phase::Idle).can_stop, "saving cannot be stopped");
    assert_eq!(BarLook::of(Phase::Recording).stop_title(), "Stop");
}

#[test]
fn the_bar_reads_the_length_so_far_and_says_it() {
    assert_eq!(duration_text(0.0), "0:00");
    assert_eq!(duration_text(1.5), "0:01");
    assert_eq!(duration_text(65.0), "1:05");
    assert_eq!(duration_text(3723.0), "1:02:03");
    let status = Status { phase: Phase::Recording, seconds: 1.0, area: None, dims: false, hears_microphone: false, microphone: None };
    assert_eq!(status.spoken(), "Recording, 0:01");
    assert_eq!(Status { phase: Phase::CountingDown(3), ..status }.spoken(), "Recording starts in 3");
}

#[test]
fn a_recording_is_named_for_its_start_and_never_overwrites() {
    let now = [2026, 11, 3, 14, 5, 9];
    assert_eq!(base_name(now), "Cornermark Recording 2026-11-03 at 14.05.09");
    let dir = std::env::temp_dir().join(format!("cornermark-recording-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = unique_file(&dir, now, "mp4");
    assert_eq!(first.file_name().unwrap(), "Cornermark Recording 2026-11-03 at 14.05.09.mp4");
    std::fs::write(&first, b"").unwrap();
    assert_eq!(unique_file(&dir, now, "mp4").file_name().unwrap(), "Cornermark Recording 2026-11-03 at 14.05.09 2.mp4");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_settings_reach_the_recorder() {
    let p = RecordingPreferences {
        fps: 30,
        quality: VideoQuality::Low,
        density: PixelDensity::Standard,
        limit: SizeLimit::FullHd,
        show_cursor: true,
        hide_notifications: false,
        hide_desktop_icons: true,
        ..RecordingPreferences::default()
    };
    let o = options(&p, RecordingStyle::Video);
    assert_eq!(o.fps, 30);
    assert_eq!(o.bits_per_pixel, 0.05);
    assert_eq!(o.density, cornermark_record::PixelDensity::Standard);
    assert_eq!(o.limit, Some((1920.0, 1080.0)));
    assert!(o.shows_cursor, "a finished video has the pointer in its picture");
    assert!(!options(&p, RecordingStyle::Editing).shows_cursor, "a project keeps it as its own track");
    assert!(!o.exclusion.hides_notifications && o.exclusion.hides_desktop_icons);
}

#[test]
fn every_control_is_left_out_of_captures_and_never_takes_the_keys() {
    let o = overlay_options();
    assert!(o.exclude_from_capture, "no recording or screenshot shows the controls");
    assert_eq!(o.keys, rune::KeyPolicy::None);
    assert_eq!(o.level, rune::OverlayLevel::Status);
}
