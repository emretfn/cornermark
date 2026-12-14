//! `Slider`: a thin track with a round knob, or a filled field as tall as a button. The fill is
//! neutral: the accent is for selection and the one primary action.

use rune::{El, Tx, el, row, text};

use super::Interaction;
use crate::look::InteractionState;
use crate::{Elevation, Role, Theme, radius, size, space, text as type_};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderStyle {
    /// A 3pt track and a 14pt round knob, for tight bars (the image editor's property bar).
    #[default]
    Track,
    /// A field as tall as a button: a press anywhere sets the value, the value is written inside,
    /// presets are ticks underneath. No motion: dragging is frequent.
    Field,
}

const TRACK_HEIGHT: f32 = 3.0;
const KNOB: f32 = 14.0;
/// The readout face's advance: the field reserves the value's room without measuring it.
const READOUT_ADVANCE: f32 = 6.6;

/// A horizontal slider over `min..=max`.
pub struct Slider {
    value: f64,
    min: f64,
    max: f64,
    style: SliderStyle,
    label: String,
    value_text: Option<String>,
    detents: Vec<f64>,
    steps: Option<usize>,
    width: f32,
    interaction: Interaction,
}

impl Slider {
    pub fn new(label: impl Into<String>, value: f64, min: f64, max: f64) -> Slider {
        Slider {
            value,
            min,
            max,
            style: SliderStyle::Track,
            label: label.into(),
            value_text: None,
            detents: Vec::new(),
            steps: None,
            width: 140.0,
            interaction: Interaction::default(),
        }
    }

    pub fn style(mut self, style: SliderStyle) -> Self {
        self.style = style;
        self
    }

    /// The value as the field writes it and screen readers read it, such as "80 Hz".
    pub fn value_text(mut self, text: impl Into<String>) -> Self {
        self.value_text = Some(text.into());
        self
    }

    /// Presets: ticks under the field that a drag snaps to within 2% of the range.
    pub fn detents(mut self, values: &[f64]) -> Self {
        self.detents = values.to_vec();
        self
    }

