use super::*;

/// The whole overlay lifecycle as one reducer: no window, no OS, so it can be driven by tests.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionMachine {
    pub state: OverlayState,
    pub config: MachineConfig,
    pub cursor: Point,
}

impl SelectionMachine {
    pub fn new(config: MachineConfig) -> SelectionMachine {
        SelectionMachine { state: OverlayState::Idle, config, cursor: Point::ZERO }
    }

    pub fn send(&mut self, input: Input) {
        if matches!(self.state, OverlayState::Finished(_)) {
            return;
        }
        match input {
            Input::Begin { cursor } => {
                self.cursor = cursor;
                self.begin();
            }
            Input::Move(p) => {
                self.cursor = p;
                self.pointer_moved(p);
            }
            Input::Down(p, m) => {
                self.cursor = p;
                self.pointer_down(p, m);
            }
            Input::Drag(p, m) => {
                self.cursor = p;
                self.pointer_dragged(p, m);
            }
            Input::Up(p, m) => {
                self.cursor = p;
                self.pointer_dragged(p, m);
                self.pointer_up();
            }
            Input::KeyDown(k, m) => self.key_down(k, m),
            Input::KeyUp(k) => self.key_up(k),
            Input::Modifiers(m) => self.modifiers_changed(m),
            Input::Toolbar(a) => self.toolbar(a),
            Input::Tick => self.tick(),
            Input::Scroll(o, lines) => self.scrolled(o, lines),
        }
    }

    // MARK: Queries

    pub fn display(&self, p: Point) -> Option<DisplayGeometry> {
        SelectionSpace::new(self.config.displays.clone()).display(p).cloned()
    }

    /// The display under the pointer, for the crosshair and loupe. None in a gap between displays.
    pub fn cursor_display(&self) -> Option<&DisplayGeometry> {
        let c = self.cursor;
        self.config
            .displays
            .iter()
            .find(|d| d.frame.contains(c))
            .or_else(|| self.config.displays.iter().find(|d| d.frame.inset_by(-0.5, -0.5).contains(c)))
    }

    /// The display that carries a selection's single-instance chrome (size badge, toolbar).
    pub fn chrome_display(&self, rect: &Rect) -> Option<DisplayGeometry> {
        SelectionSpace::new(self.config.displays.clone()).dominant(rect, Some(self.cursor)).cloned()
    }

    pub fn window(&self, p: Point) -> Option<WindowSnapshot> {
        self.config.windows.iter().find(|w| w.frame.contains(p)).cloned()
    }

    pub fn hit_zone(&self, p: Point) -> HitZone {
        let OverlayState::Adjusting(sel, _) = &self.state else { return HitZone::Outside };
        if let Some(h) = handle_at(p, &sel.rect) {
            return HitZone::Handle(h);
        }
        if sel.rect.contains(p) { HitZone::Inside } else { HitZone::Outside }
    }

    /// The target the recording panel shows as chosen: a selection that fills a display records that display.
    pub fn recording_mode(&self) -> ToolbarMode {
        match &self.state {
            OverlayState::WindowHover(_) | OverlayState::WindowPicked(_) => ToolbarMode::Window,
            OverlayState::Adjusting(sel, _) => {
                if self.fullscreen_display(&sel.rect).is_none() {
                    ToolbarMode::Area
                } else {
                    ToolbarMode::Fullscreen
                }
            }
            _ => ToolbarMode::Area,
        }
    }

    /// The selection rect currently on screen, whatever state it is in.
    pub fn live_rect(&self) -> Option<Rect> {
        match &self.state {
            OverlayState::Dragging(d) => Some(d.rect()),
            OverlayState::Adjusting(s, _) => Some(s.rect),
            OverlayState::ScrollingCapture(a, _) => Some(a.rect),
            _ => None,
        }
    }

    // MARK: Transitions

    fn begin(&mut self) {
        if self.state != OverlayState::Idle {
            return;
        }
        self.state = match self.config.flow {
            Flow::Adjustable => match self.config.remembered.and_then(|r| self.remembered_selection(&r)) {
                Some(sel) => OverlayState::Adjusting(sel, None),
                None => OverlayState::Armed,
            },
            Flow::Immediate => OverlayState::Armed,
            Flow::Window => OverlayState::WindowHover(self.window(self.cursor)),
            Flow::TimedFullscreen { seconds } => match self.display(self.cursor) {
                Some(d) => OverlayState::Countdown { remaining: seconds.max(1), then: Target::Fullscreen(d) },
                None => OverlayState::Finished(Finish::Cancelled),
            },
        };
    }

