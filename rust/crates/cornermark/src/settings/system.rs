//! What the Settings window asks of the system (Swift `AppEnvironment`'s part the panes use):
//! permission status, microphones, the default save folder, the login item, opening a System
//! Settings pane, picking a folder. [`Live`] is the real one; [`Fake`] answers tests.
//!
//! Permission calls only read the status. Only [`System::request`] asks: the Audio pane's Request
//! Access button and its microphone checkbox, turned on while macOS has not asked yet, show the
//! microphone prompt there, with the pane's explanation already on screen (R3). Screen Recording
//! and camera requests still only log here (their flows: C1, R4).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark_record::audio::{AudioPacing, AudioPattern, AudioSource, AudioUnavailable, ChunkSink, ScriptedAudioSource};

use crate::recording::audio::AudioServices;

/// Whether the app may use a device (Swift `DeviceAccess`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Allowed,
    Denied,
    NotAsked,
}

/// A microphone the system lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}

/// A System Settings pane a button opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyPane {
    ScreenRecording,
    InputMonitoring,
    Microphone,
    Camera,
}

impl PrivacyPane {
    /// The macOS link that opens it (Swift `AppEnvironment.*PaneURL`).
    pub fn mac_url(self) -> &'static str {
        match self {
            PrivacyPane::ScreenRecording => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            PrivacyPane::InputMonitoring => "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent",
            PrivacyPane::Microphone => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            PrivacyPane::Camera => "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera",
        }
    }

    /// The Windows Settings page for it, where there is one.
    pub fn windows_url(self) -> Option<&'static str> {
        match self {
            PrivacyPane::Microphone => Some("ms-settings:privacy-microphone"),
            PrivacyPane::Camera => Some("ms-settings:privacy-webcam"),
            PrivacyPane::ScreenRecording | PrivacyPane::InputMonitoring => None,
        }
    }
}

/// A permission a button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    ScreenRecording,
    Microphone,
    Camera,
}

/// The system, as the Settings window sees it.
pub trait System: Send + Sync {
    /// Screen Recording, read without asking.
    fn screen_permission(&self) -> bool;
    /// Input Monitoring, read without asking.
    fn input_permission(&self) -> bool;
    fn microphone_access(&self) -> Access;
    fn camera_access(&self) -> Access;
    fn microphones(&self) -> Vec<Microphone>;
    /// Where captures go when no folder is chosen: the Desktop.
    fn default_save_folder(&self) -> PathBuf;
    /// The running version, shown in Settings > General.
    fn version(&self) -> Option<String>;
    /// Registers or unregisters the login item. The error says why it failed.
    fn set_login_item(&self, enabled: bool) -> Result<(), String>;
    fn login_item_enabled(&self) -> bool;
    fn open_privacy_pane(&self, pane: PrivacyPane);
    /// Asks for a folder. Blocks until it is chosen or cancelled.
    fn pick_folder(&self) -> Option<PathBuf>;
    /// A permission request from a button. See the module notes.
    fn request(&self, what: Request);
    /// Microphone `id` (`None` = the system default), not yet started, for the Audio pane's level.
    /// Opening it never asks for access: the pane only listens once access is allowed.
    fn open_microphone(&self, id: Option<String>) -> Option<Box<dyn AudioSource>>;
    /// The alert sound for a key the shortcut recorder refuses (Swift `playRefusedSound`).
    fn refused_key(&self);
}

/// The real system. Status reads never prompt.
#[derive(Debug, Default)]
pub struct Live;

impl System for Live {
    fn refused_key(&self) {
        cornermark_platform::beep();
    }
    fn screen_permission(&self) -> bool {
        cornermark_platform::screen_capture_allowed()
    }

    fn input_permission(&self) -> bool {
        cornermark_platform::input_monitoring_allowed()
    }

    fn microphone_access(&self) -> Access {
        access((AudioServices::for_this_instance().microphone_access)())
    }

    fn camera_access(&self) -> Access {
        access(cornermark_platform::camera_access())
    }

    /// The microphones the system lists (a scripted instance: its test microphones). Listing
    /// needs no access and shows no prompt.
    fn microphones(&self) -> Vec<Microphone> {
        (AudioServices::for_this_instance().microphones)().into_iter().map(|d| Microphone { id: d.id, name: d.name }).collect()
    }

    fn default_save_folder(&self) -> PathBuf {
        crate::places::default_save_folder()
    }

    fn version(&self) -> Option<String> {
        Some(env!("CARGO_PKG_VERSION").to_owned())
    }

    fn set_login_item(&self, enabled: bool) -> Result<(), String> {
        rune::set_login_item(enabled).map(|_| ()).map_err(|e| e.to_string())
    }

    fn login_item_enabled(&self) -> bool {
        rune::login_item_status().is_enabled()
    }

    fn open_privacy_pane(&self, pane: PrivacyPane) {
        let url = if cfg!(windows) { pane.windows_url() } else { Some(pane.mac_url()) };
        if let Some(url) = url
            && !cornermark_platform::open_settings_link(url)
        {
            crate::log::error(&format!("could not open {url}"));
        }
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        cornermark_platform::pick_folder(&cornermark_l10n::tr("Choose"))
    }

