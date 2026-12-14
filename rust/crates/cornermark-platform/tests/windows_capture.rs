//! The Windows screen against the real desktop (CI's Windows job). Under the agent rules a test
//! pictures only a window it opened itself: nothing here captures a display.
#![cfg(windows)]

use cornermark_platform::screen::{
    self,
    test_window::{COLOURS, TestWindow},
};

const TITLE: &str = "Cornermark capture test window";

fn open() -> TestWindow {
    let window = TestWindow::open(TITLE, 120, 140, 400, 300).expect("the test window opens");
    // Let DWM compose it once.
    std::thread::sleep(std::time::Duration::from_millis(300));
    window
}

#[test]
fn displays_are_listed_primary_first_with_the_primary_at_the_origin() {
    let displays = screen::displays().expect("at least one display");
    assert!(!displays.is_empty());
    let primary = &displays[0];
    // The primary's bottom-left is the origin of global points.
    assert_eq!((primary.frame[0], primary.frame[1]), (0.0, 0.0), "{displays:?}");
    for d in &displays {
        assert!(d.scale >= 1.0 && d.frame[2] > 0.0 && d.frame[3] > 0.0, "{d:?}");
        // Overlays target displays by HMONITOR, the id the screen gave.
        assert_eq!(screen::native_display(d.id), rune::NativeDisplayId::Windows(cornermark_platform::windows_screen::handle(d.id)));
    }
}

#[test]
fn the_pointer_is_on_a_listed_display() {
    let Some((x, y)) = cornermark_platform::pointer_location() else {
        // A session without a pointer (some CI desktops) has nothing to read.
        eprintln!("SKIPPED: no pointer position");
        return;
    };
    let displays = screen::displays().unwrap();
    assert!(
        displays.iter().any(|d| x >= d.frame[0] && x <= d.frame[0] + d.frame[2] && y >= d.frame[1] && y <= d.frame[1] + d.frame[3]),
        "({x}, {y}) is on none of {displays:?}"
    );
    let (frame, visible) = cornermark_platform::pointer_screen().expect("the pointer's display");
    assert!(visible[2] <= frame[2] && visible[3] <= frame[3]);
}

#[test]
fn the_test_window_is_listed_as_our_own_normal_window() {
    let window = open();
    let list = screen::windows().expect("the windows on screen");
    let ours = list.iter().find(|w| w.id == window.id).unwrap_or_else(|| panic!("not listed: {list:?}"));
    assert!(ours.own);
    assert_eq!(ours.title, TITLE);
    assert_eq!(ours.layer, 0);
    assert!(ours.frame[2] > 100.0 && ours.frame[3] > 100.0, "{ours:?}");
}

#[test]
fn the_test_window_is_captured_by_itself_with_its_four_colours() {
    let window = open();
    let image = match screen::capture_window(window.id, true) {
        Ok(image) => image,
        // Windows.Graphics.Capture needs a composed desktop; say so instead of failing when the
        // runner's session has none.
        Err(screen::ScreenError::Unsupported) => return eprintln!("SKIPPED: Windows.Graphics.Capture is not supported here"),
        Err(e) => panic!("capture failed: {e:?}"),
    };
    assert!(image.width >= 200 && image.height >= 150, "{}×{}", image.width, image.height);
    assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    let at = |x: u32, y: u32| {
        let i = ((y * image.height / 100) * image.width + x * image.width / 100) as usize * 4;
        [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2], image.rgba[i + 3]]
    };
    // Quadrant centres of the client area, below the title bar (the bottom 85% of the frame).
    let samples = [at(25, 45), at(75, 45), at(25, 85), at(75, 85)];
    for (got, want) in samples.iter().zip(COLOURS) {
        for c in 0..3 {
            assert!(got[c].abs_diff(want[c]) <= 8, "got {samples:?}, want {COLOURS:?}");
        }
        assert_eq!(got[3], 255);
    }
}

#[test]
fn a_closed_window_is_no_longer_available() {
    let id = open().id;
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(matches!(screen::capture_window(id, false), Err(screen::ScreenError::Other(_))));
}