    fn pointer_moved(&mut self, p: Point) {
        if matches!(self.state, OverlayState::WindowHover(_)) {
            self.state = OverlayState::WindowHover(self.window(p));
        }
    }

    fn pointer_down(&mut self, p: Point, m: Modifiers) {
        match self.state.clone() {
            OverlayState::Armed => self.begin_drag(p, m),
            OverlayState::WindowHover(w) => {
                let Some(w) = w else { return };
                self.state = if self.config.intent == Intent::Record {
                    OverlayState::WindowPicked(w)
                } else {
                    OverlayState::Finished(Finish::Capture(Target::Window(w, m.contains(Modifiers::OPTION)), CaptureKind::Window))
                };
            }
            OverlayState::WindowPicked(_) => {
                self.state = match self.window(p) {
                    Some(w) => OverlayState::WindowPicked(w),
                    None => OverlayState::WindowHover(None),
                };
            }
            OverlayState::Adjusting(sel, None) => {
                if let Some(h) = handle_at(p, &sel.rect) {
                    self.state = OverlayState::Adjusting(sel, Some(Gesture::Resize(h, sel.rect)));
                } else if sel.rect.contains(p) {
                    let grab = Point::new(p.x - sel.rect.min_x(), p.y - sel.rect.min_y());
                    self.state = OverlayState::Adjusting(sel, Some(Gesture::Move { grab }));
                } else {
                    self.begin_drag(p, m);
                }
            }
            _ => {}
        }
    }

    fn begin_drag(&mut self, p: Point, m: Modifiers) {
        let space = self.selection_space(|s| s.display(p).cloned());
        if space.displays.is_empty() {
            return;
        }
        let start = space.snap(self.edge_snapped(p, m));
        let aspect = self.effective_aspect(m);
        self.state = OverlayState::Dragging(Drag {
            space,
            start,
            current: start,
            aspect,
            moving_from: None,
            from_center: m.contains(Modifiers::OPTION),
        });
    }

    fn pointer_dragged(&mut self, p: Point, m: Modifiers) {
        match self.state.clone() {
            OverlayState::Dragging(mut d) => {
                if let Some(from) = d.moving_from {
                    let r = d.rect();
                    let b = d.space.bounds;
                    let dx = smin(smax(p.x - from.x, b.min_x() - r.min_x()), b.max_x() - r.max_x());
                    let dy = smin(smax(p.y - from.y, b.min_y() - r.min_y()), b.max_y() - r.max_y());
                    d.start.x += dx;
                    d.start.y += dy;
                    d.current.x += dx;
                    d.current.y += dy;
                    d.moving_from = Some(p);
                } else {
                    d.current = d.space.snap(self.edge_snapped(p, m));
                    d.aspect = self.effective_aspect(m);
                    d.from_center = m.contains(Modifiers::OPTION);
                }
                self.state = OverlayState::Dragging(d);
            }
            OverlayState::Adjusting(sel, Some(gesture)) => {
                let space = self.space_around(&sel.rect);
                let rect = match gesture {
                    Gesture::Resize(h, original) => {
                        let scale = smax(space.max_scale(&original), space.scale(p));
                        let to = self.edge_snapped(p, m);
                        let ratio = self.effective_aspect(m).value();
                        if m.contains(Modifiers::OPTION) {
                            rect_math::resize_centered(&original, h, to, ratio, &space.bounds, scale)
                        } else {
                            rect_math::resize(&original, h, to, ratio, &space.bounds, scale)
                        }
                    }
                    Gesture::Move { grab } => {
                        let mut origin = Point::new(p.x - grab.x, p.y - grab.y);
                        if self.snaps_edges(m) {
                            let (dx, dy) = self.edges().offset(&Rect::from_origin_size(origin, sel.rect.size));
                            origin.x += dx;
                            origin.y += dy;
                        }
                        placed(sel.rect.size, origin, &space)
                    }
                };
                self.state = OverlayState::Adjusting(Selection { rect }, Some(gesture));
            }
            _ => {}
        }
    }

    fn pointer_up(&mut self) {
        match self.state.clone() {
            OverlayState::Dragging(d) => {
                let r = d.rect();
                if !(r.width() >= 3.0 && r.height() >= 3.0) {
                    self.state = OverlayState::Armed;
                    return;
                }
                let sel = Selection { rect: r };
                self.state = if self.config.flow == Flow::Adjustable {
                    OverlayState::Adjusting(sel, None)
                } else {
                    self.committed(sel, RecordingStyle::Video).unwrap_or(OverlayState::Armed)
                };
            }
            OverlayState::Adjusting(sel, Some(_)) => self.state = OverlayState::Adjusting(sel, None),
            _ => {}
        }
    }

