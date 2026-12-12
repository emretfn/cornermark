//! Settings > Audio with the recording sources in place (R3; Swift `AudioPane`): the microphone
//! list, the input level meter listening while the pane shows, and the explanation on screen
//! before the system's microphone prompt. The system is a fake whose microphone is a synthetic
//! voice: no device is opened and no permission is read or asked for.

use std::sync::Arc;
use std::time::Duration;

use cornermark::settings::form::metrics;
use cornermark::settings::system::{Access, Fake, Microphone, Request};
use cornermark::settings::window;
use cornermark::settings::{Pane, SettingsStore, SettingsWindow, lock, shared};
use rune::{ElementInfo, Env, Runtime};

struct World {
    rt: Runtime<SettingsWindow>,
    fake: Arc<Fake>,
}

fn world(set: impl FnOnce(&Fake)) -> World {
    let fake = Arc::new(Fake::default());
    set(&fake);
    let app = window::app(shared(SettingsStore::memory()), fake.clone());
    let mut rt = app.headless_runtime(metrics::WINDOW, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    World { rt, fake }
}

impl World {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn texts(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    fn reveal(&mut self, key: &str) {
        for _ in 0..40 {
            let [_, y, _, h] = self.find(key).rect;
            let middle = y + h / 2.0;
            if (60.0..500.0).contains(&middle) {
                return;
            }
            self.rt.wheel(480.0, 280.0, 280.0 - middle);
            self.frames(20);
        }
    }

    fn click(&mut self, key: &str) {
        self.reveal(key);
        let [x, y, w, h] = self.find(key).rect;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frames(2);
    }

    fn show(&mut self, pane: Pane) {
        self.click(&format!("settings.sidebar.{}", pane.id()));
    }

    fn microphone_on(&mut self, on: bool) {
        lock(&self.rt.state.store).update(|v| v.recording.audio.microphone = on);
        self.frames(2);
    }

    /// Lets the synthetic voice play for `ms` of real time, then draws.
    fn listen_for(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
        self.frames(3);
    }
}

#[test]
fn the_explanation_is_on_screen_before_the_microphone_prompt() {
    let mut w = world(|f| f.with(|s| s.microphone = Access::NotAsked));
    w.show(Pane::Audio);
    let texts = w.texts();
    assert!(texts.iter().any(|t| t == "Record MP4 and Record Project also record your voice."), "what the microphone is for");
    assert!(texts.iter().any(|t| t == "The microphone needs it. System audio does not."), "why access is needed");
    assert!(w.fake.get().requested.is_empty(), "nothing is asked while the explanation is read");
    w.click("audio.microphone");
    assert_eq!(w.fake.get().requested, [Request::Microphone], "the prompt comes once the person turns the microphone on");

    // With the microphone on and access still not given, the pane says why and offers the request.
    let mut w = world(|f| f.with(|s| s.microphone = Access::NotAsked));
    w.microphone_on(true);
    w.show(Pane::Audio);
    assert!(w.texts().iter().any(|t| t == "Request access so Cornermark can record your voice."));
    assert!(w.fake.get().requested.is_empty());
    w.click("audio.access.request");
    assert_eq!(w.fake.get().requested, [Request::Microphone]);
    assert!(w.fake.get().listened.is_empty(), "no microphone is opened before access is allowed");
}

#[test]
fn the_microphone_list_offers_the_system_default_then_every_microphone() {
    let mut w = world(|f| {
        f.with(|s| {
            s.microphones = vec![
                Microphone { id: "scripted.microphone".into(), name: "Test Microphone".into() },
                Microphone { id: "scripted.interface".into(), name: "Test Interface, input 1 of 2".into() },
            ]
        })
    });
    w.microphone_on(true);
    w.show(Pane::Audio);
    w.click("audio.device");
    w.frames(30);
    let items: Vec<String> = w.rt.elements().into_iter().filter(|e| e.role == "menuitemradio").filter_map(|e| e.label.or(e.text)).collect();
    assert_eq!(items, ["System default", "Test Microphone", "Test Interface, input 1 of 2"]);
    let item = w.rt.elements().into_iter().find(|e| {
        e.role == "menuitemradio"
            && (e.label.as_deref() == Some("Test Interface, input 1 of 2") || e.text.as_deref() == Some("Test Interface, input 1 of 2"))
    });
    let [x, y, iw, ih] = item.expect("the interface is offered").rect;
    w.rt.pointer_down(x + iw / 2.0, y + ih / 2.0);
    w.rt.pointer_up(x + iw / 2.0, y + ih / 2.0);
    w.frames(2);
    assert_eq!(lock(&w.rt.state.store).value().recording.audio.microphone_id.as_deref(), Some("scripted.interface"));
}

#[test]
fn the_input_level_meter_listens_only_while_the_audio_pane_shows_an_allowed_microphone() {
    let mut w = world(|_| {});
    w.show(Pane::Audio);
    w.listen_for(50);
    assert!(w.fake.get().listened.is_empty(), "the microphone is off: nothing listens");
    assert!(w.texts().iter().any(|t| t == "Turn on the microphone to see its level."));

    w.microphone_on(true);
    w.listen_for(250);
    assert_eq!(w.fake.get().listened, [None], "the system default is opened for the meter");
    assert!(w.rt.state.listening.is_some());
    assert!(w.rt.state.meter.shown > 0.2, "the voice moves the meter: {:?}", w.rt.state.meter);
    assert!(w.texts().iter().any(|t| t == "Speak to check the level."));

    lock(&w.rt.state.store).update(|v| v.recording.audio.microphone_id = Some("scripted.interface".into()));
    w.listen_for(100);
    assert_eq!(w.fake.get().listened, [None, Some("scripted.interface".into())], "a new choice is listened to at once");

    w.show(Pane::General);
    w.frames(2);
    assert!(w.rt.state.listening.is_none(), "leaving the pane stops listening");
    assert_eq!(w.rt.state.meter.shown, 0.0);

    w.fake.with(|s| s.microphone = Access::Denied);
    w.show(Pane::Audio);
    w.listen_for(50);
    assert!(w.rt.state.listening.is_none(), "without access nothing is opened");
    assert!(w.texts().iter().any(|t| t == "Shows once Cornermark may use the microphone."));
}

#[test]
fn a_microphone_that_cannot_open_says_so_under_the_meter() {
    let mut w = world(|f| f.with(|s| s.microphone_fails = true));
    w.microphone_on(true);
    w.show(Pane::Audio);
    w.listen_for(50);
    assert!(w.rt.state.listening.is_none());
    assert!(w.texts().iter().any(|t| t == "Unable to open this microphone. Choose another one above, or check that it is connected."));
    assert_eq!(w.fake.get().listened.len(), 1, "it is not retried on every frame");
}
