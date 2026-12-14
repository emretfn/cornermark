//! Capture history (C8; Swift `CaptureStore`, `HistoryWindowController`, and the history parts of
//! `AppCoordinator`): every capture is listed in the history folder as soon as it is delivered, the
//! History window shows them by day with type filters and reopens any of them, the menu panel's
//! recents read from it, and captures older than the chosen period (30 days by default) are
//! deleted at launch and once a day.
//!
//! The folder is the Swift app's format, byte for byte ([`cornermark_core::capture_store`]), so
//! the history the Swift app left behind can be imported as it is.
//!
//! [`model`] is the windowless logic (filters, day groups, texts); [`window`] is the window.

pub mod model;
pub mod window;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_capture::Bitmap;
use cornermark_core::capture_store::{CaptureFilter, CaptureRecord, CaptureStore, Moment, RecordedVideo, VideoFormat};
use cornermark_core::document::Uuid;
use cornermark_l10n::tr;
use rune::Pixels;

use crate::Shell;
use crate::capture::Capturer;
use crate::capture::output;
use crate::dispatch::{Feature, Outcome};
use crate::hud::{Hud, Huds};
use crate::menu::model::RecentCapture;
use crate::quick_access::QuickAccess;
use crate::settings::{SharedStore, lock};

/// The longest side of a tile's thumbnail in pixels (Swift `HistoryWindowController.thumbnailPixels`).
pub const THUMBNAIL_PIXELS: u32 = 360;
/// How many thumbnails stay decoded (Swift `ThumbnailCache`'s `countLimit`).
pub const THUMBNAIL_LIMIT: usize = 600;
/// How often expired captures are deleted while the app runs.
pub const MAINTENANCE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The history folder: `~/Library/Application Support/<name>/History` on macOS, `%APPDATA%\<name>\History`
/// on Windows (beside `settings.json`). In an isolated instance ([`crate::places`]),
/// `<root>/History` (Swift `AppEnvironment.isolated`).
pub fn location(id: crate::identity::Identity) -> Option<PathBuf> {
    if let Some(root) = crate::places::isolated_root() {
        return Some(root.join("History"));
    }
    crate::settings::location(id).and_then(|settings| settings.parent().map(|dir| dir.join("History")))
}

/// What History's buttons reach outside History, one handler per action (Swift
/// `HistoryActions`). The app connects them at launch; [`HistoryActions::unconnected`] answers
/// [`Outcome::Unavailable`] for each.
/// History's Edit on a picture: the entry and its picture file.
pub type EditPicture = Arc<dyn Fn(&CaptureRecord, &Path) -> Outcome + Send + Sync>;

#[derive(Clone)]
pub struct HistoryActions {
    /// Opens a picture in the editor, its saved edit if it has one (Swift `openEditor`).
    pub edit_picture: EditPicture,
    /// Opens a Record Project in the video editor (Swift `openVideoEditor`).
    pub open_project: crate::quick_access::Action<Path>,
    /// Makes a GIF beside a plain video and lists it (Swift `makeGif`).
    pub make_gif: crate::quick_access::Action<CaptureRecord>,
}

impl HistoryActions {
    /// No part connected (a test connects what it checks).
    pub fn unconnected() -> HistoryActions {
        HistoryActions {
            edit_picture: Arc::new(|_: &CaptureRecord, _: &Path| Outcome::Unavailable(Feature::ImageEditor)),
            open_project: Arc::new(|_: &Path| Outcome::Unavailable(Feature::VideoEditor)),
            make_gif: Arc::new(|_: &CaptureRecord| Outcome::Unavailable(Feature::Recording)),
        }
    }
}

/// A listed recording as a card shows it.
fn delivered(video: &RecordedVideo, kind: cornermark_core::document::CaptureKind) -> output::DeliveredRecording {
    use crate::quick_access::model::RecordingFormat;
    output::DeliveredRecording {
        path: video.path(),
        format: match video.format {
            VideoFormat::Video => RecordingFormat::Video,
            VideoFormat::Project => RecordingFormat::Project,
            VideoFormat::Gif => RecordingFormat::Gif,
        },
        duration: std::time::Duration::from_secs_f64(video.duration.max(0.0)),
        kind,
    }
}