    fn key_down(&mut self, key: Key, m: Modifiers) {
        if key == Key::Escape {
            self.state = OverlayState::Finished(Finish::Cancelled);
            return;
        }
        let record = self.config.intent == Intent::Record;
        match (self.state.clone(), key) {
            (OverlayState::Adjusting(sel, None), Key::Confirm) => self.commit(sel, style(m)),
            (OverlayState::WindowHover(Some(w)), Key::Confirm) if record => {
                self.state = OverlayState::Finished(Finish::Record(Target::Window(w, false), style(m)));
            }
            (OverlayState::WindowPicked(w), Key::Confirm) => {
                self.state = OverlayState::Finished(Finish::Record(Target::Window(w, false), style(m)));
            }
            (OverlayState::WindowHover(Some(w)), Key::Confirm) => {
                self.state = OverlayState::Finished(Finish::Capture(Target::Window(w, m.contains(Modifiers::OPTION)), CaptureKind::Window));
            }
            (OverlayState::ScrollingCapture(..), Key::Confirm) => self.state = OverlayState::Finished(Finish::Scrolled),
            (OverlayState::Armed, Key::Space) => self.state = OverlayState::WindowHover(self.window(self.cursor)),
            (OverlayState::WindowHover(_) | OverlayState::WindowPicked(_), Key::Space) => self.state = OverlayState::Armed,
            (OverlayState::Dragging(mut d), Key::Space) => {
                let r = d.rect();
                d.current = Point::new(
                    if (r.min_x() - d.start.x).abs() < 1e-6 { r.max_x() } else { r.min_x() },
                    if (r.min_y() - d.start.y).abs() < 1e-6 { r.max_y() } else { r.min_y() },
                );
                d.moving_from = Some(self.cursor);
                self.state = OverlayState::Dragging(d);
            }
            (OverlayState::Adjusting(sel, None), Key::Arrow(a)) => {
                let step = if m.contains(Modifiers::SHIFT) { 10.0 } else { 1.0 };
                let (dx, dy) = match a {
                    Arrow::Left => (-step, 0.0),
                    Arrow::Right => (step, 0.0),
                    Arrow::Up => (0.0, step),
                    Arrow::Down => (0.0, -step),
                };
                let moved = sel.rect.offset_by(dx, dy);
                let bounds = self.space_around(&sel.rect).bounds;
                self.state = OverlayState::Adjusting(Selection { rect: rect_math::fit(moved, &bounds) }, None);
            }
            _ => {}
        }
    }

    fn key_up(&mut self, key: Key) {
        if key != Key::Space {
            return;
        }
        if let OverlayState::Dragging(d) = &mut self.state
            && d.moving_from.is_some()
        {
            d.moving_from = None;
        }
    }

    fn modifiers_changed(&mut self, m: Modifiers) {
        let aspect = self.effective_aspect(m);
        if let OverlayState::Dragging(d) = &mut self.state
            && d.moving_from.is_none()
        {
            d.aspect = aspect;
            d.from_center = m.contains(Modifiers::OPTION);
        }
    }

    fn toolbar(&mut self, action: ToolbarAction) {
        match action {
            ToolbarAction::Mode(mode) => self.select_mode(mode),
            ToolbarAction::Aspect(lock) => {
                self.config.aspect = lock;
                if let (OverlayState::Adjusting(sel, None), Some(ratio)) = (&self.state, lock.value()) {
                    let space = self.space_around(&sel.rect);
                    let r =
                        rect_math::sized(&sel.rect, Some(sel.rect.width()), None, Some(ratio), &space.bounds, space.max_scale(&sel.rect));
                    self.state = OverlayState::Adjusting(Selection { rect: r }, None);
                }
            }
            ToolbarAction::Size { width, height } => {
                let OverlayState::Adjusting(sel, None) = &self.state else { return };
                let space = self.space_around(&sel.rect);
                let r = rect_math::sized(&sel.rect, width, height, self.config.aspect.value(), &space.bounds, space.max_scale(&sel.rect));
                self.state = OverlayState::Adjusting(Selection { rect: r }, None);
            }
            ToolbarAction::Capture => {
                if let OverlayState::Adjusting(sel, None) = self.state.clone() {
                    self.commit(sel, RecordingStyle::Video);
                }
            }
            ToolbarAction::Record(style) => {
                if self.config.intent != Intent::Record {
                    return;
                }
                match self.state.clone() {
                    OverlayState::Adjusting(sel, None) => self.commit(sel, style),
                    OverlayState::WindowPicked(w) => self.state = OverlayState::Finished(Finish::Record(Target::Window(w, false), style)),
                    _ => {}
                }
            }
            ToolbarAction::Done => {
                if matches!(self.state, OverlayState::ScrollingCapture(..)) {
                    self.state = OverlayState::Finished(Finish::Scrolled);
                }
            }
        }
    }

