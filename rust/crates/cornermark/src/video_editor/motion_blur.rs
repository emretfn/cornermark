//! The Motion blur settings (Swift `MotionBlurPanel`): what blurs as it moves and how long the
//! shutter stays open. Export draws it; the preview shows it while paused.

use cornermark_core::project::{MotionBlur, MotionBlurScope};
use cornermark_design::{ComponentSize, Role, SegmentStyle, Segments, Slider, Theme, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{El, Tx, col, row, text};

use super::window::VideoEditorWindow;
use crate::capture::overlay::readout_number;

const SCOPES: [MotionBlurScope; 3] = [MotionBlurScope::Off, MotionBlurScope::Zooms, MotionBlurScope::ZoomsAndCursor];

fn title(scope: MotionBlurScope) -> String {
    match scope {
        MotionBlurScope::Off => tr("Off"),
        MotionBlurScope::Zooms => tr("Zooms"),
        MotionBlurScope::ZoomsAndCursor => tr("Zooms + cursor"),
    }
}

/// The one line under the scope.
fn explanation(scope: MotionBlurScope) -> String {
    match scope {
        MotionBlurScope::Off => tr("Every frame is sharp."),
        MotionBlurScope::Zooms => tr("Zooms and pans blur as they move."),
        MotionBlurScope::ZoomsAndCursor => tr("Zooms, pans and a fast cursor blur."),
    }
}

/// The whole story, for the tooltip and screen readers.
fn detail(scope: MotionBlurScope) -> String {
    match scope {
        MotionBlurScope::Off => tr("Every frame is sharp."),
        MotionBlurScope::Zooms => tr("Zooms and pans blur as they move. The cursor blurs only when a zoom carries it."),
        MotionBlurScope::ZoomsAndCursor => tr("Zooms, pans and a fast cursor blur as they move."),
    }
}

fn degrees(angle: f64) -> String {
    tr_args("{angle}°", &[("angle", readout_number(angle.round() as i64).into())])
}

/// The section, `inner` wide, with a label column `label_width` wide beside the slider.
pub fn section(s: &VideoEditorWindow, t: Theme, inner: f32, label_width: f32, readout_width: f32) -> El {
    let blur = s.project.edits.motion_blur;
    let on = blur.scope != MotionBlurScope::Off;
    let labels: Vec<String> = SCOPES.iter().map(|&k| title(k)).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let scope = Segments::labels(&refs)
        .style(SegmentStyle::Track)
        .size(ComponentSize::Small)
        .selected(SCOPES.iter().position(|&k| k == blur.scope).unwrap_or(0))
        .fill_width(inner, &[])
        .build(t, |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
            if let Some(&scope) = SCOPES.get(i)
                && scope != s.project.edits.motion_blur.scope
            {
                s.edit(|e| e.motion_blur.scope = scope, None);
            }
            tx.instant();
        })
        .key("video.blur.scope")
        .label(tr("Motion blur"))
        .help(detail(blur.scope));
    let shown = degrees(blur.shutter_angle);
    let slider = Slider::new(tr("Intensity"), blur.shutter_angle, MotionBlur::SHUTTER_RANGE.0, MotionBlur::SHUTTER_RANGE.1)
        .value_text(tr_args("{angle} degrees", &[("angle", readout_number(blur.shutter_angle.round() as i64).into())]))
        .width(inner - label_width - space::S8 - readout_width)
        .disabled(!on)
        .build(t, |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
            // Whole steps of 5° read cleanly and leave room to fine-tune.
            let angle = (v / 5.0).round() * 5.0;
            if angle != s.project.edits.motion_blur.shutter_angle {
                s.edit(|e| e.motion_blur.shutter_angle = angle, Some("blur.shutter"));
            }
            tx.instant();
        })
        .key("video.blur.intensity")
        .help(tr("How long the shutter stays open in each frame. 180° is half a frame, 360° a whole one."));
    let label_color = if on { Role::TextSecondary } else { Role::TextDisabled };
    let mut out = col()
        .key("video.blur")
        .w(inner)
        .gap(space::S4)
        .child(text(tr("Motion blur")).font(type_::LABEL).color(t.c(Role::TextPrimary)))
        .child(scope)
        .child(text(explanation(blur.scope)).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().key("video.blur.note"))
        .child(
            row()
                .h(cornermark_design::size::CONTROL)
                .items_center()
                .child(text(tr("Intensity")).font(type_::CAPTION).color(t.c(label_color)).w(label_width).truncate())
                .child(
                    row()
                        .gap(space::S8)
                        .items_center()
                        .child(slider)
                        .child(text(shown).font(type_::READOUT).color(t.c(label_color)).w(readout_width).a11y_hidden()),
                ),
        );
    // It describes blur that is on; with blur off it would promise blur the export does not have.
    if on {
        out = out.child(
            text(tr("The preview shows blur while paused."))
                .font(type_::CAPTION)
                .color(t.c(Role::TextSecondary))
                .wrap()
                .key("video.blur.preview")
                .help(tr("What was recorded stays sharp. The preview shows blur while paused, and the export always includes it.")),
        );
    }
    out
}