/// Puts PNG bytes on the clipboard.
pub type CopyPng = Arc<dyn Fn(&[u8]) -> bool + Send + Sync>;

/// What history reaches outside the app. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    /// Seconds after 1970, now.
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// The local clock at a moment (seconds after 1970), for the folder names.
    pub local: Arc<dyn Fn(i64) -> [i32; 6] + Send + Sync>,
    /// Puts PNG bytes on the clipboard; false when it refused them.
    pub copy_png: CopyPng,
    /// Puts a file on the clipboard (a recording copies as its file).
    pub copy_file: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
    pub actions: HistoryActions,
}

impl Services {
    /// The system's clock and clipboard. `outputs` is the capture's (a scripted instance's is private).
    pub fn live(outputs: Arc<dyn output::Outputs>, isolated: bool) -> Services {
        let png = outputs.clone();
        Services {
            clock: Arc::new(unix_now),
            local: Arc::new(|t| cornermark_platform::local_time(t).0),
            copy_png: Arc::new(move |bytes| png.copy_png(bytes)),
            copy_file: Arc::new(move |path| {
                isolated || rune::clipboard::clipboard_write_formats(rune::ClipboardOffer::new().files([path.to_path_buf()])).is_ok()
            }),
            actions: HistoryActions::unconnected(),
        }
    }
}

/// Seconds after 1970, now.
pub fn unix_now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// A decoded thumbnail, ready to draw.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    pub pixels: Pixels,
    pub size: (u32, u32),
}

impl Thumbnail {
    fn of(bitmap: &Bitmap) -> Thumbnail {
        Thumbnail { pixels: Pixels::from_shared(bitmap.width(), bitmap.height(), bitmap.shared()), size: (bitmap.width(), bitmap.height()) }
    }
}

#[derive(Default)]
struct ThumbnailState {
    images: HashMap<Uuid, Thumbnail>,
    order: VecDeque<Uuid>,
    pending: HashSet<Uuid>,
    decoded: u64,
}

/// Thumbnails decoded off the UI thread and remembered (Swift `ThumbnailCache`).
#[derive(Clone, Default)]
pub struct Thumbnails(Arc<Mutex<ThumbnailState>>);

impl Thumbnails {
    fn state(&self) -> std::sync::MutexGuard<'_, ThumbnailState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, id: Uuid) -> Option<Thumbnail> {
        self.state().images.get(&id).cloned()
    }

    /// Keeps `bitmap`'s thumbnail for `id`, forgetting the oldest past [`THUMBNAIL_LIMIT`].
    pub fn put(&self, id: Uuid, bitmap: &Bitmap) -> Thumbnail {
        let thumb = Thumbnail::of(&crate::quick_access::model::thumbnail(bitmap, THUMBNAIL_PIXELS));
        let mut state = self.state();
        if state.images.insert(id, thumb.clone()).is_none() {
            state.order.push_back(id);
        }
        while state.order.len() > THUMBNAIL_LIMIT {
            if let Some(old) = state.order.pop_front() {
                state.images.remove(&old);
            }
        }
        thumb
    }

    pub fn invalidate(&self, id: Uuid) {
        let mut state = self.state();
        state.images.remove(&id);
        state.order.retain(|o| *o != id);
    }

    /// Decodes `file`'s thumbnail on a worker thread unless it is known or on its way, then
    /// calls `done` there.
    pub fn load(&self, id: Uuid, file: PathBuf, done: impl FnOnce() + Send + 'static) {
        {
            let mut state = self.state();
            if state.images.contains_key(&id) || !state.pending.insert(id) {
                return;
            }
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let bitmap = std::fs::read(&file).ok().and_then(|bytes| Bitmap::decode_png(&bytes));
            if let Some(bitmap) = &bitmap {
                me.put(id, bitmap);
            }
            {
                let mut state = me.state();
                state.pending.remove(&id);
                state.decoded += 1;
            }
            done();
        });
    }

    /// How many files were decoded (every one on a worker thread).
    pub fn decoded(&self) -> u64 {
        self.state().decoded
    }
}

