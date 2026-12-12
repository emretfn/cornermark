//! The Audio settings (Swift `AudioPanel`): each sound track on or off at its own Track level,
//! and the Microphone track's Voice cleanup under it: the master switch, then Low cut, Noise
//! removal, Noise gate and Leveling in the order they run, each with its one setting. Export and
//! the preview mix by what it says; the recorded files never change.

use cornermark_core::project::{AudioEdits, AudioTrack, AudioTrackLevel, Origin, VoiceCleanup};
use cornermark_design::{Checkbox, Role, Slider, Theme, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{El, Tx, col, el, row, text};

use super::window::VideoEditorWindow;
use crate::capture::overlay::readout_number;

const INNER: f32 = super::panel::WIDTH - 2.0 * space::S16;
const LABEL_COLUMN: f32 = 64.0;
const READOUT_WIDTH: f32 = 48.0;
/// Step settings sit under their checkbox, indented like Swift's rows.
const INDENT: f32 = space::S24;

/// "Microphone", "System audio" (Swift `AudioTrack.localizedTitle`).
pub fn track_title(track: AudioTrack) -> String {
    match track {
        AudioTrack::Microphone => tr("Microphone"),
        AudioTrack::SystemAudio => tr("System audio"),
    }
}

/// "80%" (Swift `Digits.percent`).
pub fn percent(fraction: f64) -> String {
    tr_args("{value}%", &[("value", readout_number((fraction * 100.0).round() as i64).into())])
}

/// "80 Hz" (Swift `AudioPanel.hertz`).
pub fn hertz(value: f64) -> String {
    tr_args("{frequency} Hz", &[("frequency", readout_number(value.round() as i64).into())])
}

/// "-50 dB", after a left-to-right mark so the minus stays in front in right-to-left languages
/// (Swift `AudioPanel.decibels`).
pub fn decibels(value: f64) -> String {
    tr_args("{level} dB", &[("level", format!("\u{200E}{}", readout_number(value.round() as i64)).into())])
}

fn level_of(a: &mut AudioEdits, track: AudioTrack) -> &mut AudioTrackLevel {
    match track {
        AudioTrack::Microphone => &mut a.microphone,
        AudioTrack::SystemAudio => &mut a.system_audio,
    }
}

/// The tracks the recording has, microphone first (Swift `Source.audioTracks`).
pub fn tracks(s: &VideoEditorWindow) -> Vec<AudioTrack> {
    let src = &s.project.source;
    [(AudioTrack::Microphone, src.microphone.is_some()), (AudioTrack::SystemAudio, src.system_audio.is_some())]
        .into_iter()
        .filter_map(|(t, has)| has.then_some(t))
        .collect()
}

/// Whether Noise removal can run: the system has the unit, and no render said otherwise.
pub fn noise_removal_runs(s: &VideoEditorWindow) -> bool {
    s.noise_removal_available && cornermark_record::voice::noise_removal_available()
}

/// The Audio section's panel, under the section's title (Swift `AudioPanel`, or the inspector's
/// note when the recording has no sound).
pub fn section(s: &VideoEditorWindow, t: Theme) -> El {
    let mut out = col().key("video.audio").w(INNER).gap(space::S4);
    let tracks = tracks(s);
    if tracks.is_empty() {
        // Swift `InspectorView.note(.audio, …)`.
        let note = match s.project.source.origin {
            Origin::File if s.has_own_sound => tr("This video plays and exports with its own sound."),
            Origin::File => tr("This video has no sound."),
            Origin::Recording => {
                tr("This recording has no sound. Turn on Record microphone or Record system audio in Audio settings before you record.")
            }
        };
        return out.child(text(note).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().w(INNER).key("video.audio.note"));
    }
    let audio = s.project.edits.audio;
    for track in tracks {
        let level = match track {
            AudioTrack::Microphone => audio.microphone,
            AudioTrack::SystemAudio => audio.system_audio,
        };
        let id = track.raw();
        let title = track_title(track);
        out = out.child(Checkbox::new(title.clone(), level.is_on).build(t).key(format!("video.audio.{id}")).on_press(
            move |s: &mut VideoEditorWindow, tx: &mut Tx| {
                s.edit(|e| level_of(&mut e.audio, track).is_on = !level_of(&mut e.audio, track).is_on, None);
                tx.instant();
            },
        ));
        let key: &'static str = match track {
            AudioTrack::Microphone => "audio.microphone.level",
            AudioTrack::SystemAudio => "audio.systemAudio.level",
        };
        out = out.child(slider_row(
            t,
            &tr("Level"),
            &tr_args("{track} level", &[("track", title.into())]),
            &format!("video.audio.{id}.level"),
            level.level,
            AudioTrackLevel::RANGE,
            percent(level.level),
            level.is_on,
            0.0,
            move |s: &mut VideoEditorWindow, v: f64| {
                s.edit(|e| level_of(&mut e.audio, track).level = (v * 100.0).round() / 100.0, Some(key));
            },
        ));
        if track == AudioTrack::Microphone {
            out = out.child(el().h(space::S12)).child(voice_cleanup(s, t, &audio.voice_cleanup));
        }
    }
    out
}

