//! The pure side of the Windows screen (no Windows API here, so it is tested on every OS):
//! where each monitor sits in Cornermark's global points, which windows a capture lists, and how
//! captured pixels are read.
//!
//! Cornermark's capture works in one global point space, AppKit's: y up, origin at the bottom
//! left of the primary display, each display `pixels / scale` points big (see
//! [`crate::screen`]). Windows has no such space: the desktop is in physical pixels, and with
//! displays at different scales, dividing every pixel by one scale either opens gaps or overlaps
//! displays. [`Layout`] instead lays the displays out the way they touch in pixels: the primary at
//! the origin, every other display beside the one it touches, each at its own scale (as Chromium
//! lays out its device-independent screen).

use crate::screen::Display;

/// A monitor as `GetMonitorInfoW` and `GetDpiForMonitor` read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The `HMONITOR`.
    pub handle: isize,
    /// `[left, top, right, bottom]` in desktop pixels.
    pub rect: [i32; 4],
    /// The work area (without the taskbar), same space.
    pub work: [i32; 4],
    /// Effective DPI; 96 is 100%.
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    fn scale(&self) -> f64 {
        if self.dpi == 0 { 1.0 } else { f64::from(self.dpi) / 96.0 }
    }

    fn size_points(&self) -> (f64, f64) {
        let s = self.scale();
        (f64::from(self.rect[2] - self.rect[0]) / s, f64::from(self.rect[3] - self.rect[1]) / s)
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.rect[0] && x < self.rect[2] && y >= self.rect[1] && y < self.rect[3]
    }

    /// Squared distance from a pixel to this monitor (0 inside).
    fn distance(&self, (x, y): (i32, i32)) -> i64 {
        let dx = i64::from((self.rect[0] - x).max(0).max(x - (self.rect[2] - 1)));
        let dy = i64::from((self.rect[1] - y).max(0).max(y - (self.rect[3] - 1)));
        dx * dx + dy * dy
    }
}

/// The monitors placed in global points.
#[derive(Clone, Debug)]
pub struct Layout {
    /// Primary first; each with its top-left in points, y down from the primary's top.
    placed: Vec<(Monitor, (f64, f64))>,
    /// The primary's height in points: y up = this − y down.
    flip: f64,
}

/// How long the stretch two ranges share is (0 when they only meet or miss).
fn shared(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0)
}

/// Where `m` goes beside the already placed `p` (top-left in points, y down), when they touch.
fn beside(p: &Monitor, at: (f64, f64), m: &Monitor) -> Option<(f64, f64)> {
    let (ps, (pw, ph), (mw, mh)) = (p.scale(), p.size_points(), m.size_points());
    let [pl, pt, pr, pb] = p.rect;
    let [ml, mt, mr, mb] = m.rect;
    let along_y = || at.1 + f64::from(mt - pt) / ps;
    let along_x = || at.0 + f64::from(ml - pl) / ps;
    let vertical = shared((pt, pb), (mt, mb)) > 0;
    let horizontal = shared((pl, pr), (ml, mr)) > 0;
    if vertical && ml == pr {
        Some((at.0 + pw, along_y()))
    } else if vertical && mr == pl {
        Some((at.0 - mw, along_y()))
    } else if horizontal && mt == pb {
        Some((along_x(), at.1 + ph))
    } else if horizontal && mb == pt {
        Some((along_x(), at.1 - mh))
    } else {
        None
    }
}

impl Layout {
    pub fn new(monitors: Vec<Monitor>) -> Layout {
        let mut rest = monitors;
        // The primary (or, if none says so, the one at the desktop origin, else the first).
        let first = rest.iter().position(|m| m.primary).or_else(|| rest.iter().position(|m| m.contains((0, 0)))).unwrap_or(0);
        let mut placed: Vec<(Monitor, (f64, f64))> = Vec::new();
        if !rest.is_empty() {
            let primary = rest.remove(first);
            let s = primary.scale();
            placed.push((primary.clone(), (f64::from(primary.rect[0]) / s, f64::from(primary.rect[1]) / s)));
        }
        while !rest.is_empty() {
            let found = rest.iter().enumerate().find_map(|(i, m)| placed.iter().find_map(|(p, at)| beside(p, *at, m)).map(|at| (i, at)));
            let (i, at) = found.unwrap_or_else(|| {
                // Touches nothing placed: its pixels at its own scale.
                let s = rest[0].scale();
                (0, (f64::from(rest[0].rect[0]) / s, f64::from(rest[0].rect[1]) / s))
            });
            placed.push((rest.remove(i), at));
        }
        let flip = placed.first().map_or(0.0, |(m, at)| at.1 + m.size_points().1);
        Layout { placed, flip }
    }

    /// A y-down rect (top-left, size in points) as a global y-up `[x, y, w, h]`.
    fn up(&self, (x, y): (f64, f64), (w, h): (f64, f64)) -> [f64; 4] {
        [x, self.flip - (y + h), w, h]
    }

    /// The displays, primary first. Ids are the `HMONITOR`s ([`id`]).
    pub fn displays(&self) -> Vec<Display> {
        self.placed.iter().map(|(m, at)| Display { id: id(m.handle), frame: self.up(*at, m.size_points()), scale: m.scale() }).collect()
    }

