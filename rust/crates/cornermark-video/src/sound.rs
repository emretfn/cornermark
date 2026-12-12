//! The project's sound, as export writes it and the preview plays it (Swift `AudioMixReader`,
//! `VoiceCleanupRenders`, `PreviewMicrophone`, and the player half of `PlayerFrames`):
//!
//! - [`mix`]: the video's own sound and each recorded track at its Track level, the Microphone
//!   track through Voice cleanup when it is on, cut by the clips, 48 kHz stereo.
//! - [`CleanedTracks`]: the cleaned Microphone tracks of this process, made once per recorded file
//!   and settings, so preview and export never clean the same sound twice. Swift keeps them as
//!   files beside the recording; here they live in memory, and the recorded file is never touched.
//! - [`Preparer`]: makes the preview's mix on a thread of its own, the newest request winning, so
//!   the editor never waits for Voice cleanup; the previous sound plays meanwhile.
//! - [`SoundPlayer`]: plays a mix from the playhead through the platform's audio output, or a
//!   fake sink in tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::SystemTime;

use cornermark_core::project::{RecordingProject, VoiceCleanup};
use cornermark_platform::audio::{self as platform_audio, DecodedAudio};
use cornermark_record::voice::{self, VoiceCleanupReport};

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
    let d = VoiceCleanup::default();
    let mut s = settings.clamped();
    s.is_on = true;
    if !s.low_cut_on {
        s.low_cut_frequency = d.low_cut_frequency;
    }
    if !s.runs_noise_removal() {
        s.noise_removal_on = false;
        s.noise_removal_strength = d.noise_removal_strength;
    }
    if !s.noise_gate_on {
        s.noise_gate_threshold = d.noise_gate_threshold;
    }
    s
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

/// A cleaned Microphone track: the file and the settings it was made for, and what it left out.
type CleanedEntry = (FileKey, VoiceCleanup, Arc<DecodedAudio>, VoiceCleanupReport);

/// Decoded tracks and cleaned Microphone tracks, a few of each, newest first (Swift
/// `VoiceCleanupRenders` + `VoiceCleanupCache`, in memory).
#[derive(Default)]
pub struct CleanedTracks {
    decoded: Mutex<Vec<(FileKey, Arc<DecodedAudio>)>>,
    cleaned: Mutex<Vec<CleanedEntry>>,
}

/// How many decoded and cleaned tracks stay in memory.
const KEPT: usize = 4;

impl CleanedTracks {
    /// The one the editors and exports of this process share.
    pub fn shared() -> &'static CleanedTracks {
        static SHARED: OnceLock<CleanedTracks> = OnceLock::new();
        SHARED.get_or_init(CleanedTracks::default)
    }

    /// Every sample of `path`, decoded once while it stays the same file.
    pub fn decoded(&self, path: &Path) -> Option<Arc<DecodedAudio>> {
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

    /// The cleaned copy of `microphone` for `settings` when it is already made.
    pub fn ready(&self, microphone: &Path, settings: &VoiceCleanup) -> Option<(Arc<DecodedAudio>, VoiceCleanupReport)> {
        let key = FileKey::of(microphone)?;
        let sound = sound_of(settings);
        lock(&self.cleaned).iter().find(|(k, s, _, _)| *k == key && *s == sound).map(|(_, _, d, r)| (d.clone(), *r))
    }

    /// The cleaned copy of `microphone` for `settings`, made first unless it is there. `None`
    /// when the file cannot be read, or once `stop` answers true.
    pub fn cleaned(
        &self,
        microphone: &Path,
        settings: &VoiceCleanup,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Arc<DecodedAudio>, VoiceCleanupReport)> {
        if let Some(hit) = self.ready(microphone, settings) {
            return Some(hit);
        }
        let key = FileKey::of(microphone)?;
        let recorded = self.decoded(microphone)?;
        let sound = sound_of(settings);
        let cleaned = voice::render(&recorded.channels, recorded.rate, &sound, voice::system_noise_removal(), stop)?;
        let track = Arc::new(DecodedAudio { channels: cleaned.channels, ..(*recorded).clone() });
        let mut all = lock(&self.cleaned);
        all.insert(0, (key, sound, track.clone(), cleaned.report));
        all.truncate(KEPT);
        Some((track, cleaned.report))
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
            let (cleaned, r) = tracks.cleaned(&file, &audio.voice_cleanup, stop)?;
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
            && CleanedTracks::shared().ready(&file, &audio.voice_cleanup).is_none()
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
