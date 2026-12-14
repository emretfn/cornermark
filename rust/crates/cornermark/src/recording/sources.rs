//! The recording panel's source toggles (Swift `RecordingSourceToggles`). They read and write the
//! same Recording settings as the Settings panes, and a toggle turned on asks for its permission
//! when the system has not asked yet, so the question comes the moment someone wants the source.
//!
//! A toggle shows on only when the next recording really takes the source: wanted in the settings
//! and allowed. A refused source is written off, so the panel and Settings agree, and the note says
//! how to allow it.
//!
//! Each source reaches its permission through a seam its ticket fills ([`SourceToggles::set_access`]):
//! R3 the microphone and system audio, R4 the camera, R5 clicks and keystrokes (Input Monitoring).
//! Until then the toggle stays off, the note says nothing about it, and a click says it is not
//! available yet.

use std::sync::{Arc, Mutex};

use cornermark_l10n::{tr, tr_args};

use crate::capture::record_panel::{RecordingSource, RecordingSources, SourceNote};
use crate::settings::{RecordingPreferences, SharedStore, lock};

/// Where a permission stands, read without asking (Swift `PermissionAnswer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionAnswer {
    Allowed,
    Denied,
    NotAsked,
}

/// One source's permission, as its ticket reads and asks for it.
pub trait SourceAccess: Send + Sync {
    /// `None` for a source that needs no permission beyond Screen Recording (system audio).
    fn answer(&self) -> Option<PermissionAnswer>;
    /// Asks the system; `done(granted)` may run on any thread.
    fn request(&self, done: Box<dyn FnOnce(bool) + Send>);
}

/// The ticket that brings each source.
pub fn source_ticket(source: RecordingSource) -> &'static str {
    match source {
        RecordingSource::Microphone | RecordingSource::SystemAudio => "R3",
        RecordingSource::Camera => "R4",
        RecordingSource::Clicks | RecordingSource::Keystrokes => "R5",
    }
}

/// Whether the settings ask for `source`.
pub fn is_wanted(source: RecordingSource, p: &RecordingPreferences) -> bool {
    match source {
        RecordingSource::Microphone => p.audio.microphone,
        RecordingSource::SystemAudio => p.audio.system_audio,
        RecordingSource::Camera => p.camera.is_visible,
        RecordingSource::Clicks => p.clicks.is_visible,
        RecordingSource::Keystrokes => p.keystrokes.is_visible,
    }
}

fn set(source: RecordingSource, on: bool, p: &mut RecordingPreferences) {
    match source {
        RecordingSource::Microphone => p.audio.microphone = on,
        RecordingSource::SystemAudio => p.audio.system_audio = on,
        RecordingSource::Camera => p.camera.is_visible = on,
        RecordingSource::Clicks => p.clicks.is_visible = on,
        RecordingSource::Keystrokes => p.keystrokes.is_visible = on,
    }
}

/// How to allow a source the system refused (Swift `deniedNote`).
pub fn denied_note(source: RecordingSource) -> String {
    if crate::actions::KeyLabels::windows_wording() {
        match source {
            RecordingSource::Microphone => return tr("Turn on microphone access in Settings > Privacy & security > Microphone."),
            RecordingSource::Camera => return tr("Turn on camera access in Settings > Privacy & security > Camera."),
            _ => {}
        }
    }
    match source {
        RecordingSource::Microphone => tr("Turn on Cornermark in System Settings > Privacy & Security > Microphone."),
        RecordingSource::SystemAudio => tr("Turn on Cornermark in System Settings > Privacy & Security > Screen & System Audio Recording."),
        RecordingSource::Camera => tr("Turn on Cornermark in System Settings > Privacy & Security > Camera."),
        RecordingSource::Clicks | RecordingSource::Keystrokes => {
            tr("Turn on Cornermark in System Settings > Privacy & Security > Input Monitoring, then reopen it.")
        }
    }
}

#[derive(Default)]
struct State {
    access: Vec<(RecordingSource, Arc<dyn SourceAccess>)>,
    /// The source the system just refused. Its note stays until the next toggle changes a setting.
    refused: Option<RecordingSource>,
    asking: Vec<RecordingSource>,
}

/// Hears an answer that changed what the panel shows.
type Changed = Arc<dyn Fn() + Send + Sync>;

/// The toggles' state and what a click does. Cheap to clone.
#[derive(Clone)]
pub struct SourceToggles {
    settings: SharedStore,
    state: Arc<Mutex<State>>,
    /// Called once an answer from the system changes what the panel shows (any thread).
    on_change: Arc<Mutex<Option<Changed>>>,
}