    /// A stepped slider (Quality: Low, Medium, High) lands only on its `count` marks.
    pub fn steps(mut self, count: usize) -> Self {
        self.steps = Some(count.max(2));
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    super::interaction_setters!();

    fn fraction(&self) -> f32 {
        let span = self.max - self.min;
        if span > 0.0 { ((self.value - self.min) / span).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }

    /// `on_change` gets each new value while dragging and on each arrow key.
    pub fn build<S: 'static>(self, t: Theme, on_change: impl Fn(&mut S, f64, &mut Tx) + Clone + 'static) -> El {
        self.build_ending(t, on_change, |_: &mut S, _: &mut Tx| {})
    }

    /// [`Slider::build`], and `on_end` once a drag lets go (AppKit's `trackingDidEnd`), so one
    /// drag can be one undo step.
    pub fn build_ending<S: 'static>(
        self,
        t: Theme,
        on_change: impl Fn(&mut S, f64, &mut Tx) + Clone + 'static,
        on_end: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> El {
        let i = self.interaction;
        let state = i.state();
        let disabled = i.is_disabled();
        let (min, max, steps, detents, value) = (self.min, self.max, self.steps, self.detents.clone(), self.value);
        let span = max - min;
        let settle = move |v: f64| -> f64 {
            let v = v.clamp(min, max);
            if let Some(n) = steps {
                let unit = span / (n - 1) as f64;
                return min + ((v - min) / unit).round() * unit;
            }
            detents.iter().copied().find(|d| (d - v).abs() <= span * 0.02).unwrap_or(v)
        };
        let mut s = match self.style {
            SliderStyle::Track => self.track(t, state),
            SliderStyle::Field => self.field(t, state),
        };
        s = s.role("slider").label(self.label.clone()).range_value(value, min, max);
        if let Some(n) = steps {
            s = s.range_step(span / (n - 1) as f64);
        }
        // Screen readers read the value as the field writes it (Swift `accessibilityValueDescription`).
        if let Some(v) = &self.value_text {
            s = s.a11y_value(v.clone());
        }
        if disabled {
            return s.disabled(true);
        }
        let drag_change = on_change.clone();
        let step_settle = settle.clone();
        // Keys land on marks but don't snap to presets (Swift `Slider.set`).
        let key_settle = move |v: f64| -> f64 {
            let v = v.clamp(min, max);
            match steps {
                Some(n) => min + ((v - min) / (span / (n - 1) as f64)).round() * (span / (n - 1) as f64),
                None => v,
            }
        };
        let key_change = on_change.clone();
        let rtl = cornermark_l10n::is_right_to_left();
        let key_rtl = rtl;
        // Arrows step a twentieth of the range, or one mark.
        let unit = steps.map_or(span / 20.0, |n| span / (n - 1) as f64);
        s.focusable(true)
            .on_drag(move |st: &mut S, d: &mut rune::Drag, tx: &mut Tx| {
                let ended = d.phase == rune::Phase::Up;
                if !d.cancelled() && d.w > 0.0 {
                    let reach = (d.x / d.w).clamp(0.0, 1.0) as f64;
                    // The value grows toward the left in a right-to-left language.
                    let reach = if rtl { 1.0 - reach } else { reach };
                    drag_change(st, settle(min + reach * span), tx);
                }
                if ended {
                    on_end(st, tx);
                }
            })
            // Keys (Swift `Slider.keyDown`): an arrow steps a twentieth of the range or one mark,
            // Shift five times as far (not on a stepped slider); the value grows toward the left in a
            // right-to-left language, so Left steps up there. Home and End go to the ends.
            .on_key(move |st: &mut S, e: &rune::KeyEvent, tx: &mut Tx| {
                let far = if e.mods.shift && steps.is_none() { 5.0 } else { 1.0 };
                let toward = if key_rtl { -1.0 } else { 1.0 };
                let target = match e.key {
                    rune::Key::Left => value - unit * far * toward,
                    rune::Key::Right => value + unit * far * toward,
                    rune::Key::Down => value - unit * far,
                    rune::Key::Up => value + unit * far,
                    rune::Key::Home => min,
                    rune::Key::End => max,
                    _ => return false,
                };
                key_change(st, key_settle(target), tx);
                true
            })
            // Assistive technology's increment and decrement: one step.
            .on_step(move |st: &mut S, delta: i32, tx: &mut Tx| on_change(st, step_settle(value + unit * delta as f64), tx))
    }

    fn track(&self, t: Theme, state: InteractionState) -> El {
        let disabled = state == InteractionState::Disabled;
        let travel = self.width - KNOB;
        let knob_x = (travel * self.fraction()).round();
        let fill = el()
            .absolute(0.0, (size::CONTROL_SMALL - TRACK_HEIGHT) / 2.0)
            .size(knob_x + KNOB / 2.0, TRACK_HEIGHT)
            .radius(TRACK_HEIGHT / 2.0);
        let mut knob = el().absolute(knob_x, (size::CONTROL_SMALL - KNOB) / 2.0).size(KNOB, KNOB).radius(KNOB / 2.0);
        knob = if disabled {
            knob.fill(t.c(Role::BgControl)).border(1.0, t.c(Role::Border))
        } else {
            Elevation::RAISED.apply(knob.fill(t.c(Role::BgRaised)).border(1.0, t.c(Role::BorderStrong)))
        };
        el().w(self.width)
            .h(size::CONTROL_SMALL)
            .motion(rune::Spring::NONE)
            .instant_changes()
            .child(
                el().absolute(0.0, (size::CONTROL_SMALL - TRACK_HEIGHT) / 2.0)
                    .size(self.width, TRACK_HEIGHT)
                    .radius(TRACK_HEIGHT / 2.0)
                    .fill(t.c(Role::BgControlActive))
                    .a11y_hidden(),
            )
            .child(fill.fill(t.c(if disabled { Role::TextDisabled } else { Role::TextSecondary })).a11y_hidden())
            .child(knob.a11y_hidden())
    }

    fn field(&self, t: Theme, state: InteractionState) -> El {
        let (w, h) = (self.width, size::CONTROL);
        let disabled = state == InteractionState::Disabled;
        let active = matches!(state, InteractionState::Hover | InteractionState::Pressed);
        let edge = (w * self.fraction()).round();
        let mut f = el().w(w).h(h).radius(radius::MD).continuous_corners().clip_rounded(radius::MD).fill(t.c(if active {
            Role::BgControlHover
        } else {
            Role::BgControl
        }));
        if self.interaction.live() {
            f = f.hover_group().hover_fill(t.c(Role::BgControlHover));
        }
        if edge > 0.0 {
            f = f.child(el().absolute(0.0, 0.0).size(edge, h).fill(t.c(Role::BgControlActive)).a11y_hidden());
        }
        let span = self.max - self.min;
        let marks: Vec<f64> = match self.steps {
            Some(n) => (0..n).map(|k| self.min + span * k as f64 / (n - 1) as f64).collect(),
            None => self.detents.clone(),
        };
        let tick = space::S4 + 1.0;
        for v in marks.into_iter().filter(|v| *v > self.min && *v < self.max && span > 0.0) {
            let x = (w as f64 * (v - self.min) / span).round() as f32;
            f = f.child(
                el().absolute(x, h - tick)
                    .size(1.0, tick)
                    .fill(t.c(if disabled { Role::Border } else { Role::BorderStrong }))
                    .a11y_hidden(),
            );
        }
        // The value sits at the trailing end and never moves; the marker at the fill's end stops
        // short of it, leaving stubs above and below the number once the fill reaches it.
        let text_w = self.value_text.as_ref().map_or(0.0, |v| (v.chars().count() as f32 * READOUT_ADVANCE).ceil());
        let line = type_::READOUT.line_height;
        let text_x = (w - space::S8 - text_w).round();
        let text_y = ((h - line) / 2.0).round();
        if !disabled && edge >= 2.0 {
            let inset = if state == InteractionState::Pressed { space::S4 } else { space::S6 };
            let x = edge - 2.0;
            let keep_out = (text_x - space::S4, text_x + text_w + space::S4);
            let overlaps = self.value_text.is_some() && x + 2.0 > keep_out.0 && x < keep_out.1;
            let pieces = if overlaps {
                vec![(inset, text_y - inset), (text_y + line, h - inset - (text_y + line))]
            } else {
                vec![(inset, h - 2.0 * inset)]
            };
            for (y, len) in pieces.into_iter().filter(|(_, len)| *len > 0.0) {
                let mut marker = el().absolute(x, y).size(2.0, len).fill(t.c(if active { Role::TextPrimary } else { Role::TextSecondary }));
                if self.interaction.live() {
                    marker = marker.group_fill(t.c(Role::TextPrimary));
                }
                f = f.child(marker.a11y_hidden());
            }
        }
        if let Some(v) = &self.value_text {
            f = f.child(
                row()
                    .absolute(text_x, text_y)
                    .child(text(v.clone()).font(type_::READOUT).color(t.c(if disabled { Role::TextDisabled } else { Role::TextPrimary })))
                    .a11y_hidden(),
            );
        }
        f
    }
}
