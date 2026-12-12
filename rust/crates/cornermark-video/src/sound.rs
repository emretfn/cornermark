//! The project's sound, as export writes it and the preview plays it (Swift `AudioMixReader`,
//! `VoiceCleanupRenders`, `PreviewMicrophone`, and the player half of `PlayerFrames`):
//!
//! - [`mix`]: the video's own sound and each recorded track at its Track level, the Microphone
//!   track through Voice cleanup when it is on, cut by the clips, 48 kHz stereo.
//! - [`CleanedTracks`]: the cleaned Microphone tracks, made once per recorded file and settings on
//!   a thread of their own, so preview and export never clean the same sound twice. They are kept
//!   beside the recording as the Swift app keeps them ([`crate::voice_cache`]), and decoded in
//!   memory; the recorded file is never touched.
//! - [`Preparer`]: makes the preview's mix on a thread of its own, the newest request winning, so
//!   the editor never waits for Voice cleanup; the previous sound plays meanwhile.
//! - [`SoundPlayer`]: plays a mix from the playhead through the platform's audio output, or a
//!   fake sink in tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, SystemTime};

use cornermark_core::project::{RecordingProject, VoiceCleanup};
use cornermark_platform::audio::{self as platform_audio, DecodedAudio};
use cornermark_record::voice::{self, NoiseRemovalUnit, VoiceCleanupReport};

use crate::voice_cache;

/// The mix's rate; it is always stereo.
pub const RATE: f64 = cornermark_record::mix::RATE;

/// A project's sound, ready to encode or play.
#[derive(Clone, Debug, PartialEq)]
pub struct Mixed {
    /// Interleaved left/right at [`RATE`]; `None` when nothing in the project has sound.
    pub stereo: Option<Vec<f32>>,
    /// What Voice cleanup had to leave out.
    pub report: VoiceCleanupReport,
}

/// The settings as far as the sound goes (Swift `VoiceCleanupCache.sound(of:)`): the master
/// switch and the values of steps that are off do not change it.
pub fn sound_of(settings: &VoiceCleanup) -> VoiceCleanup {
    voice_cache::sound_of(settings)
}

/// A recorded file as it is now: a changed file is a different one.
#[derive(Clone, Debug, PartialEq)]
struct FileKey {
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
}

impl FileKey {
    fn of(path: &Path) -> Option<FileKey> {
        let meta = std::fs::metadata(path).ok()?;
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Some(FileKey { path, bytes: meta.len(), modified: meta.modified().ok() })
    }
}

/// A cleaned Microphone track and what its render had to leave out.
pub type Hit = (Arc<DecodedAudio>, VoiceCleanupReport);

/// A cleaned Microphone track: the file and the settings it was made for, and what it left out.
type CleanedEntry = (FileKey, VoiceCleanup, Arc<DecodedAudio>, VoiceCleanupReport);

/// One render of one recorded file for one sound (Swift `VoiceCleanupRenders.Job`), on a thread
/// of its own. Callers asking for the same sound wait for it rather than making their own.
struct Job {
    file: FileKey,
    sound: VoiceCleanup,
    /// How many exports wait for it. While one does, a newer request must not stop it.
    keeps: AtomicUsize,
    /// A newer request for other settings, or Voice cleanup turned off, stopped it.
    cancelled: AtomicBool,
    /// `Some` once it ended: the cleaned track, or `None` when it stopped or could not read the file.
    result: Mutex<Option<Option<Hit>>>,
    done: Condvar,
}

impl Job {
    fn finish(&self, result: Option<Hit>) {
        *lock(&self.result) = Some(result);
        self.done.notify_all();
    }