impl SourceToggles {
    pub fn new(settings: SharedStore) -> SourceToggles {
        SourceToggles { settings, state: Arc::default(), on_change: Arc::default() }
    }

    /// Fills `source`'s seam: from now on its toggle reads and asks for its permission through `access`.
    pub fn set_access(&self, source: RecordingSource, access: Arc<dyn SourceAccess>) {
        let mut s = self.lock();
        s.access.retain(|(k, _)| *k != source);
        s.access.push((source, access));
    }

    /// Calls `f` when an answer arrives (the overlay draws again).
    pub fn on_change(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *self.on_change.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn access(&self, source: RecordingSource) -> Option<Arc<dyn SourceAccess>> {
        self.lock().access.iter().find(|(k, _)| *k == source).map(|(_, a)| a.clone())
    }

    /// `None` while the source's ticket has not filled its seam.
    fn answer(&self, source: RecordingSource) -> Option<Option<PermissionAnswer>> {
        self.access(source).map(|a| a.answer())
    }

    /// What the panel shows (Swift `state`).
    pub fn state(&self) -> RecordingSources {
        let prefs = lock(&self.settings).value().recording.clone();
        let available = |s: RecordingSource| self.answer(s).is_some();
        let allowed = |s: RecordingSource| matches!(self.answer(s), Some(None | Some(PermissionAnswer::Allowed)));
        let on: Vec<RecordingSource> = RecordingSource::ALL.into_iter().filter(|s| is_wanted(*s, &prefs) && allowed(*s)).collect();
        let (asking, refused) = {
            let s = self.lock();
            (s.asking.clone(), s.refused)
        };
        if !asking.is_empty() {
            return RecordingSources {
                on,
                pending: asking,
                note: Some(SourceNote::Waiting(tr("Waiting for permission. Answer the macOS prompt to go on."))),
            };
        }
        if let Some(refused) = refused {
            return RecordingSources { on, pending: Vec::new(), note: Some(SourceNote::Blocked(denied_note(refused))) };
        }
        let waiting = RecordingSource::ALL.into_iter().find(|s| available(*s) && is_wanted(*s, &prefs) && !on.contains(s));
        if let Some(waiting) = waiting {
            let text = if self.answer(waiting) == Some(Some(PermissionAnswer::Denied)) {
                denied_note(waiting)
            } else {
                tr_args("Turn on {source} to allow access.", &[("source", waiting.name().into())])
            };
            return RecordingSources { on, pending: Vec::new(), note: Some(SourceNote::Blocked(text)) };
        }
        if on.contains(&RecordingSource::Microphone) || on.contains(&RecordingSource::SystemAudio) {
            return RecordingSources { on, pending: Vec::new(), note: Some(SourceNote::Hint(tr("Record GIF never records sound."))) };
        }
        RecordingSources { on, pending: Vec::new(), note: None }
    }

    /// A click on `source`'s toggle (Swift `toggle`).
    pub fn toggle(&self, source: RecordingSource) {
        let Some(access) = self.access(source) else {
            crate::links::log(&format!("recording panel source={}: not available yet ({})", source.raw(), source_ticket(source)));
            return;
        };
        if self.state().on.contains(&source) {
            return self.write(source, false, None);
        }
        match access.answer().unwrap_or(PermissionAnswer::Allowed) {
            PermissionAnswer::Allowed => self.write(source, true, None),
            PermissionAnswer::Denied => self.write(source, false, Some(source)),
            PermissionAnswer::NotAsked => {
                {
                    let mut s = self.lock();
                    if s.asking.contains(&source) {
                        return;
                    }
                    s.asking.push(source);
                }
                crate::log::notice(&format!("recording panel asks for access source={}", source.raw()));
                self.changed();
                let me = self.clone();
                access.request(Box::new(move |granted| {
                    me.lock().asking.retain(|s| *s != source);
                    crate::log::notice(&format!("recording panel access answer source={} granted={granted}", source.raw()));
                    me.write(source, granted, (!granted).then_some(source));
                    me.changed();
                }));
            }
        }
    }

    /// Forgets a refusal, so a new overlay starts from the settings alone.
    pub fn reset(&self) {
        self.lock().refused = None;
    }

    fn write(&self, source: RecordingSource, on: bool, refused: Option<RecordingSource>) {
        self.lock().refused = refused;
        lock(&self.settings).update(|v| set(source, on, &mut v.recording));
        crate::links::log(&format!("recording panel source={} on={on}", source.raw()));
    }

    fn changed(&self) {
        let f = self.on_change.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(f) = f {
            f();
        }
    }
}
