//! What a display recording leaves out of its picture (Swift `ContentExclusion.swift`). The live
//! stream and the synthetic display both ask [`ContentExclusion::plan`], so the list is decided in
//! one place. Cornermark's own process is always left out: the control bar, the countdown and every
//! other Cornermark window never appear in the video.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentExclusion {
    /// Notification banners stay on screen but out of the video.
    pub hides_notifications: bool,
    /// The icons on the desktop stay out of the video; the wallpaper and Finder's windows stay in.
    pub hides_desktop_icons: bool,
}

impl Default for ContentExclusion {
    fn default() -> ContentExclusion {
        ContentExclusion { hides_notifications: true, hides_desktop_icons: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub pid: i32,
    pub bundle_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    pub owner_pid: i32,
    /// The window server layer; desktop icons sit below every normal window.
    pub layer: i64,
}

/// Applications nobody films, and windows of theirs that are filmed anyway. An excluded application
/// keeps out the windows it opens later.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub excluded_apps: BTreeSet<i32>,
    pub excepted_windows: BTreeSet<u32>,
}

impl Plan {
    pub fn films(&self, window: &Window) -> bool {
        !self.excluded_apps.contains(&window.owner_pid) || self.excepted_windows.contains(&window.id)
    }
}

impl ContentExclusion {
    pub const NOTIFICATION_CENTER: &'static str = "com.apple.notificationcenterui";
    pub const FINDER: &'static str = "com.apple.finder";

    /// True when the list can go stale while recording, so the stream looks again every second.
    pub fn needs_refresh(&self) -> bool {
        self.hides_notifications || self.hides_desktop_icons
    }

    /// `own_pid` is always excluded.
    pub fn plan(&self, apps: &[App], windows: &[Window], own_pid: i32) -> Plan {
        let mut plan = Plan { excluded_apps: BTreeSet::from([own_pid]), excepted_windows: BTreeSet::new() };
        for app in apps {
            match app.bundle_id.as_str() {
                Self::NOTIFICATION_CENTER if self.hides_notifications => {
                    plan.excluded_apps.insert(app.pid);
                }
                Self::FINDER if self.hides_desktop_icons => {
                    plan.excluded_apps.insert(app.pid);
                    plan.excepted_windows.extend(windows.iter().filter(|w| w.owner_pid == app.pid && w.layer >= 0).map(|w| w.id));
                }
                _ => {}
            }
        }
        plan
    }
}

/// Keeps a running recording's plan current: `observe` answers a new plan only when it changed
/// (Swift `ExclusionTracker`).
#[derive(Clone, Debug)]
pub struct ExclusionTracker {
    pub exclusion: ContentExclusion,
    pub own_pid: i32,
    pub plan: Plan,
}

impl ExclusionTracker {
    pub fn observe(&mut self, apps: &[App], windows: &[Window]) -> Option<Plan> {
        let next = self.exclusion.plan(apps, windows, self.own_pid);
        if next == self.plan {
            return None;
        }
        self.plan = next.clone();
        Some(next)
    }
}