/// What opening a capture asks of whoever opened it: nothing more, or a file to open with its app.
#[derive(Clone, Debug, PartialEq)]
pub enum Opened {
    Done(Outcome),
    /// A plain video or a GIF plays in the system's player.
    Play(PathBuf),
}

/// The capture history. Cheap to clone; every clone is the same history.
#[derive(Clone)]
pub struct History(Arc<Inner>);

impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "History({})", self.0.store.root().display())
    }
}

struct Inner {
    store: CaptureStore,
    settings: SharedStore,
    services: Services,
    huds: Option<Huds>,
    last_hud: Mutex<Option<Hud>>,
    cards: Option<QuickAccess>,
    thumbnails: Thumbnails,
    /// The open Quick Access card of each record that has one.
    card_of: Mutex<HashMap<Uuid, u64>>,
    listeners: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
}

impl History {
    /// History in `store`. `huds` shows confirmations, `cards` takes Show Overlay.
    pub fn new(store: CaptureStore, settings: SharedStore, services: Services, huds: Option<Huds>, cards: Option<QuickAccess>) -> History {
        History(Arc::new(Inner {
            store,
            settings,
            services,
            huds,
            last_hud: Mutex::default(),
            cards,
            thumbnails: Thumbnails::default(),
            card_of: Mutex::default(),
            listeners: Mutex::default(),
        }))
    }

    pub fn store(&self) -> &CaptureStore {
        &self.0.store
    }

    pub fn thumbnails(&self) -> &Thumbnails {
        &self.0.thumbnails
    }

    /// Seconds after 1970, now.
    pub fn now(&self) -> f64 {
        (self.0.services.clock)()
    }