    fn wait_done(&self) {
        let mut result = lock(&self.result);
        while result.is_none() {
            result = self.done.wait(result).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// The cleaned Microphone tracks: made once per recorded file and settings, written beside the
/// recording as the Swift app writes them ([`voice_cache`]), and kept decoded in memory, a few
/// at a time, so preview and export never clean the same sound twice (Swift
/// `VoiceCleanupRenders` + `VoiceCleanupCache`).
#[derive(Clone)]
pub struct CleanedTracks(Arc<Tracks>);

struct Tracks {
    noise_removal: Option<&'static NoiseRemovalUnit>,
    decoded: Mutex<Vec<(FileKey, Arc<DecodedAudio>)>>,
    cleaned: Mutex<Vec<CleanedEntry>>,
    /// Each recorded file's newest render, which a request for the same sound joins.
    jobs: Mutex<HashMap<PathBuf, Arc<Job>>>,
}

/// How many decoded and cleaned tracks stay in memory.
const KEPT: usize = 4;

impl Default for CleanedTracks {
    /// Cleaning with the system's Noise removal where there is one.
    fn default() -> CleanedTracks {
        CleanedTracks::with_noise_removal(voice::system_noise_removal())
    }
}

impl CleanedTracks {
    /// The one the editors and exports of this process share.
    pub fn shared() -> &'static CleanedTracks {
        static SHARED: OnceLock<CleanedTracks> = OnceLock::new();
        SHARED.get_or_init(CleanedTracks::default)
    }

    /// Cleaning with `noise_removal` as the Noise removal unit (`None`: a system without one).
    pub fn with_noise_removal(noise_removal: Option<&'static NoiseRemovalUnit>) -> CleanedTracks {
        CleanedTracks(Arc::new(Tracks { noise_removal, decoded: Mutex::default(), cleaned: Mutex::default(), jobs: Mutex::default() }))
    }

    /// Every sample of `path`, decoded once while it stays the same file.
    pub fn decoded(&self, path: &Path) -> Option<Arc<DecodedAudio>> {
        self.0.decoded(path)
    }

    /// Whether the cleaned copy of `microphone` for `settings` is made, in memory or beside the
    /// recording, so it plays without cleaning. Cheap: reads no sound.
    pub fn is_ready(&self, microphone: &Path, settings: &VoiceCleanup) -> bool {
        self.0.in_memory(microphone, settings).is_some()
            || voice_cache::ready(microphone, settings, self.0.noise_removal.is_some()).is_some()
    }

    /// The cleaned copy of `microphone` for `settings` when it is already made, read from beside
    /// the recording if it is not in memory.
    pub fn ready(&self, microphone: &Path, settings: &VoiceCleanup) -> Option<Hit> {
        self.0.in_memory(microphone, settings).or_else(|| self.0.from_disk(microphone, &sound_of(settings)))
    }

    /// The cleaned copy of `microphone` for `settings`, made first unless it is there, joining a
    /// render for the same settings under way. `None` when the file cannot be read, or once
    /// `stop` answers true.
    pub fn cleaned(&self, microphone: &Path, settings: &VoiceCleanup, stop: &dyn Fn() -> bool) -> Option<Hit> {
        self.wait(microphone, settings, stop, false)
    }

    /// [`cleaned`](Self::cleaned) for an export: no later request for other settings stops the
    /// render it waits for (Swift `keep`).
    pub fn cleaned_for_export(&self, microphone: &Path, settings: &VoiceCleanup, stop: &dyn Fn() -> bool) -> Option<Hit> {
        self.wait(microphone, settings, stop, true)
    }

    /// Starts cleaning `microphone` for `settings` in the background unless its copy is made, such
    /// as when a recording ends, so the editor opening it next often finds the sound ready (Swift
    /// `prepareVoiceCleanup`). The editor and an export join it; nothing waits for it here.
    pub fn prepare(&self, microphone: &Path, settings: &VoiceCleanup) {
        if !self.is_ready(microphone, settings) {
            self.request(microphone, settings, false);
        }
    }

    /// Stops the render under way for `microphone`, such as when Voice cleanup is turned off,
    /// unless an export waits for it.
    pub fn cancel(&self, microphone: &Path) {
        let key = std::fs::canonicalize(microphone).unwrap_or_else(|_| microphone.to_path_buf());
        if let Some(job) = lock(&self.0.jobs).get(&key)
            && job.keeps.load(Ordering::SeqCst) == 0
        {
            job.cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn wait(&self, microphone: &Path, settings: &VoiceCleanup, stop: &dyn Fn() -> bool, keep: bool) -> Option<Hit> {
        // A render a newer request stopped is asked for again, a few times at most.
        for _ in 0..4 {
            if let Some(hit) = self.ready(microphone, settings) {
                return Some(hit);
            }
            let job = self.request(microphone, settings, keep)?;
            let mut result = lock(&job.result);
            loop {
                if let Some(r) = result.as_ref() {
                    if let Some(hit) = r {
                        return Some(hit.clone());
                    }
                    break;
                }
                if stop() {
                    if keep {
                        job.keeps.fetch_sub(1, Ordering::SeqCst);
                    }
                    return None;
                }
                result = job.done.wait_timeout(result, Duration::from_millis(20)).unwrap_or_else(|e| e.into_inner()).0;
            }
            drop(result);
            if keep {
                job.keeps.fetch_sub(1, Ordering::SeqCst);
            }
            if !job.cancelled.load(Ordering::SeqCst) || stop() {
                return None;
            }
        }
        None
    }

    /// The render of `microphone` for `settings`: the one under way when it makes the same sound,
    /// else a new one, which starts once the one before it ended; that one is stopped unless an
    /// export waits for it.
    fn request(&self, microphone: &Path, settings: &VoiceCleanup, keep: bool) -> Option<Arc<Job>> {
        let file = FileKey::of(microphone)?;
        let sound = sound_of(settings);
        let mut jobs = lock(&self.0.jobs);
        let previous = jobs.get(&file.path).cloned();
        if let Some(job) = &previous
            && job.sound == sound
            && job.file == file
            && !job.cancelled.load(Ordering::SeqCst)
            && lock(&job.result).is_none()
        {
            if keep {
                job.keeps.fetch_add(1, Ordering::SeqCst);
            }
            return Some(job.clone());
        }
        if let Some(job) = &previous
            && job.keeps.load(Ordering::SeqCst) == 0
        {
            job.cancelled.store(true, Ordering::SeqCst);
        }
        let job = Arc::new(Job {
            file: file.clone(),
            sound,
            keeps: AtomicUsize::new(usize::from(keep)),
            cancelled: AtomicBool::new(false),
            result: Mutex::new(None),
            done: Condvar::new(),
        });
        jobs.insert(file.path.clone(), job.clone());
        drop(jobs);
        let (tracks, worker, microphone) = (self.0.clone(), job.clone(), microphone.to_path_buf());
        let spawned = std::thread::Builder::new().name("video.voice-cleanup".into()).spawn(move || {
            // One render per file at a time: a stopped one ends at its next chunk.
            if let Some(previous) = previous {
                previous.wait_done();
            }
            let stopped = || worker.cancelled.load(Ordering::SeqCst);
            let result = if stopped() { None } else { tracks.make(&microphone, &worker.sound, &stopped) };
            worker.finish(result);
            let mut jobs = lock(&tracks.jobs);
            if jobs.get(&worker.file.path).is_some_and(|j| Arc::ptr_eq(j, &worker)) {
                jobs.remove(&worker.file.path);
            }
        });
        if spawned.is_err() {
            job.finish(None);
        }
        Some(job)
    }
}

impl Tracks {
    fn decoded(&self, path: &Path) -> Option<Arc<DecodedAudio>> {
        let key = FileKey::of(path)?;
        if let Some(hit) = lock(&self.decoded).iter().find(|(k, _)| *k == key).map(|(_, d)| d.clone()) {
            return Some(hit);
        }
        let decoded = Arc::new(platform_audio::read_audio(path).ok()?);
        let mut all = lock(&self.decoded);
        all.retain(|(k, _)| k.path != key.path);
        all.insert(0, (key, decoded.clone()));
        all.truncate(KEPT);
        Some(decoded)
    }

    fn in_memory(&self, microphone: &Path, settings: &VoiceCleanup) -> Option<Hit> {
        let key = FileKey::of(microphone)?;
        let sound = sound_of(settings);
        lock(&self.cleaned).iter().find(|(k, s, _, _)| *k == key && *s == sound).map(|(_, _, d, r)| (d.clone(), *r))
    }

    fn remember(&self, microphone: &Path, sound: VoiceCleanup, hit: &Hit) {
        if let Some(key) = FileKey::of(microphone) {
            let mut all = lock(&self.cleaned);
            all.retain(|(k, s, _, _)| !(*k == key && *s == sound));
            all.insert(0, (key, sound, hit.0.clone(), hit.1));
            all.truncate(KEPT);
        }
    }

    /// The copy beside the recording that plays for `sound`, decoded (Swift `VoiceCleanupCache.ready`).
    fn from_disk(&self, microphone: &Path, sound: &VoiceCleanup) -> Option<Hit> {
        let ready = voice_cache::ready(microphone, sound, self.noise_removal.is_some())?;
        let track = platform_audio::read_audio(&ready).ok()?;
        let report = VoiceCleanupReport { noise_removal_unavailable: ready != voice_cache::file(microphone, sound) };
        let hit = (Arc::new(track), report);
        self.remember(microphone, *sound, &hit);
        Some(hit)
    }

    /// The cleaned copy of `microphone` for `sound` (Swift `VoiceCleanupCache.prepare`): the one
    /// beside the recording when it is there, else cleaned now and written there under its
    /// settings' name, the copies made for other settings removed, so the project keeps one.
    fn make(&self, microphone: &Path, sound: &VoiceCleanup, stop: &dyn Fn() -> bool) -> Option<Hit> {
        if let Some(hit) = self.from_disk(microphone, sound) {
            return Some(hit);
        }
        let recorded = self.decoded(microphone)?;
        let cleaned = voice::render(&recorded.channels, recorded.rate, sound, self.noise_removal, stop)?;
        let candidates = voice_cache::candidates(microphone, sound);
        // Sound that skipped Noise removal is what the settings without it make, so it takes their
        // name: these settings are cleaned again, with Noise removal, once it runs.
        let made = if cleaned.report.noise_removal_unavailable { candidates.last() } else { candidates.first() }.cloned();
        let written = made.filter(|made| {
            let partial = voice_cache::partial(microphone);
            let moved = voice_cache::write(&partial, &cleaned.channels, recorded.rate).is_ok()
                && (made.exists() || std::fs::rename(&partial, made).is_ok());
            let _ = std::fs::remove_file(&partial);
            moved
        });
        // What plays is what the file holds, as Swift plays the file; the samples in memory only
        // where the copy could not be written.
        let track = written
            .as_ref()
            .and_then(|w| platform_audio::read_audio(w).ok())
            .unwrap_or_else(|| DecodedAudio { channels: cleaned.channels, ..(*recorded).clone() });
        if let Some(made) = &written {
            for stale in voice_cache::stale(microphone, std::slice::from_ref(made), true) {
                let _ = std::fs::remove_file(stale);
            }
        }
        let hit = (Arc::new(track), cleaned.report);
        self.remember(microphone, *sound, &hit);
        Some(hit)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The recording's sound (Swift `AudioMixReader` over `VideoExporter.soundFiles`): the video
/// file's own sound (a video opened from a file has some) and each recorded track at its Track
/// level, a track that is off left out, the Microphone track cleaned first when Voice cleanup is
/// on; cut by the clips and laid back to back, 48 kHz stereo, `seconds` long. `None` once `stop`
/// answers true.
pub fn mix(project: &RecordingProject, folder: &Path, video: &Path, seconds: f64, stop: &dyn Fn() -> bool) -> Option<Mixed> {
    mix_cleaned(project, folder, video, seconds, stop, false)
}

/// [`mix`] for an export: a preview asking for other Voice cleanup settings meanwhile does not
/// stop the cleaning it waits for.
pub fn export_mix(project: &RecordingProject, folder: &Path, video: &Path, seconds: f64, stop: &dyn Fn() -> bool) -> Option<Mixed> {
    mix_cleaned(project, folder, video, seconds, stop, true)
}

fn mix_cleaned(
    project: &RecordingProject,
    folder: &Path,
    video: &Path,
    seconds: f64,
    stop: &dyn Fn() -> bool,
    export: bool,
) -> Option<Mixed> {
    let tracks = CleanedTracks::shared();
    let audio = &project.edits.audio;
    let mut report = VoiceCleanupReport::default();
    let mut sources: Vec<(Arc<DecodedAudio>, f64)> = Vec::new();
    if let Some(own) = tracks.decoded(video) {
        sources.push((own, 1.0));
    }
    if let Some(m) = &project.source.microphone {
        let file = folder.join(m);
        let gain = audio.microphone.gain();
        if gain > 0.0 && audio.voice_cleanup.is_on && file.exists() {
            let (cleaned, r) = if export {
                tracks.cleaned_for_export(&file, &audio.voice_cleanup, stop)?
            } else {
                tracks.cleaned(&file, &audio.voice_cleanup, stop)?
            };
            report = r;
            sources.push((cleaned, gain));
        } else if let Some(d) = tracks.decoded(&file) {
            sources.push((d, gain));
        }
    }
    if let Some(s) = &project.source.system_audio
        && let Some(d) = tracks.decoded(&folder.join(s))
    {
        sources.push((d, audio.system_audio.gain()));
    }
    let frames = (seconds * RATE).round().max(0.0) as usize;
    let mut out = vec![0.0f32; frames * 2];
    let mut any = false;
    let clips = project.timeline().clips;
    for (track, gain) in sources {
        if stop() {
            return None;
        }
        if track.channels.is_empty() || track.frames() == 0 {
            continue;
        }
        any = true;
        if gain <= 0.0 {
            continue;
        }
        let length = track.frames() as f64 / track.rate;
        let whole = cornermark_record::mix::mix(std::slice::from_ref(&*track), length);
        let mut at = 0usize;
        for clip in &clips {
            let (a, b) = ((clip.start * RATE).round() as usize, (clip.end * RATE).round() as usize);
            for i in a..b {
                if at >= frames {
                    break;
                }
                if let Some(s) = whole.get(2 * i..2 * i + 2) {
                    out[2 * at] += s[0] * gain as f32;
                    out[2 * at + 1] += s[1] * gain as f32;
                }
                at += 1;
            }
        }
    }
    Some(Mixed { stereo: any.then_some(out), report })
}

/// Starts cleaning the Microphone track of the project just recorded into `folder`, when it has
/// one and Voice cleanup is on, so the editor opening it next often finds the cleaned sound
/// ready (Swift `VideoEditorWindowController.prepareVoiceCleanup`). The editor's preview and an
/// export join this render while it runs; when no editor opens, it runs to its end and its copy
/// stays beside the recording, like the one an editor leaves.
pub fn prepare_voice_cleanup(project: &RecordingProject, folder: &Path) {
    let cleanup = &project.edits.audio.voice_cleanup;
    if let Some(m) = &project.source.microphone
        && cleanup.is_on
    {
        let file = folder.join(m);
        if file.exists() {
            CleanedTracks::shared().prepare(&file, cleanup);
        }
    }
}

/// What the preview's sound depends on: the clips and the audio edits.
fn sound_key(project: &RecordingProject) -> (Vec<cornermark_core::clip_timeline::Clip>, cornermark_core::project::AudioEdits) {
    let mut audio = project.edits.audio;
    if !audio.voice_cleanup.is_on {
        audio.voice_cleanup = VoiceCleanup::default();
    } else {
        audio.voice_cleanup = sound_of(&audio.voice_cleanup);
    }
    (project.timeline().clips, audio)
}

/// A mix the preparer finished: the request it answers and the sound.
pub type OnMixed = Arc<dyn Fn(u64, Mixed) + Send + Sync>;

/// Makes the preview's mix on a thread of its own (Swift `PreviewMicrophone.update`). A newer
/// request supersedes the one under way, which stops at its next chunk.
pub struct Preparer {
    requests: mpsc::Sender<(u64, RecordingProject)>,
    newest: Arc<AtomicU64>,
    last: Option<(Vec<cornermark_core::clip_timeline::Clip>, cornermark_core::project::AudioEdits)>,
    folder: PathBuf,
}

impl Preparer {
    pub fn new(folder: PathBuf, video: PathBuf, on_mixed: OnMixed) -> Preparer {
        let (tx, rx) = mpsc::channel::<(u64, RecordingProject)>();
        let newest = Arc::new(AtomicU64::new(0));
        let (seen, worker_folder) = (newest.clone(), folder.clone());
        std::thread::Builder::new()
            .name("video.sound".into())
            .spawn(move || {
                while let Ok(mut request) = rx.recv() {
                    // Only the newest waiting request is worth making.
                    while let Ok(next) = rx.try_recv() {
                        request = next;
                    }
                    let (id, project) = request;
                    let stop = || seen.load(Ordering::Relaxed) != id;
                    if let Some(mixed) = mix(&project, &worker_folder, &video, project.output_duration(), &stop)
                        && !stop()
                    {
                        on_mixed(id, mixed);
                    }
                }
            })
            .expect("a sound thread");
        Preparer { requests: tx, newest, last: None, folder }
    }

    /// Asks for `project`'s mix unless its sound did not change. Answers the request's id, or
    /// `None` when nothing new was asked for.
    pub fn update(&mut self, project: &RecordingProject) -> Option<u64> {
        let key = sound_key(project);
        if self.last.as_ref() == Some(&key) {
            return None;
        }
        // Voice cleanup turned off: the cleaning under way serves nobody now.
        if !project.edits.audio.voice_cleanup.is_on
            && let Some(m) = &project.source.microphone
        {
            CleanedTracks::shared().cancel(&self.folder.join(m));
        }
        self.last = Some(key);
        let id = self.newest.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.requests.send((id, project.clone()));
        Some(id)
    }

    /// Whether `project`'s Microphone track has to be cleaned before its mix can play (Swift
    /// `isPreparing`): Voice cleanup is on and its cleaned copy is not made yet.
    pub fn needs_cleaning(&self, project: &RecordingProject) -> bool {
        let audio = &project.edits.audio;
        let Some(m) = &project.source.microphone else { return false };
        let file = self.folder.join(m);
        audio.voice_cleanup.is_on
            && audio.microphone.gain() > 0.0
            && file.exists()
            && !CleanedTracks::shared().is_ready(&file, &audio.voice_cleanup)
    }
}

impl Drop for Preparer {
    fn drop(&mut self) {
        // The render under way stops at its next chunk; the thread ends with the channel.
        self.newest.fetch_add(1, Ordering::Relaxed);
    }
}

/// Fills interleaved stereo frames at [`RATE`] on the audio device's thread.
pub type Render = Box<dyn FnMut(&mut [f32]) + Send>;
/// Opens an audio output pulling from a [`Render`]; the box keeps it open until dropped. `None`
/// where there is no output (an inert editor, a test without a fake sink).
pub type OpenOutput = Arc<dyn Fn(Render) -> Option<Box<dyn Send>> + Send + Sync>;

/// The platform's audio output (CoreAudio on macOS, WASAPI on Windows).
pub fn system_output() -> OpenOutput {
    Arc::new(|render| match platform_audio::Output::open(RATE as u32, render) {
        Ok(output) => Some(Box::new(output) as Box<dyn Send>),
        Err(e) => {
            eprintln!("cornermark: video preview sound unavailable: {e}");
            None
        }
    })
}

/// No output: nothing pulls the sound.
pub fn no_output() -> OpenOutput {
    Arc::new(|_| None)
}

struct PlayState {
    sound: Option<Arc<Vec<f32>>>,
    playing: bool,
    /// The next frame to play.
    frame: usize,
    /// The preview's volume, 0 when muted (V2's `Playback::level()`).
    volume: f32,
}

/// Plays a project's mix from the playhead (Swift's `AVPlayer` in `PlayerFrames`). The window
/// tells it to play and pause as the transport does; a new mix takes over at the same place.
pub struct SoundPlayer {
    state: Arc<Mutex<PlayState>>,
    _output: Option<Box<dyn Send>>,
}

impl SoundPlayer {
    pub fn new(open: &OpenOutput) -> SoundPlayer {
        let state = Arc::new(Mutex::new(PlayState { sound: None, playing: false, frame: 0, volume: 1.0 }));
        let pulled = state.clone();
        let output = open(Box::new(move |out: &mut [f32]| render(&pulled, out)));
        SoundPlayer { state, _output: output }
    }

    /// Plays `stereo` from now on, at the same place.
    pub fn set_sound(&self, stereo: Option<Vec<f32>>) {
        lock(&self.state).sound = stereo.map(Arc::new);
    }

    /// Plays from `t` seconds into the finished video.
    pub fn play(&self, t: f64) {
        let mut s = lock(&self.state);
        s.frame = (t.max(0.0) * RATE).round() as usize;
        s.playing = true;
    }

    /// Stops at `t` seconds.
    pub fn pause(&self, t: f64) {
        let mut s = lock(&self.state);
        s.frame = (t.max(0.0) * RATE).round() as usize;
        s.playing = false;
    }

    /// Plays at `level` (0 silent, 1 as mixed): the preview's volume, 0 while muted. Export
    /// never hears it.
    pub fn set_volume(&self, level: f32) {
        lock(&self.state).volume = level.clamp(0.0, 1.0);
    }

    pub fn is_playing(&self) -> bool {
        lock(&self.state).playing
    }

    /// Whether a mix is in, so playing makes sound.
    pub fn has_sound(&self) -> bool {
        lock(&self.state).sound.is_some()
    }

    /// The device's pull, for a fake sink: fills `out` with the next frames.
    pub fn render(&self, out: &mut [f32]) {
        render(&self.state, out)
    }
}

fn render(state: &Mutex<PlayState>, out: &mut [f32]) {
    out.fill(0.0);
    let mut s = lock(state);
    if !s.playing {
        return;
    }
    let frames = out.len() / 2;
    if let Some(sound) = &s.sound {
        let from = (2 * s.frame).min(sound.len());
        let to = (from + 2 * frames).min(sound.len());
        let volume = s.volume;
        for (o, v) in out[..to - from].iter_mut().zip(&sound[from..to]) {
            *o = v * volume;
        }
    }
    s.frame += frames;
}