    fn select_mode(&mut self, mode: ToolbarMode) {
        match mode {
            ToolbarMode::Area => {
                // In a recording the target buttons choose what to film and never leave the recording.
                if self.config.intent != Intent::Record {
                    self.config.intent = Intent::Area;
                }
                match &self.state {
                    OverlayState::WindowHover(_) | OverlayState::WindowPicked(_) => self.state = OverlayState::Armed,
                    // A whole display is the Fullscreen target, so Area asks for a new drag.
                    OverlayState::Adjusting(sel, None)
                        if self.config.intent == Intent::Record && self.fullscreen_display(&sel.rect).is_some() =>
                    {
                        self.state = OverlayState::Armed;
                    }
                    _ => {}
                }
            }
            ToolbarMode::Window => {
                if matches!(self.state, OverlayState::Adjusting(..) | OverlayState::Armed) {
                    self.state = OverlayState::WindowHover(self.window(self.cursor));
                }
            }
            ToolbarMode::Fullscreen => {
                let mut display = self.display(self.cursor);
                if let OverlayState::Adjusting(sel, _) = &self.state {
                    display = self.chrome_display(&sel.rect);
                }
                if let OverlayState::WindowPicked(w) = &self.state {
                    display = self.chrome_display(&w.frame);
                }
                let Some(display) = display else { return };
                self.state = if self.config.intent == Intent::Record {
                    OverlayState::Adjusting(Selection { rect: display.frame }, None)
                } else {
                    OverlayState::Finished(Finish::Capture(Target::Fullscreen(display), CaptureKind::Fullscreen))
                };
            }
            ToolbarMode::Record => {
                self.config.intent = Intent::Record;
                if let OverlayState::Adjusting(sel, None) = &self.state {
                    self.state = match ScrollArea::clipping(sel, &self.config.displays, Some(self.cursor)) {
                        Some(a) => OverlayState::Adjusting(Selection { rect: a.rect }, None),
                        None => OverlayState::Armed,
                    };
                }
            }
            ToolbarMode::Scrolling | ToolbarMode::Timer => {
                self.config.intent = if mode == ToolbarMode::Scrolling { Intent::Scrolling } else { Intent::Timer };
                match self.state.clone() {
                    OverlayState::Adjusting(sel, None) => self.commit(sel, RecordingStyle::Video),
                    OverlayState::WindowHover(_) => self.state = OverlayState::Armed,
                    _ => {}
                }
            }
        }
    }

    fn commit(&mut self, sel: Selection, style: RecordingStyle) {
        if let Some(next) = self.committed(sel, style) {
            self.state = next;
        }
    }

    /// None only for a scrolling pick that lies on no display.
    fn committed(&self, sel: Selection, style: RecordingStyle) -> Option<OverlayState> {
        match self.config.intent {
            Intent::Area => Some(OverlayState::Finished(Finish::Capture(Target::Area(sel), CaptureKind::Area))),
            Intent::Record => {
                let target = self.fullscreen_display(&sel.rect).map(|d| Target::Fullscreen(d.clone())).unwrap_or(Target::Area(sel));
                Some(OverlayState::Finished(Finish::Record(target, style)))
            }
            Intent::Scrolling => ScrollArea::clipping(&sel, &self.config.displays, Some(self.cursor))
                .map(|a| OverlayState::ScrollingCapture(a, ScrollProgress::default())),
            Intent::Timer => Some(OverlayState::Countdown { remaining: self.config.timer_seconds.max(1), then: Target::Area(sel) }),
        }
    }

    fn tick(&mut self) {
        let OverlayState::Countdown { remaining, then } = self.state.clone() else { return };
        self.state = if remaining <= 1 {
            OverlayState::Finished(Finish::Capture(then, CaptureKind::Timed))
        } else {
            OverlayState::Countdown { remaining: remaining - 1, then }
        };
    }

    fn scrolled(&mut self, outcome: ScrollOutcome, lines: i32) {
        let OverlayState::ScrollingCapture(_, progress) = &mut self.state else { return };
        progress.lines = lines;
        match outcome {
            ScrollOutcome::NoOverlap => progress.hint = ScrollHint::ScrollSlower,
            ScrollOutcome::Appended { .. } | ScrollOutcome::Started | ScrollOutcome::ScrolledBackward => progress.hint = ScrollHint::Clear,
            ScrollOutcome::NoMovement | ScrollOutcome::SizeMismatch | ScrollOutcome::Unreadable => {}
        }
    }