    /// Calls `f` (on any thread) whenever captures are added or removed.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.0.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::new(f));
    }

    fn changed(&self) {
        let listeners = self.0.listeners.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for f in listeners {
            f();
        }
    }

    pub fn hud(&self, hud: Hud) {
        *self.0.last_hud.lock().unwrap_or_else(|e| e.into_inner()) = Some(hud.clone());
        if let Some(huds) = &self.0.huds {
            huds.show(hud);
        }
    }

    /// The last confirmation history showed.
    pub fn last_hud(&self) -> Option<Hud> {
        self.0.last_hud.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Lists a delivered capture (Swift `handleCaptured`'s `store.add`). Any thread; writes the
    /// PNG on the calling one. `card` is the Quick Access card showing it, if any.
    pub fn add(
        &self,
        image: &Bitmap,
        kind: cornermark_core::document::CaptureKind,
        point_scale: f64,
        card: Option<u64>,
    ) -> Option<CaptureRecord> {
        let now = self.now();
        let at = Moment { since_reference: model::since_reference(now), local: (self.0.services.local)(now.floor() as i64) };
        match self.0.store.add(&output::png(image), (image.width(), image.height()), kind, point_scale, at) {
            Ok(record) => {
                self.0.thumbnails.put(record.id, image);
                if let Some(card) = card {
                    self.0.card_of.lock().unwrap_or_else(|e| e.into_inner()).insert(record.id, card);
                }
                self.changed();
                Some(record)
            }
            Err(e) => {
                crate::log::error(&format!("history write failed: {e}"));
                self.hud(Hud::warning(&tr("Could not store the capture")));
                None
            }
        }
    }

    /// Lists a saved recording as a video, its first frame as the picture (Swift
    /// `recordingFinished`'s `store.addRecording`). The video stays where the recorder saved it.
    /// When it cannot be listed, the HUD names the file, as Swift does. Any thread.
    pub fn add_recording(
        &self,
        poster: &Bitmap,
        recording: &output::DeliveredRecording,
        kind: cornermark_core::document::CaptureKind,
        card: Option<u64>,
    ) -> Option<CaptureRecord> {
        use crate::quick_access::model::RecordingFormat;
        let format = match recording.format {
            RecordingFormat::Video => VideoFormat::Video,
            RecordingFormat::Project => VideoFormat::Project,
            RecordingFormat::Gif => VideoFormat::Gif,
        };
        let video = RecordedVideo::at(&recording.path, format, recording.duration.as_secs_f64());
        let now = self.now();
        let at = Moment { since_reference: model::since_reference(now), local: (self.0.services.local)(now.floor() as i64) };
        match self.0.store.add_recording(video, &output::png(poster), kind, (poster.width(), poster.height()), at) {
            Ok(record) => {
                self.0.thumbnails.put(record.id, poster);
                if let Some(card) = card {
                    self.0.card_of.lock().unwrap_or_else(|e| e.into_inner()).insert(record.id, card);
                }
                crate::log::notice(&format!(
                    "recording listed record={} format={} seconds={:.3}",
                    record.id,
                    format.raw(),
                    recording.duration.as_secs_f64()
                ));
                self.changed();
                Some(record)
            }
            Err(e) => {
                crate::log::error(&format!("history write failed for a recording: {e}"));
                let name = recording.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.hud(Hud::done(&cornermark_l10n::tr_args("Saved {name}", &[("name", name.into())])));
                None
            }
        }
    }

    /// Lists an exported video History keeps (Swift `addOwnedVideo(moving:)`): `file` moves into
    /// the entry's folder. `None` when it could not be listed. Any thread.
    pub fn add_owned_video(
        &self,
        poster: &Bitmap,
        file: &std::path::Path,
        duration: std::time::Duration,
        kind: cornermark_core::document::CaptureKind,
    ) -> Option<CaptureRecord> {
        let now = self.now();
        let at = Moment { since_reference: model::since_reference(now), local: (self.0.services.local)(now.floor() as i64) };
        match self.0.store.add_owned_video(file, duration.as_secs_f64(), &output::png(poster), kind, (poster.width(), poster.height()), at)
        {
            Ok(record) => {
                self.0.thumbnails.put(record.id, poster);
                self.changed();
                Some(record)
            }
            Err(e) => {
                crate::log::error(&format!("video export not listed: {e}"));
                None
            }
        }
    }

    /// Notes the Quick Access card that shows `record`, so reopening it reuses the card.
    pub fn link_card(&self, record: Uuid, card: u64) {
        self.0.card_of.lock().unwrap_or_else(|e| e.into_inner()).insert(record, card);
    }

    /// Newest first.
    pub fn list(&self, filter: &CaptureFilter) -> Vec<CaptureRecord> {
        self.0.store.list(filter)
    }

    pub fn record(&self, id: Uuid) -> Option<CaptureRecord> {
        self.0.store.record(id)
    }

    /// The menu panel's recents: the three newest captures.
    pub fn recent(&self) -> Vec<RecentCapture> {
        let filter = CaptureFilter { limit: Some(crate::menu::model::RECENT_LIMIT as i64), ..CaptureFilter::default() };
        self.list(&filter)
            .into_iter()
            .map(|r| RecentCapture {
                id: r.id,
                created_at: r.created_unix(),
                kind_title: model::kind_title(r.kind),
                is_recording: r.is_recording(),
            })
            .collect()
    }

    /// `id`'s thumbnail; when it is not decoded yet, it is decoded off the UI thread and `ready`
    /// runs once it is.
    pub fn thumbnail(&self, id: Uuid, ready: impl FnOnce() + Send + 'static) -> Option<Thumbnail> {
        if let Some(t) = self.0.thumbnails.get(id) {
            return Some(t);
        }
        if let Some(record) = self.record(id) {
            self.0.thumbnails.load(id, self.0.store.paths(&record).image, ready);
        }
        None
    }

    /// The recording's video, or `None` with a HUD when it is gone (Swift `videoFile`).
    fn video_file(&self, record: &CaptureRecord) -> Option<PathBuf> {
        let video = record.video.as_ref()?;
        let file = video.file();
        if file.exists() {
            Some(file)
        } else {
            self.hud(Hud::warning(&tr("Recording not found. Look for it in the save folder.")));
            None
        }
    }

    /// The picture as it stands (Swift `currentImage`): the saved edit drawn by the editor's
    /// renderer when the capture has one, else the picture as it was captured.
    pub fn image_png(&self, record: &CaptureRecord) -> Option<Vec<u8>> {
        let paths = self.0.store.paths(record);
        if self.0.store.has_project(record) {
            match crate::editor::project::render_saved(&paths.directory) {
                Ok(image) => return Some(image.encode_png(None)),
                Err(e) => crate::log::error(&format!("history: saved edit unreadable, using the original: {e}")),
            }
        }
        std::fs::read(paths.image).ok()
    }

    /// Edit: a picture opens in the editor, a Record Project in the video editor, and a plain
    /// video or GIF plays (Swift `openEditor`).
    pub fn edit(&self, record: &CaptureRecord) -> Opened {
        let Some(video) = &record.video else {
            return Opened::Done((self.0.services.actions.edit_picture)(record, &self.0.store.paths(record).image));
        };
        if video.format == VideoFormat::Project {
            return match self.video_file(record) {
                Some(_) => Opened::Done((self.0.services.actions.open_project)(&video.path())),
                None => Opened::Done(Outcome::Done),
            };
        }
        match self.video_file(record) {
            Some(file) => Opened::Play(file),
            None => Opened::Done(Outcome::Done),
        }
    }

    /// Copy: a picture copies as its pixels, a recording as its file; "Copied" confirms it.
    pub fn copy(&self, record: &CaptureRecord) -> Outcome {
        let copied = if record.is_recording() {
            self.video_file(record).is_some_and(|file| (self.0.services.copy_file)(&file))
        } else {
            self.image_png(record).is_some_and(|png| (self.0.services.copy_png)(&png))
        };
        if copied {
            self.hud(Hud::done(&tr("Copied")));
        }
        Outcome::Done
    }

    /// Show Overlay: the capture's Quick Access card again, replacing one still open for it.
    pub fn restore(&self, record: &CaptureRecord) -> Outcome {
        let Some(cards) = &self.0.cards else { return Outcome::Unavailable(Feature::QuickAccess) };
        let Some(image) = self.image_png(record).and_then(|png| Bitmap::decode_png(&png)) else {
            self.hud(Hud::warning(&tr("Could not open the capture")));
            return Outcome::Done;
        };
        let mut card_of = self.0.card_of.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(open) = card_of.remove(&record.id) {
            cards.close(open);
        }
        // A recording's entry shows a recording's card (Swift `overlay.add(record:image:)`).
        let card = match &record.video {
            Some(video) => cards.add_recording(image, record.point_scale, delivered(video, record.kind)),
            None => cards.add(image, record.point_scale),
        };
        card_of.insert(record.id, card);
        Outcome::Done
    }

    /// Convert to GIF, for a plain video.
    pub fn make_gif(&self, record: &CaptureRecord) -> Outcome {
        if !record.makes_gif() {
            return Outcome::Done;
        }
        (self.0.services.actions.make_gif)(record)
    }

    /// What Reveal in Finder selects: a recording's video (or project folder), else the picture.
    pub fn reveal_target(&self, record: &CaptureRecord) -> Option<PathBuf> {
        match &record.video {
            Some(video) => self.video_file(record).map(|_| video.path()),
            None => Some(self.0.store.paths(record).image),
        }
    }

    /// Deletes a capture: its card closes, its entry and folder go (Swift `deleteRecord`).
    pub fn delete(&self, record: &CaptureRecord) {
        self.forget(record.id);
        if let Err(e) = self.0.store.delete(record.id) {
            crate::log::error(&format!("history delete failed: {e}"));
        }
        self.changed();
    }

    fn forget(&self, id: Uuid) {
        if let Some(card) = self.0.card_of.lock().unwrap_or_else(|e| e.into_inner()).remove(&id)
            && let Some(cards) = &self.0.cards
        {
            cards.close(card);
        }
        self.0.thumbnails.invalidate(id);
    }

    /// Deletes captures older than the retention period in Settings and returns how many went
    /// (Swift `prune`).
    pub fn prune(&self) -> usize {
        let days = lock(&self.0.settings).value().retention_days;
        let age = days as f64 * 24.0 * 60.0 * 60.0;
        let removed = match self.0.store.prune(age, model::since_reference(self.now())) {
            Ok(removed) => removed,
            Err(e) => {
                crate::log::error(&format!("history prune failed: {e}"));
                return 0;
            }
        };
        if removed.is_empty() {
            return 0;
        }
        for r in &removed {
            self.forget(r.id);
        }
        self.changed();
        removed.len()
    }
}

/// Adds history to `app`: each delivered capture is listed (after Quick Access has shown its
/// card), the menu panel's recents and the History window read it. `None` when the folder cannot
/// be made.
pub fn install(
    app: &mut rune::App<Shell>,
    settings: SharedStore,
    capturer: &Capturer,
    cards: Option<QuickAccess>,
    root: PathBuf,
    services: Services,
) -> Option<History> {
    let store = match CaptureStore::open(&root) {
        Ok(store) => store,
        Err(e) => {
            crate::log::error(&format!("history unavailable at {}: {e}", root.display()));
            return None;
        }
    };
    Some(install_store(app, settings, capturer, cards, store, services))
}

/// [`install`] with the store already open (the app opens it first, and quits when it cannot).
pub fn install_store(
    app: &mut rune::App<Shell>,
    settings: SharedStore,
    capturer: &Capturer,
    cards: Option<QuickAccess>,
    store: CaptureStore,
    services: Services,
) -> History {
    let history = History::new(store, settings, services, Some(capturer.huds()), cards.clone());
    // The entry is written before the capture is copied, saved or shown (Swift `handleCaptured`).
    let writer = history.clone();
    capturer.store_with(move |shot| {
        let record = writer.add(&shot.image, shot.kind, shot.point_scale, None)?;
        let folder = writer.store().paths(&record).directory;
        Some(output::StoredCapture { record, folder })
    });
    let listed = history.clone();
    capturer.on_delivered(move |shot, done| {
        if let Some(stored) = &done.stored {
            // The card Quick Access just made for this capture shows the entry.
            let card = done.show_card.then(|| cards.as_ref().and_then(|c| c.card_of(stored.record.id))).flatten();
            if let Some(card) = card {
                listed.link_card(stored.record.id, card);
            }
        } else if let Some(recording) = &done.recording {
            // A saved recording is listed as a video, its first frame as the picture (R2).
            let card =
                done.show_card.then(|| cards.as_ref().and_then(|c| c.cards().into_iter().find(|card| card.image == shot.image))).flatten();
            listed.add_recording(&shot.image, recording, shot.kind, card.map(|c| c.id));
        }
    });
    let shell = app.handle();
    let for_shell = history.clone();
    app.handle().update(move |s, _| {
        s.features.history = Some(for_shell.clone());
        s.history = Some(for_shell);
    });
    // An open menu panel shows a new capture among its recents at once.
    history.on_change(move || shell.update(|s, _| crate::panel::refresh(s.panel_inputs())));
    live::install(app, history.clone());
    history
}

/// Deletes expired captures now and then once a day (Swift `startMaintenance`), off the UI thread.
pub fn start_maintenance(history: &History) {
    let history = history.clone();
    std::thread::spawn(move || {
        loop {
            history.prune();
            std::thread::sleep(MAINTENANCE_INTERVAL);
        }
    });
}

/// The window and the menu panel in the running app.
pub mod live {
    use std::sync::OnceLock;

    use cornermark_core::document::Uuid;
    use rune::{App, AppHandle, WindowHandle};

    use super::window::{self, HistoryWindow};
    use super::{History, Thumbnail};

    static WINDOW: OnceLock<(AppHandle<HistoryWindow>, WindowHandle)> = OnceLock::new();
    static HISTORY: OnceLock<History> = OnceLock::new();

    /// Adds the window to `app`, hidden until opened.
    pub(crate) fn install<S: 'static>(app: &mut App<S>, history: History) {
        let handles = app.window(window::spec(history.clone()));
        let reload = handles.0.clone();
        history.on_change(move || reload.update(|w, _| w.reload()));
        WINDOW.set(handles).ok();
        HISTORY.set(history).ok();
    }

    /// Opens the History window in front, reloaded (Swift `showHistory`). False when the app has
    /// no such window (headless runs).
    pub fn open() -> bool {
        let Some((app, _)) = WINDOW.get() else { return false };
        app.update(|w, _| w.reload());
        app.open();
        true
    }

    /// A recent capture's thumbnail for the menu panel; one still decoding redraws the panel when
    /// it is ready.
    pub fn thumbnail(id: Uuid) -> Option<Thumbnail> {
        HISTORY.get()?.thumbnail(id, crate::panel::redraw)
    }
}
