//! What the Settings window asks of the system (Swift `AppEnvironment`'s part the panes use):
//! permission status, microphones, the default save folder, the login item, opening a System
//! Settings pane, picking a folder. [`Live`] is the real one; [`Fake`] answers tests.
//!
//! Permission calls only read the status. Nothing here asks the system for a permission: the
//! Request and Allow buttons hand the request to [`System::request`], which in this milestone
//! records it and asks nothing (the permission flows arrive with capture and recording).

use std::path::PathBuf;
use std::sync::Mutex;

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
    /// A permission request from a button. See the module notes: nothing is asked yet.
    fn request(&self, what: Request);
}

/// The real system. Status reads never prompt.
#[derive(Debug, Default)]
pub struct Live;

impl System for Live {
    fn screen_permission(&self) -> bool {
        cornermark_platform::screen_capture_allowed()
    }

    fn input_permission(&self) -> bool {
        cornermark_platform::input_monitoring_allowed()
    }

    fn microphone_access(&self) -> Access {
        access(cornermark_platform::microphone_access())
    }

    fn camera_access(&self) -> Access {
        access(cornermark_platform::camera_access())
    }

    /// The device list arrives with the recording sources (R3); until then only the system
    /// default is offered, which is what a recording uses anyway.
    fn microphones(&self) -> Vec<Microphone> {
        Vec::new()
    }

    fn default_save_folder(&self) -> PathBuf {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        home.join("Desktop")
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
            eprintln!("cornermark: could not open {url}");
        }
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        cornermark_platform::pick_folder(&cornermark_l10n::tr("Choose"))
    }

    fn request(&self, what: Request) {
        eprintln!("cornermark: {what:?} access is asked for by the capture and recording flows, not yet built");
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
}
