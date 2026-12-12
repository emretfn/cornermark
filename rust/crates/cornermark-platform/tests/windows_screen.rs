//! The Windows screen's pure side: desktop pixels to Cornermark's global points, which windows
//! a capture lists, and how captured pixels are read. Runs on every OS.

use cornermark_platform::windows_screen::{Layout, Monitor, WindowFacts, handle, id, listed_layer, rgba_from_bgra, window_crop};

fn monitor(handle: isize, rect: [i32; 4], dpi: u32, primary: bool) -> Monitor {
    Monitor { handle, rect, work: rect, dpi, primary }
}

#[test]
fn one_display_at_100_percent_is_its_pixels() {
    let layout = Layout::new(vec![monitor(0x10001, [0, 0, 1920, 1080], 96, true)]);
    let displays = layout.displays();
    assert_eq!(displays.len(), 1);
    assert_eq!(displays[0].id, 0x10001);
    assert_eq!(displays[0].frame, [0.0, 0.0, 1920.0, 1080.0]);
    assert_eq!(displays[0].scale, 1.0);
}

#[test]
fn scaled_display_is_its_pixels_divided_by_its_scale() {
    let layout = Layout::new(vec![monitor(7, [0, 0, 3840, 2160], 144, true)]);
    let d = &layout.displays()[0];
    assert_eq!(d.frame, [0.0, 0.0, 2560.0, 1440.0]);
    assert_eq!(d.scale, 1.5);
}