    // MARK: Helpers

    fn effective_aspect(&self, m: Modifiers) -> AspectLock {
        if m.contains(Modifiers::SHIFT) { AspectLock::Ratio(1, 1) } else { self.config.aspect }
    }

    fn fullscreen_display(&self, rect: &Rect) -> Option<&DisplayGeometry> {
        self.config.displays.iter().find(|d| d.frame == *rect)
    }

    fn edges(&self) -> EdgeSnap {
        EdgeSnap { frames: self.config.displays.iter().map(|d| d.frame).chain(self.config.windows.iter().map(|w| w.frame)).collect() }
    }

    /// Command holds snapping off, for an edge that must sit a few points away.
    fn snaps_edges(&self, m: Modifiers) -> bool {
        self.config.snaps_to_edges() && !m.contains(Modifiers::COMMAND)
    }

    fn edge_snapped(&self, p: Point, m: Modifiers) -> Point {
        if self.snaps_edges(m) { self.edges().snapped(p) } else { p }
    }

    /// The remembered area, kept inside the space it may live in. None when none of it is on a display.
    fn remembered_selection(&self, rect: &Rect) -> Option<Selection> {
        if !self.config.displays.iter().any(|d| !d.frame.intersection(rect).is_empty()) {
            return None;
        }
        let space = self.space_around(rect);
        let kept = rect.intersection(&space.bounds);
        if kept.is_empty() { None } else { Some(Selection { rect: kept }) }
    }

    /// All displays, or only the picked one when the config keeps a selection on a single display.
    fn selection_space(&self, pick: impl FnOnce(&SelectionSpace) -> Option<DisplayGeometry>) -> SelectionSpace {
        let all = SelectionSpace::new(self.config.displays.clone());
        if self.config.span() != DisplaySpan::WithinOneDisplay {
            return all;
        }
        match pick(&all) {
            Some(display) => all.confined(&display),
            None => all,
        }
    }

    fn space_around(&self, rect: &Rect) -> SelectionSpace {
        let cursor = self.cursor;
        self.selection_space(|s| s.dominant(rect, Some(cursor)).cloned())
    }
}

/// Return records a video, Shift-Return a project for editing, Option-Return a GIF.
fn style(m: Modifiers) -> RecordingStyle {
    if m.contains(Modifiers::OPTION) {
        RecordingStyle::Gif
    } else if m.contains(Modifiers::SHIFT) {
        RecordingStyle::Editing
    } else {
        RecordingStyle::Video
    }
}

/// A rect of `size` near `origin`, snapped to the finest grid it touches and kept inside the space.
fn placed(size: crate::geometry::Size, origin: Point, space: &SelectionSpace) -> Rect {
    let mut scale = space.max_scale(&Rect::from_origin_size(origin, size));
    let mut out = Rect::from_origin_size(origin, size);
    for _ in 0..2 {
        let snapped = Point::new(rect_math::snap(origin.x, scale), rect_math::snap(origin.y, scale));
        out = rect_math::fit(Rect::from_origin_size(snapped, size), &space.bounds);
        // Landing wholly on a coarser display re-snaps to that display's pixels.
        let settled = space.max_scale(&out);
        if settled >= scale {
            break;
        }
        scale = settled;
    }
    out
}

fn handle_at(p: Point, r: &Rect) -> Option<Handle> {
    let corner = smax(4.0, smin(9.0, smin(r.width(), r.height()) / 3.0));
    let edge = 5.0;
    for h in Handle::ALL {
        let (x, y) = h.axes();
        if x != 0 && y != 0 {
            let q = h.position(r);
            if (p.x - q.x).abs() <= corner && (p.y - q.y).abs() <= corner {
                return Some(h);
            }
        }
    }
    for h in Handle::ALL {
        let (x, y) = h.axes();
        if x == 0 || y == 0 {
            if x != 0 {
                let line = if x > 0 { r.max_x() } else { r.min_x() };
                if (p.x - line).abs() <= edge && p.y >= r.min_y() && p.y <= r.max_y() {
                    return Some(h);
                }
            } else {
                let line = if y > 0 { r.max_y() } else { r.min_y() };
                if (p.y - line).abs() <= edge && p.x >= r.min_x() && p.x <= r.max_x() {
                    return Some(h);
                }
            }
        }
    }
    None
}

fn smax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

fn smin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