    fn under(&self, px: (i32, i32)) -> Option<&(Monitor, (f64, f64))> {
        self.placed.iter().find(|(m, _)| m.contains(px))
    }

    /// A desktop pixel in global points, `None` off every display.
    pub fn point(&self, px: (i32, i32)) -> Option<(f64, f64)> {
        let (m, at) = self.under(px)?;
        let s = m.scale();
        let y = at.1 + f64::from(px.1 - m.rect[1]) / s;
        Some((at.0 + f64::from(px.0 - m.rect[0]) / s, self.flip - y))
    }

    /// A `[left, top, right, bottom]` pixel rect as global `[x, y, w, h]` points, at the scale of
    /// the display under its centre (or the nearest one).
    pub fn rect(&self, r: [i32; 4]) -> [f64; 4] {
        let centre = (r[0] + (r[2] - r[0]) / 2, r[1] + (r[3] - r[1]) / 2);
        let Some((m, at)) = self.placed.iter().min_by_key(|(m, _)| m.distance(centre)) else {
            return [f64::from(r[0]), f64::from(-r[3]), f64::from(r[2] - r[0]), f64::from(r[3] - r[1])];
        };
        let s = m.scale();
        let origin = (at.0 + f64::from(r[0] - m.rect[0]) / s, at.1 + f64::from(r[1] - m.rect[1]) / s);
        self.up(origin, (f64::from(r[2] - r[0]) / s, f64::from(r[3] - r[1]) / s))
    }

    /// The frame and the work area of the display under a pixel, in global points (Swift's
    /// `NSScreen.frame` / `.visibleFrame`).
    pub fn screen(&self, px: (i32, i32)) -> Option<([f64; 4], [f64; 4])> {
        let (m, at) = self.under(px)?;
        let s = m.scale();
        let work = (at.0 + f64::from(m.work[0] - m.rect[0]) / s, at.1 + f64::from(m.work[1] - m.rect[1]) / s);
        let work_size = (f64::from(m.work[2] - m.work[0]) / s, f64::from(m.work[3] - m.work[1]) / s);
        Some((self.up(*at, m.size_points()), self.up(work, work_size)))
    }
}

/// A display or window id from an `HMONITOR` or `HWND`. Both are user handles, which Windows
/// keeps to 32 significant bits (sign-extended on 64-bit) so 32- and 64-bit processes share them.
pub fn id(handle: isize) -> u32 {
    handle as u32
}

/// The `HMONITOR` or `HWND` behind an [`id`].
pub fn handle(id: u32) -> isize {
    id as i32 as isize
}

/// What `EnumWindows` tells about a top-level window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    /// `IsWindowVisible`.
    pub visible: bool,
    /// `DWMWA_CLOAKED`: on another virtual desktop, or a suspended store app.
    pub cloaked: bool,
    /// `IsIconic`.
    pub minimized: bool,
    /// `WS_EX_TOOLWINDOW`.
    pub tool_window: bool,
    /// `WS_EX_APPWINDOW`.
    pub app_window: bool,
    /// `WS_EX_NOACTIVATE`.
    pub no_activate: bool,
    pub class_name: String,
    /// The frame's size in pixels.
    pub size: (i32, i32),
}

/// The desktop and the taskbars: on screen, never a window to capture.
const SHELL_CLASSES: [&str; 4] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"];

/// Whether a capture lists the window and at which layer: `Some(0)` for the windows a person
/// works in (macOS's normal window layer, the one the window capture picks from), `Some(1)` for
/// tool windows, floating popups and the shell, `None` for what is not on screen. Same rule as
/// the taskbar's: a tool window is an app window only when it asks for a taskbar button.
pub fn listed_layer(w: &WindowFacts) -> Option<i64> {
    if !w.visible || w.cloaked || w.minimized || w.size.0 <= 0 || w.size.1 <= 0 {
        return None;
    }
    let shell = SHELL_CLASSES.contains(&w.class_name.as_str());
    let floating = !w.app_window && (w.tool_window || w.no_activate);
    Some(if shell || floating { 1 } else { 0 })
}

/// 8-bit BGRA rows `pitch` bytes apart (a mapped D3D texture) as tight, opaque RGBA. The desktop
/// leaves alpha undefined, so every pixel is made opaque, as a screenshot is.
pub fn rgba_from_bgra(bgra: &[u8], pitch: usize, width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 4);
    for row in bgra.chunks(pitch.max(1)).take(height) {
        for px in row[..(width * 4).min(row.len())].as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    out
}

/// The part of a window capture that is the window as seen: `[x, y, w, h]` in the captured image.
/// `window` is `GetWindowRect` (which counts the invisible resize borders), `frame` DWM's
/// extended frame bounds, both `[left, top, right, bottom]`; the image is `width × height`.
pub fn window_crop(window: [i32; 4], frame: [i32; 4], width: u32, height: u32) -> [u32; 4] {
    let size = |r: [i32; 4]| ((r[2] - r[0]).max(0) as u32, (r[3] - r[1]).max(0) as u32);
    let (fw, fh) = size(frame);
    if (width, height) == size(window) {
        let x = (frame[0] - window[0]).clamp(0, width as i32) as u32;
        let y = (frame[1] - window[1]).clamp(0, height as i32) as u32;
        [x, y, fw.min(width - x), fh.min(height - y)]
    } else {
        [0, 0, fw.min(width), fh.min(height)]
    }
}