    fn request(&self, what: Request) {
        match what {
            Request::Microphone => {
                crate::log::notice("microphone access requested");
                (AudioServices::for_this_instance().request_microphone)(Box::new(|granted| {
                    crate::log::notice(&format!("microphone access answer granted={granted}"));
                }));
            }
            _ => crate::log::error(&format!("{what:?} access is asked for by the capture and recording flows, not yet built")),
        }
    }

    fn open_microphone(&self, id: Option<String>) -> Option<Box<dyn AudioSource>> {
        (AudioServices::for_this_instance().microphone)(id)
    }
}

fn access(a: cornermark_platform::DeviceAccess) -> Access {
    match a {
        cornermark_platform::DeviceAccess::Allowed => Access::Allowed,
        cornermark_platform::DeviceAccess::Denied => Access::Denied,
        cornermark_platform::DeviceAccess::NotAsked => Access::NotAsked,
    }
}

/// A system that answers what a test sets, and records what it was asked to do.
#[derive(Debug)]
pub struct Fake {
    pub state: Mutex<FakeState>,
}

/// What [`Fake`] answers and what it saw.
#[derive(Clone, Debug)]
pub struct FakeState {
    pub screen: bool,
    pub input: bool,
    pub microphone: Access,
    pub camera: Access,
    pub microphones: Vec<Microphone>,
    pub save_folder: PathBuf,
    pub version: Option<String>,
    pub login_item: bool,
    /// When set, changing the login item fails with this reason.
    pub login_failure: Option<String>,
    /// What the folder picker answers.
    pub picked_folder: Option<PathBuf>,
    pub opened: Vec<PrivacyPane>,
    pub requested: Vec<Request>,
    /// The microphones the Audio pane opened to show the level, by id.
    pub listened: Vec<Option<String>>,
    /// When set, a microphone the pane opens cannot start.
    pub microphone_fails: bool,
    /// Keys the shortcut recorder refused (each would beep).
    pub refused_keys: u32,
}

impl Default for Fake {
    fn default() -> Fake {
        Fake {
            state: Mutex::new(FakeState {
                screen: true,
                input: true,
                microphone: Access::Allowed,
                camera: Access::Allowed,
                microphones: Vec::new(),
                save_folder: PathBuf::from("/Users/test/Desktop"),
                version: Some("0.2.1".into()),
                login_item: false,
                login_failure: None,
                picked_folder: None,
                opened: Vec::new(),
                requested: Vec::new(),
                listened: Vec::new(),
                microphone_fails: false,
                refused_keys: 0,
            }),
        }
    }
}

impl Fake {
    pub fn with(&self, f: impl FnOnce(&mut FakeState)) {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn get(&self) -> FakeState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl System for Fake {
    fn refused_key(&self) {
        self.with(|s| s.refused_keys += 1);
    }
    fn screen_permission(&self) -> bool {
        self.get().screen
    }
    fn input_permission(&self) -> bool {
        self.get().input
    }
    fn microphone_access(&self) -> Access {
        self.get().microphone
    }
    fn camera_access(&self) -> Access {
        self.get().camera
    }
    fn microphones(&self) -> Vec<Microphone> {
        self.get().microphones
    }
    fn default_save_folder(&self) -> PathBuf {
        self.get().save_folder
    }
    fn version(&self) -> Option<String> {
        self.get().version
    }
    fn set_login_item(&self, enabled: bool) -> Result<(), String> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(why) = &s.login_failure {
            return Err(why.clone());
        }
        s.login_item = enabled;
        Ok(())
    }
    fn login_item_enabled(&self) -> bool {
        self.get().login_item
    }
    fn open_privacy_pane(&self, pane: PrivacyPane) {
        self.with(|s| s.opened.push(pane));
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.get().picked_folder
    }
    fn request(&self, what: Request) {
        self.with(|s| s.requested.push(what));
    }
    /// A synthetic voice that never goes quiet, never a device.
    fn open_microphone(&self, id: Option<String>) -> Option<Box<dyn AudioSource>> {
        let fails = self.get().microphone_fails;
        self.with(|s| s.listened.push(id.clone()));
        if fails {
            return Some(Box::new(Unavailable));
        }
        let pattern = AudioPattern::voice(None, 0.0, id.as_deref() == Some("scripted.interface"));
        Some(Box::new(ScriptedAudioSource::new(pattern, AudioPacing::Realtime)))
    }
}

/// A microphone that cannot start (unplugged, or in use).
struct Unavailable;

impl AudioSource for Unavailable {
    fn start(&mut self, _deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        Err(AudioUnavailable::NoDevice)
    }
    fn stop(&mut self) {}
}

/// A microphone the Audio pane is listening to, to show its level. Dropping it stops it.
pub struct Listening {
    pub id: Option<String>,
    pub hearing: crate::recording::audio::MicrophoneHearing,
    source: Box<dyn AudioSource>,
}

impl Listening {
    /// Starts `source`; the error when it cannot.
    pub fn start(id: Option<String>, mut source: Box<dyn AudioSource>) -> Result<Listening, AudioUnavailable> {
        let hearing = crate::recording::audio::MicrophoneHearing::new(cornermark_record::audio::clock_now());
        let heard = hearing.clone();
        source.start(Arc::new(move |chunk| heard.hear_chunk(&chunk)))?;
        Ok(Listening { id, hearing, source })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.source.stop();
    }
}