/// One Voice cleanup step: its checkbox and, with a setting, the slider row under it.
struct Step {
    title: String,
    id: &'static str,
    tip: String,
    on: bool,
    toggle: fn(&mut VoiceCleanup),
    setting: Option<Setting>,
    noise_removal: bool,
}

struct Setting {
    row: String,
    label: String,
    name: &'static str,
    value: f64,
    range: (f64, f64),
    shown: String,
    key: &'static str,
    set: fn(&mut VoiceCleanup, f64),
}

fn voice_cleanup(s: &VideoEditorWindow, t: Theme, v: &VoiceCleanup) -> El {
    let runs = noise_removal_runs(s);
    let unavailable = tr("Not available on this Mac");
    let master = Checkbox::new(tr("Voice cleanup"), v.is_on)
        .build(t)
        .key("video.audio.voiceCleanup")
        .help(tr("Cleans up the microphone in preview and export. The recorded sound is never changed."))
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.edit(|e| e.audio.voice_cleanup.is_on = !e.audio.voice_cleanup.is_on, None);
            tx.instant();
        });
    let mut head = row().gap(space::S8).items_center().child(master);
    if s.voice_preparing {
        head = head.child(
            text(tr("Cleaning up voice…"))
                .font(type_::CAPTION)
                .color(t.c(Role::TextSecondary))
                .help(preparing_tip(s))
                .key("video.audio.voiceCleanup.preparing"),
        );
    }
    let steps = [
        Step {
            title: tr("Low cut"),
            id: "lowCut",
            tip: tr("Removes hum and rumble below the chosen frequency."),
            on: v.low_cut_on,
            toggle: |c| c.low_cut_on = !c.low_cut_on,
            setting: Some(Setting {
                row: tr("Frequency"),
                label: tr("Low cut frequency"),
                name: "frequency",
                value: v.low_cut_frequency,
                range: VoiceCleanup::LOW_CUT_RANGE,
                shown: hertz(v.low_cut_frequency),
                key: "audio.voiceCleanup.lowCut",
                set: |c, x| c.low_cut_frequency = x.round(),
            }),
            noise_removal: false,
        },
        Step {
            title: tr("Noise removal"),
            id: "noiseRemoval",
            tip: tr("Takes steady background noise, like a fan or a busy street, out from behind your voice."),
            on: v.noise_removal_on,
            toggle: |c| c.noise_removal_on = !c.noise_removal_on,
            setting: Some(Setting {
                row: tr("Strength"),
                label: tr("Noise removal strength"),
                name: "strength",
                value: v.noise_removal_strength,
                range: VoiceCleanup::NOISE_REMOVAL_RANGE,
                shown: percent(v.noise_removal_strength),
                key: "audio.voiceCleanup.noiseRemoval",
                set: |c, x| c.noise_removal_strength = (x * 100.0).round() / 100.0,
            }),
            noise_removal: true,
        },
        Step {
            title: tr("Noise gate"),
            id: "noiseGate",
            tip: tr(
                "Silences the microphone while its sound stays below the threshold, for quiet sounds such as breaths between sentences.",
            ),
            on: v.noise_gate_on,
            toggle: |c| c.noise_gate_on = !c.noise_gate_on,
            setting: Some(Setting {
                row: tr("Threshold"),
                label: tr("Noise gate threshold"),
                name: "threshold",
                value: v.noise_gate_threshold,
                range: VoiceCleanup::NOISE_GATE_RANGE,
                shown: decibels(v.noise_gate_threshold),
                key: "audio.voiceCleanup.noiseGate",
                set: |c, x| c.noise_gate_threshold = x.round(),
            }),
            noise_removal: false,
        },
        Step {
            title: tr("Leveling"),
            id: "leveling",
            tip: tr("Evens out loud and soft speech and brings the microphone to a steady loudness."),
            on: v.leveling_on,
            toggle: |c| c.leveling_on = !c.leveling_on,
            setting: None,
            noise_removal: false,
        },
    ];
    let mut out = col().gap(space::S4).child(head);
    for step in steps {
        let available = !step.noise_removal || runs;
        let enabled = v.is_on && available;
        // A step that cannot run is greyed out but keeps showing what the project says, and its
        // help says why.
        let tip = if available { step.tip.clone() } else { unavailable.clone() };
        let toggle = step.toggle;
        out = out.child(
            Checkbox::new(step.title.clone(), step.on)
                .disabled(!enabled)
                .build(t)
                .key(format!("video.audio.voiceCleanup.{}", step.id))
                .help(tip)
                .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
                    s.edit(|e| toggle(&mut e.audio.voice_cleanup), None);
                    tx.instant();
                }),
        );
        if let Some(setting) = step.setting {
            let set = setting.set;
            let key = setting.key;
            out = out.child(row().pl(INDENT).child(slider_row(
                t,
                &setting.row,
                &setting.label,
                &format!("video.audio.voiceCleanup.{}.{}", step.id, setting.name),
                setting.value,
                setting.range,
                setting.shown,
                enabled && step.on,
                INDENT,
                move |s: &mut VideoEditorWindow, x: f64| s.edit(|e| set(&mut e.audio.voice_cleanup, x), Some(key)),
            )));
        }
        // Noise removal is the one step this system may lack (Swift `noiseRemovalNote`). The
        // note's words name a Mac, so Windows greys the step without it.
        if step.noise_removal && !runs && cfg!(target_os = "macos") {
            out = out.child(
                row().pl(INDENT).child(
                    text(unavailable.clone())
                        .font(type_::CAPTION)
                        .color(t.c(Role::TextSecondary))
                        .key("video.audio.voiceCleanup.noiseRemoval.unavailable"),
                ),
            );
        }
    }
    out
}

