//! Where the panel opens (Swift `MenuPlacement`), and on Windows beside the tray icon on any
//! taskbar edge.

/// A rectangle in points, y down: `[x, y, width, height]`.
pub type Frame = [f32; 4];

/// Gap between the status item and the panel.
pub const GAP: f32 = 4.0;
/// The least distance from the display's sides.
pub const MARGIN: f32 = 8.0;

/// Where the panel opens on macOS: under the status item, right edges level, kept inside the
/// visible frame (menu bar and Dock excluded) of the item's display. A panel taller than the
/// display keeps its bottom on it. All rects in points, y down.
pub fn menu_bar_frame(size: (f32, f32), button: Frame, visible: Frame) -> Frame {
    let (w, h) = size;
    let [bx, by, bw, bh] = button;
    let [vx, vy, vw, vh] = visible;
    let mut x = bx + bw - w;
    x = x.min(vx + vw - w - MARGIN);
    x = x.max(vx + MARGIN);
    let mut y = by + bh + GAP;
    y = y.max(vy);
    y = y.min(vy + vh - h);
    [x, y, w, h]
}

/// The screen edge a taskbar sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// The edge the bar holding the icon is on: the display edge nearest the icon, or without an
/// icon rect, the edge the work area is cut from most.
pub fn bar_edge(display: Frame, work: Frame, icon: Option<Frame>) -> Edge {
    let [dx, dy, dw, dh] = display;
    if let Some([x, y, w, h]) = icon {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let d = [(cy - dy, Edge::Top), (dy + dh - cy, Edge::Bottom), (cx - dx, Edge::Left), (dx + dw - cx, Edge::Right)];
        return d.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Edge::Bottom, |(_, e)| e);
    }
    let [wx, wy, ww, wh] = work;
    let cut = [(wy - dy, Edge::Top), ((dy + dh) - (wy + wh), Edge::Bottom), (wx - dx, Edge::Left), ((dx + dw) - (wx + ww), Edge::Right)];
    cut.into_iter().filter(|c| c.0 > 1.0).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(Edge::Bottom, |(_, e)| e)
}

/// Where the panel opens on Windows: beside the tray icon on whichever edge the taskbar is, kept
/// inside the work area (spec #64 story 22). Without an icon rect, in the taskbar's corner.
pub fn tray_frame(size: (f32, f32), display: Frame, work: Frame, icon: Option<Frame>) -> Frame {
    let (w, h) = size;
    let gap = MARGIN;
    let [wx, wy, ww, wh] = work;
    let clamp_x = |x: f32| x.min(wx + ww - w - gap).max(wx + gap);
    let clamp_y = |y: f32| y.min(wy + wh - h - gap).max(wy + gap);
    let edge = bar_edge(display, work, icon);
    let [x, y] = match icon {
        None => match edge {
            Edge::Top => [wx + ww - w - gap, wy + gap],
            Edge::Left => [wx + gap, wy + wh - h - gap],
            Edge::Bottom | Edge::Right => [wx + ww - w - gap, wy + wh - h - gap],
        },
        Some([ix, iy, iw, ih]) => {
            let (cx, cy) = (ix + iw / 2.0, iy + ih / 2.0);
            match edge {
                Edge::Top => [clamp_x(cx - w / 2.0), (iy + ih).max(wy) + gap],
                Edge::Bottom => [clamp_x(cx - w / 2.0), iy.min(wy + wh) - h - gap],
                Edge::Left => [(ix + iw).max(wx) + gap, clamp_y(cy - h / 2.0)],
                Edge::Right => [ix.min(wx + ww) - w - gap, clamp_y(cy - h / 2.0)],
            }
        }
    };
    [x, y, w, h]
}