#[test]
fn primary_comes_first() {
    let layout = Layout::new(vec![monitor(2, [1920, 0, 3840, 1080], 96, false), monitor(1, [0, 0, 1920, 1080], 96, true)]);
    assert_eq!(layout.displays().iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn mixed_scales_stay_side_by_side_without_gap_or_overlap() {
    // 4K at 150% primary, a 1080p at 100% on its right and another on its left, tops level.
    let layout = Layout::new(vec![
        monitor(1, [0, 0, 3840, 2160], 144, true),
        monitor(2, [3840, 0, 5760, 1080], 96, false),
        monitor(3, [-1920, 0, 0, 1080], 96, false),
    ]);
    let d = layout.displays();
    // Global points are y up from the primary's bottom: a top-aligned 1080-point display sits at
    // 1440 − 1080 = 360.
    assert_eq!(d[0].frame, [0.0, 0.0, 2560.0, 1440.0]);
    assert_eq!(d[1].frame, [2560.0, 360.0, 1920.0, 1080.0]);
    assert_eq!(d[2].frame, [-1920.0, 360.0, 1920.0, 1080.0]);
}

#[test]
fn a_display_below_keeps_its_horizontal_offset_in_the_neighbours_points() {
    // A 100% display under a 200% primary, starting 400 px in.
    let layout = Layout::new(vec![monitor(1, [0, 0, 2000, 1000], 192, true), monitor(2, [400, 1000, 1400, 1800], 96, false)]);
    let d = layout.displays();
    assert_eq!(d[0].frame, [0.0, 0.0, 1000.0, 500.0]);
    // Top-left (400 px → 200 pt, 500 pt down) → y up: 500 − (500 + 800) = −800.
    assert_eq!(d[1].frame, [200.0, -800.0, 1000.0, 800.0]);
}

#[test]
fn a_display_touching_nothing_still_gets_a_place() {
    let layout = Layout::new(vec![monitor(1, [0, 0, 1000, 1000], 96, true), monitor(2, [3000, 3000, 4000, 4000], 192, false)]);
    let d = layout.displays();
    assert_eq!(d[1].frame[2..], [500.0, 500.0]);
}

#[test]
fn pixels_map_to_points_on_the_display_under_them() {
    let layout = Layout::new(vec![monitor(1, [0, 0, 3840, 2160], 144, true), monitor(2, [3840, 0, 5760, 1080], 96, false)]);
    assert_eq!(layout.point((0, 0)), Some((0.0, 1440.0)));
    assert_eq!(layout.point((1920, 1080)), Some((1280.0, 720.0)));
    assert_eq!(layout.point((3840 + 100, 50)), Some((2660.0, 1390.0)));
    assert_eq!(layout.point((-5, 0)), None);
}

#[test]
fn a_window_rect_takes_the_scale_of_the_display_under_its_centre() {
    let layout = Layout::new(vec![monitor(1, [0, 0, 3840, 2160], 144, true), monitor(2, [3840, 0, 5760, 1080], 96, false)]);
    // 300×150 px at (150, 300) on the primary: 200×100 pt at (100, 200) from the top.
    assert_eq!(layout.rect([150, 300, 450, 450]), [100.0, 1140.0, 200.0, 100.0]);
    // Mostly on the second display.
    assert_eq!(layout.rect([3800, 0, 4400, 100]), [2520.0, 1340.0, 600.0, 100.0]);
}

#[test]
fn the_screen_under_a_point_has_its_frame_and_work_area() {
    let mut primary = monitor(1, [0, 0, 1920, 1080], 96, true);
    primary.work = [0, 0, 1920, 1032];
    let layout = Layout::new(vec![primary]);
    let (frame, visible) = layout.screen((10, 10)).unwrap();
    assert_eq!(frame, [0.0, 0.0, 1920.0, 1080.0]);
    // The taskbar takes the bottom 48 px.
    assert_eq!(visible, [0.0, 48.0, 1920.0, 1032.0]);
    assert_eq!(layout.screen((5000, 10)), None);
}

#[test]
fn handles_round_trip_through_display_and_window_ids() {
    for h in [0x10001isize, 0x7fff_ffff, -0x10] {
        assert_eq!(handle(id(h)), h);
    }
}

fn app_window() -> WindowFacts {
    WindowFacts {
        visible: true,
        cloaked: false,
        minimized: false,
        tool_window: false,
        app_window: false,
        no_activate: false,
        class_name: "Notepad".into(),
        size: (800, 600),
    }
}

#[test]
fn a_visible_app_window_is_listed_at_layer_zero() {
    assert_eq!(listed_layer(&app_window()), Some(0));
}

#[test]
fn hidden_cloaked_minimized_or_empty_windows_are_not_listed() {
    // Cloaked: on another virtual desktop, or a suspended store app.
    for w in [
        WindowFacts { visible: false, ..app_window() },
        WindowFacts { cloaked: true, ..app_window() },
        WindowFacts { minimized: true, ..app_window() },
        WindowFacts { size: (0, 10), ..app_window() },
    ] {
        assert_eq!(listed_layer(&w), None, "{w:?}");
    }
}

#[test]
fn tool_windows_popups_and_the_shell_sit_above_layer_zero() {
    assert_ne!(listed_layer(&WindowFacts { tool_window: true, ..app_window() }), Some(0));
    assert_ne!(listed_layer(&WindowFacts { no_activate: true, ..app_window() }), Some(0));
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"] {
        assert_ne!(listed_layer(&WindowFacts { class_name: class.into(), ..app_window() }), Some(0), "{class}");
    }
    // A tool window that asks for a taskbar button is an app window.
    assert_eq!(listed_layer(&WindowFacts { tool_window: true, app_window: true, ..app_window() }), Some(0));
}

#[test]
fn bgra_rows_with_padding_become_opaque_rgba() {
    // 2×2, rows padded to 12 bytes; alpha bytes are whatever the desktop left there.
    let bgra = [1, 2, 3, 0, 4, 5, 6, 9, 0xEE, 0xEE, 0xEE, 0xEE, 7, 8, 9, 255, 10, 11, 12, 128, 0xEE, 0xEE, 0xEE, 0xEE];
    assert_eq!(rgba_from_bgra(&bgra, 12, 2, 2), [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]);
}

#[test]
fn a_window_capture_is_cut_to_the_visible_frame() {
    // GetWindowRect includes the invisible 7 px resize borders; DWM's frame bounds do not.
    let window = [93, 100, 907, 707];
    let frame = [100, 100, 900, 700];
    assert_eq!(window_crop(window, frame, 814, 607), [7, 0, 800, 600]);
    // Already the frame's size: nothing to cut.
    assert_eq!(window_crop(window, frame, 800, 600), [0, 0, 800, 600]);
    // Resized while captured: what fits.
    assert_eq!(window_crop(window, frame, 500, 400), [0, 0, 500, 400]);
}