/// What the preview plays while the cleaned microphone is made (Swift `CleanupNotice.tip`).
pub fn preparing_tip(s: &VideoEditorWindow) -> String {
    if s.plays_recorded_microphone {
        tr("The preview plays the original microphone until cleanup finishes.")
    } else {
        tr("The preview plays the previous sound until cleanup finishes.")
    }
}

/// The transport's "Cleaning up voice…" while the cleaned Microphone track is made (Swift
/// `TransportBar` cleanup notice); nothing otherwise.
pub fn cleanup_notice(s: &VideoEditorWindow, t: Theme) -> El {
    if !s.voice_preparing {
        return el().key("video.voiceCleanup.preparing");
    }
    text(tr("Cleaning up voice…"))
        .font(type_::CAPTION)
        .color(t.c(Role::TextSecondary))
        .help(preparing_tip(s))
        .label(tr("Cleaning up voice…"))
        .key("video.voiceCleanup.preparing")
}

#[allow(clippy::too_many_arguments)]
fn slider_row(
    t: Theme,
    row_title: &str,
    label: &str,
    key: &str,
    value: f64,
    range: (f64, f64),
    shown: String,
    enabled: bool,
    indent: f32,
    set: impl Fn(&mut VideoEditorWindow, f64) + Clone + 'static,
) -> El {
    let slider = Slider::new(label.to_owned(), value, range.0, range.1)
        .value_text(shown.clone())
        .disabled(!enabled)
        .width(INNER - indent - LABEL_COLUMN - space::S8 - READOUT_WIDTH)
        .build(t, move |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
            set(s, v);
            tx.instant();
        });
    let label_color = if enabled { Role::TextSecondary } else { Role::TextDisabled };
    row()
        .h(cornermark_design::size::CONTROL)
        .items_center()
        .child(text(row_title.to_owned()).font(type_::CAPTION).color(t.c(label_color)).w(LABEL_COLUMN).truncate())
        .child(
            row()
                .gap(space::S8)
                .items_center()
                .child(slider.key(key.to_owned()))
                .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(READOUT_WIDTH).a11y_hidden()),
        )
}
