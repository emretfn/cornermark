//! The click and keystroke marks drawn into a frame (Swift `InputOverlayPainter`): where they land,
//! their colours in either channel order, and their timing (an invisible mark leaves the frame as it was).

use cornermark_core::document::Rgba;
use cornermark_core::geometry::Size;
use cornermark_core::grid_position::GridPosition;
use cornermark_core::input::{
    ClickColor, ClickEvent, ClickHighlight, ClickStyle, InputOverlay, KeyEvent, KeystrokeDisplay, KeystrokeKeys, KeystrokeSize,
    KeystrokeTheme,
};
use cornermark_render::input::{InputFrame, InputInk, badge_frame, paint_input};

const LEMON: Rgba = Rgba::new(0.9, 0.9, 0.2, 1.0);

fn ink() -> InputInk {
    InputInk {
        clicks: [
            LEMON,
            Rgba::new(1.0, 1.0, 1.0, 1.0),
            Rgba::new(0.95, 0.55, 0.16, 1.0),
            Rgba::new(0.9, 0.19, 0.23, 1.0),
            Rgba::new(0.18, 0.75, 0.36, 1.0),
        ],
        halo: Rgba::new(0.0, 0.0, 0.0, 0.45),
        badge_fill: [Rgba::new(0.1, 0.1, 0.1, 0.88), Rgba::new(1.0, 1.0, 1.0, 1.0)],
        badge_text: [Rgba::new(0.95, 0.95, 0.95, 1.0), Rgba::new(0.1, 0.1, 0.1, 1.0)],
        badge_border: [Rgba::new(0.3, 0.3, 0.3, 1.0), Rgba::new(0.8, 0.8, 0.8, 1.0)],
    }
}

/// A grey 2× frame of a 400 × 200 point area.
struct Picture {
    data: Vec<u8>,
    width: u32,
    height: u32,
}

impl Picture {
    fn new() -> Picture {
        Picture { data: [128u8, 128, 128, 255].repeat(800 * 400), width: 800, height: 400 }
    }
    fn draw(&mut self, clicks: &[ClickEvent], keys: &[KeyEvent], h: &ClickHighlight, k: &KeystrokeDisplay, t: f64, bgra: bool) {
        let state = InputOverlay::state(clicks, keys, h, k, t);
        let mut frame = InputFrame { data: &mut self.data, width: self.width, height: self.height, stride: 800 * 4, bgra };
        paint_input(&mut frame, &state, Size::new(400.0, 200.0), h, k, &ink());
    }
    /// The pixel at a point of the area, as RGB.
    fn at(&self, x: f64, y: f64, bgra: bool) -> [u8; 3] {
        let i = ((y * 2.0) as usize * 800 + (x * 2.0) as usize) * 4;
        let p = &self.data[i..i + 3];
        if bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] }
    }
}

fn lemonish(c: [u8; 3]) -> bool {
    c[0] > 180 && c[1] > 180 && c[2] < 120
}

#[test]
fn a_ring_circles_the_click_in_its_colour_in_either_channel_order() {
    let h = ClickHighlight { is_visible: true, ..ClickHighlight::default() };
    let click = [ClickEvent { t: 1.0, x: 100.0, y: 100.0 }];
    for bgra in [false, true] {
        let mut p = Picture::new();
        // 0.3 s in, a medium ring has grown to its full 20 points.
        p.draw(&click, &[], &h, &KeystrokeDisplay::default(), 1.24, bgra);
        assert!(lemonish(p.at(120.0, 100.0, bgra)), "bgra={bgra}: lemon on the ring {:?}", p.at(120.0, 100.0, bgra));
        assert!(lemonish(p.at(100.0, 80.0, bgra)), "bgra={bgra}: all the way round");
        assert_eq!(p.at(100.0, 100.0, bgra), [128, 128, 128], "an outline leaves its middle alone");
        assert_eq!(p.at(140.0, 100.0, bgra), [128, 128, 128], "and the picture outside it");
    }
}

#[test]
fn a_filled_ring_tints_its_middle_and_a_faded_one_leaves_nothing() {
    let h = ClickHighlight { is_visible: true, style: ClickStyle::Filled, color: ClickColor::Red, ..ClickHighlight::default() };
    let click = [ClickEvent { t: 0.0, x: 200.0, y: 100.0 }];
    let mut p = Picture::new();
    p.draw(&click, &[], &h, &KeystrokeDisplay::default(), 0.1, false);
    let mid = p.at(200.0, 100.0, false);
    assert!(mid[0] > 150 && mid[1] < 120, "40% red over grey: {mid:?}");
    let mut gone = Picture::new();
    gone.draw(&click, &[], &h, &KeystrokeDisplay::default(), 0.4, false);
    assert!(gone.data.chunks(4).all(|p| p == [128, 128, 128, 255]), "past its 0.4 s life the frame is untouched");
}

#[test]
fn the_badge_sits_in_its_cell_with_its_theme() {
    let keys = [KeyEvent { t: 0.0, label: "\u{2318}K".into(), is_command: true }];
    let area = Size::new(400.0, 200.0);
    let dark = KeystrokeDisplay { is_visible: true, ..KeystrokeDisplay::default() };
    let frame = badge_frame("\u{2318}K", area, &dark);
    // Bottom centre, 12 points up (5% of 200 is less than 12).
    assert!((frame.max_y() - 188.0).abs() < 1e-9 && (frame.mid_x() - 200.0).abs() <= 0.5, "{frame:?}");
    // 24 pt text: 0.36 × 24 above and below the line, 0.6 × 24 beside it.
    assert!(frame.height() > 24.0 + 17.0 && frame.height() < 24.0 * 1.4 + 17.3, "{frame:?}");
    let mut p = Picture::new();
    p.draw(&[], &keys, &ClickHighlight::default(), &dark, 0.5, false);
    let edge = p.at(frame.min_x() + 4.0, frame.mid_y(), false);
    assert!(edge.iter().all(|v| *v < 50), "the dark badge's fill: {edge:?}");
    let ink_seen = (0..frame.width() as i32).any(|dx| p.at(frame.min_x() + f64::from(dx), frame.mid_y(), false)[0] > 200);
    assert!(ink_seen, "its light text");
    assert_eq!(p.at(200.0, 40.0, false), [128, 128, 128], "nothing elsewhere");

    let light = KeystrokeDisplay { theme: KeystrokeTheme::Light, position: GridPosition::TopCenter, size: KeystrokeSize::Large, ..dark };
    let top = badge_frame("\u{2318}K", area, &light);
    assert!((top.min_y() - 12.0).abs() < 1e-9 && top.height() > frame.height(), "{top:?}");
    let mut p = Picture::new();
    p.draw(&[], &keys, &ClickHighlight::default(), &light, 0.5, true);
    assert!(p.at(top.min_x() + 4.0, top.mid_y(), true).iter().all(|v| *v > 240), "a light badge is white");
}

#[test]
fn a_long_badge_keeps_inside_the_area() {
    let k = KeystrokeDisplay { is_visible: true, keys: KeystrokeKeys::All, ..KeystrokeDisplay::default() };
    let f = badge_frame(&"m".repeat(24), Size::new(200.0, 100.0), &k);
    assert!((f.width() - 180.0).abs() < 1e-9, "at most 90% of the width: {f:?}");
}
