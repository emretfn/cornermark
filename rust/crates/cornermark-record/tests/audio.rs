//! The Microphone track and System audio track beside the video (Swift harness `AudioTests`,
//! `MicrophoneFormatTests`): synthetic sound and synthetic frames through the real encoders, then
//! decoded and measured. No test listens to a real device or asks for a permission.

use std::path::Path;
use std::sync::{Arc, Mutex};

use cornermark_core::audio_level::{AudioLevel, MicrophoneSilence};
use cornermark_core::geometry::Rect;
use cornermark_platform::audio::{DecodedAudio, read_audio};
use cornermark_platform::media::read_video;
use cornermark_record::audio::{
    AudioChunk, AudioPacing, AudioPattern, AudioSource, AudioUnavailable, ChunkSink, Clicks, ScriptedAudioSource,
};
use cornermark_record::synthetic::{Pacing, SyntheticFrameSource};
use cornermark_record::track::place;
use cornermark_record::writer::RecordingPause;
use cornermark_record::{AudioRecording, Recorder, RecordingOptions, SystemEncoders, TrackKind, mix};

/// How far a decoded track's length may be from the video's. macOS removes the AAC encoder's delay
/// exactly; Media Foundation's reader is not verified here (CI only), so Windows gets one AAC frame.
const LENGTH_TOLERANCE: f64 = if cfg!(windows) { 0.05 } else { 0.001 };
const SYNC_TOLERANCE_MS: f64 = if cfg!(windows) { 25.0 } else { 1.0 };

fn options(fps: u32) -> RecordingOptions {
    RecordingOptions { fps, ..RecordingOptions::default() }
}

fn area() -> Option<Rect> {
    Some(Rect::new(0.0, 540.0, 320.0, 180.0))
}

fn display() -> Rect {
    cornermark_record::synthetic::DISPLAY_FRAME
}

fn scripted(frames: u32, origin: f64, fps: u32) -> SyntheticFrameSource {
    let pacing = Pacing::Scripted { frames, skipping: Default::default(), origin_ns: (origin * 1e9).round() as i64 };
    SyntheticFrameSource::new(display(), 1.0, area(), options(fps), pacing)
}

/// The start of each full-white picture run, in seconds of the video.
fn flash_times(video: &Path) -> Vec<f64> {
    flashes_after(video).into_iter().map(|(at, _)| at).collect()
}

/// Each white frame's time with the time of the frame before it in the file (one frame earlier
/// at 60 fps for the first frame): the click it shows happened between the two.
fn flashes_after(video: &Path) -> Vec<(f64, f64)> {
    let mut times = Vec::new();
    let mut was_white = false;
    let mut previous: Option<f64> = None;
    read_video(video, &mut |t, frame| {
        let (w, h) = (frame.width, frame.height);
        let white = [(0.1, 0.1), (0.5, 0.5), (0.9, 0.9)].iter().all(|(fx, fy)| {
            let [b, g, r, _] = frame.pixel((f64::from(w) * fx) as u32, (f64::from(h) * fy) as u32);
            b > 235 && g > 235 && r > 235
        });
        let at = t as f64 / 1e9;
        if white && !was_white {
            times.push((at, previous.unwrap_or(at - 1.0 / 60.0)));
        }
        was_white = white;
        previous = Some(at);
    })
    .expect("the video decodes");
    times
}

/// Where each click starts: the first sample over 0.3 more than a tenth of a second after the last.
fn click_onsets(samples: &[f32], rate: f64) -> Vec<f64> {
    let mut onsets = Vec::new();
    let mut last = i64::MIN / 2;
    for (i, v) in samples.iter().enumerate() {
        if v.abs() > 0.3 {
            if i as i64 - last > (rate * 0.1) as i64 {
                onsets.push(i as f64 / rate);
            }
            last = i as i64;
        }
    }
    onsets
}

fn nearest(values: &[f64], to: f64) -> Option<f64> {
    values.iter().copied().min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs()))
}

/// Sound minus picture for each flash, in milliseconds.
fn sync_offsets(flashes: &[f64], clicks: &[f64]) -> Vec<f64> {
    flashes.iter().filter_map(|f| nearest(clicks, *f).map(|c| (c - f) * 1000.0)).collect()
}

fn level(audio: &DecodedAudio, channel: usize, from: f64, to: f64) -> AudioLevel {
    let s = &audio.channels[channel];
    let (a, b) = ((from * audio.rate).max(0.0) as usize, ((to * audio.rate) as usize).min(s.len()));
    AudioLevel::measure(&[if b > a { s[a..b].to_vec() } else { Vec::new() }])
}

struct Refusing;

impl AudioSource for Refusing {
    fn start(&mut self, _deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        Err(AudioUnavailable::NotPermitted)
    }
    fn stop(&mut self) {}
}

#[test]
fn placement_follows_the_video_timeline() {
    let (pieces, used) = place(-0.5, 48_000, 48_000.0, &[], 10.0);
    assert_eq!(used, 48_000);
    assert_eq!(pieces.len(), 1, "sound before the first frame lands nowhere");
    assert_eq!((pieces[0].offset, pieces[0].count, pieces[0].video_time), (24_000, 24_000, 0.0));

    let (pieces, _) = place(1.0, 48_000, 48_000.0, &[RecordingPause { from: 1.25, to: 1.75 }], 10.0);
    let got: Vec<_> = pieces.iter().map(|p| (p.offset, p.count, p.video_time)).collect();
    assert_eq!(got, vec![(0, 12_000, 1.0), (36_000, 12_000, 1.25)], "a pause removes its stretch and the rest moves back");

    let (pieces, used) = place(2.0, 4_800, 48_000.0, &[], 2.05);
    assert_eq!(used, 2_400, "sound past the settled end waits for the pictures");
    assert_eq!(pieces.iter().map(|p| p.count).collect::<Vec<_>>(), vec![2_400]);
}

#[test]
fn offline_recording_writes_both_tracks_in_sync_to_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let origin = 1200.0;
    let clicks = Clicks { epoch: origin + 0.5, period: 1.0 };
    let source = scripted(300, origin, 60).with_flash(clicks);
    let system = ScriptedAudioSource::new(AudioPattern::clicks(clicks, 2), AudioPacing::Fixed { origin: origin - 0.2, seconds: 5.4 });
    let mic = ScriptedAudioSource::microphone(Some("scripted.interface"), AudioPacing::Fixed { origin, seconds: 5.0 });
    let video = dir.path().join("offline.mp4");
    let (mic_file, system_file) = (dir.path().join("offline-mic.m4a"), dir.path().join("offline-system.m4a"));
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &video, 0.2)
        .with_microphone(AudioRecording::new(Box::new(mic), &mic_file))
        .with_system_audio(AudioRecording::new(Box::new(system), &system_file));
    recorder.start(Arc::new(|_| {})).unwrap();
    let report = recorder.stop().unwrap();
    let video_seconds = report.video.duration + 1.0 / 60.0;
    let (sys, mic) = (report.track(TrackKind::System).unwrap(), report.track(TrackKind::Microphone).unwrap());
    assert_eq!(report.audio.len(), 2, "the microphone and the system sound are their own tracks");
    assert_eq!((sys.channels, mic.channels), (2, 2));
    assert!(
        (sys.duration() - video_seconds).abs() < 0.001 && (mic.duration() - video_seconds).abs() < 0.001,
        "each track is as long as the video"
    );

    let facts = read_audio(&system_file).unwrap();
    assert!(facts.is_aac, "the file is AAC");
    assert!(
        (facts.duration() - video_seconds).abs() < LENGTH_TOLERANCE,
        "decodes to the video's length: {} vs {video_seconds}",
        facts.duration()
    );
    let flashes = flash_times(&video);
    let offsets = sync_offsets(&flashes, &click_onsets(&facts.channels[0], facts.rate));
    eprintln!("SYNC offline flashes={flashes:?} offsetsMs={offsets:?}");
    assert_eq!(flashes.len(), 5, "five white frames");
    assert!(offsets.iter().all(|o| o.abs() <= SYNC_TOLERANCE_MS), "every click sits within 1 ms of its white frame: {offsets:?}");

    let facts = read_audio(&mic_file).unwrap();
    let (left, right) = (AudioLevel::measure(&[&facts.channels[0]]), AudioLevel::measure(&[&facts.channels[1]]));
    assert!(left.rms > 0.01 && right.peak < 0.001, "without mono a voice on the first input stays on the left: {left:?} {right:?}");
}

#[test]
fn mono_silence_and_a_refused_microphone() {
    let dir = tempfile::tempdir().unwrap();
    let mono = ScriptedAudioSource::microphone(Some("scripted.interface"), AudioPacing::Fixed { origin: 48.0, seconds: 3.0 });
    let muted = ScriptedAudioSource::new(AudioPattern::silence(1), AudioPacing::Fixed { origin: 48.0, seconds: 3.0 });
    let (mic_file, muted_file) = (dir.path().join("mono-mic.m4a"), dir.path().join("muted.m4a"));
    let mut recorder = Recorder::new(Box::new(scripted(90, 48.0, 30)), Arc::new(SystemEncoders), &dir.path().join("mono.mp4"), 0.2)
        .with_microphone(AudioRecording::new(Box::new(mono), &mic_file).mono(true))
        .with_system_audio(AudioRecording::new(Box::new(muted), &muted_file));
    recorder.start(Arc::new(|_| {})).unwrap();
    let report = recorder.stop().unwrap();
    assert_eq!(report.audio.len(), 2, "both tracks are reported");
    let mic = read_audio(&mic_file).unwrap();
    assert_eq!(mic.channels.len(), 1);
    assert!(AudioLevel::measure(&mic.channels).rms > 0.01, "mono mixes the interface's two inputs into one channel with the voice in it");
    let silent = read_audio(&muted_file).unwrap();
    assert!(AudioLevel::measure(&silent.channels).peak < MicrophoneSilence::THRESHOLD, "a muted source gives silence");
    assert!((silent.duration() - 3.0).abs() < 0.03 + LENGTH_TOLERANCE, "of the full length: {}", silent.duration());

    let refused_file = dir.path().join("refused-mic.m4a");
    let mut failing = Recorder::new(Box::new(scripted(30, 0.0, 30)), Arc::new(SystemEncoders), &dir.path().join("refused.mp4"), 0.2)
        .with_microphone(AudioRecording::new(Box::new(Refusing), &refused_file));
    failing.start(Arc::new(|_| {})).unwrap();
    let refused = failing.stop().unwrap();
    assert_eq!(failing.audio_failures().get(&TrackKind::Microphone), Some(&AudioUnavailable::NotPermitted));
    assert!(refused.audio.is_empty() && refused.video.frames_written == 30, "the video still records");
    assert!(!refused_file.exists(), "and no sound file is written");
}

#[test]
fn live_clock_with_a_pause_keeps_the_sound_on_the_video_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let start = cornermark_record::audio::clock_now();
    let clicks = Clicks { epoch: start + 0.4, period: 0.5 };
    let source = SyntheticFrameSource::new(display(), 1.0, area(), options(60), Pacing::Realtime).with_flash(clicks);
    let system = ScriptedAudioSource::new(AudioPattern::clicks(clicks, 2), AudioPacing::Realtime);
    let video = dir.path().join("live.mp4");
    let system_file = dir.path().join("live-system.m4a");
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &video, 0.2)
        .with_system_audio(AudioRecording::new(Box::new(system), &system_file));
    recorder.start(Arc::new(|_| {})).unwrap();
    // Each phase ends at a moment of the recording clock, between two clicks, not after a fixed
    // sleep, which a loaded machine overruns: six clicks are filmed, two fall in the pause, six
    // more are filmed. Bounded, so a stuck clock fails rather than hangs.
    let until = |at: f64| {
        let waited = std::time::Instant::now();
        while cornermark_record::audio::clock_now() < at {
            assert!(waited.elapsed() < std::time::Duration::from_secs(20), "the clock reaches {at}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    until(clicks.epoch + 5.5 * clicks.period);
    recorder.pause();
    until(clicks.epoch + 7.5 * clicks.period);
    recorder.resume();
    until(clicks.epoch + 13.5 * clicks.period);
    let report = recorder.stop().unwrap();
    let video_seconds = report.video.duration + 1.0 / 60.0;
    let track = report.audio.first().expect("the system track is written");
    let facts = read_audio(&system_file).unwrap();
    assert_eq!(report.video.pauses.len(), 1);
    assert!(
        (track.duration() - video_seconds).abs() < 0.001,
        "after a pause the sound is as long as the video: {} vs {video_seconds}",
        track.duration()
    );
    let onsets = click_onsets(&facts.channels[0], facts.rate);
    let expected: Vec<f64> = (0..20)
        .filter_map(|n| {
            RecordingPause::video_time(clicks.epoch + f64::from(n) * clicks.period - report.video.first_frame_time, &report.video.pauses)
        })
        .filter(|t| *t > 0.05 && *t < video_seconds - 0.05)
        .collect();
    let residuals: Vec<f64> = expected.iter().filter_map(|e| nearest(&onsets, *e).map(|o| (o - e) * 1000.0)).collect();
    eprintln!("SYNC live residualMs={residuals:?} pauses={:?}", report.video.pauses);
    let tolerance = if cfg!(windows) { 25.0 } else { 0.1 };
    assert!(
        !residuals.is_empty() && residuals.iter().all(|r| r.abs() < tolerance),
        "every click lands where the clock puts it: {residuals:?}"
    );
    let flashes = flashes_after(&video);
    let pause_at = report.video.pauses[0].from;
    let (before, after) = (flashes.iter().filter(|f| f.0 < pause_at).count(), flashes.iter().filter(|f| f.0 >= pause_at).count());
    // At least two each: a loaded machine drops frames in a real-time run.
    assert!(before >= 2 && after >= 2, "clicks flash on both sides of the pause: {before} + {after} in {flashes:?}");
    // A click falls between two frames, so its flash is the next frame: sound may lead the picture
    // by up to the time since the frame before (one frame, longer where a busy machine held the
    // source back), never trail it.
    let slack = if cfg!(windows) { 25.0 } else { 1.0 };
    for (flash, previous) in &flashes {
        let offset = *sync_offsets(&[*flash], &onsets).first().expect("a click near each flash");
        let lead = (flash - previous) * 1000.0;
        assert!(offset <= slack && offset >= -lead - slack, "the click at most {lead:.1} ms before its flash at {flash}: {offset:.1} ms");
    }
}

/// A microphone sending runs of sound at a device's own format: its clock 200 ppm fast, opening
/// `delay` seconds late and pausing `gap` seconds between two formats (Swift `DeviceBufferSource`).
struct DeviceSource {
    formats: Vec<(f64, usize, f64)>,
    origin: f64,
    delay: f64,
    gap: f64,
    signal: Arc<dyn Fn(f64) -> f32 + Send + Sync>,
}

impl AudioSource for DeviceSource {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        const CLOCK_RATE: f64 = 1.0002;
        let mut at = self.origin + self.delay;
        for &(rate, channels, seconds) in &self.formats {
            let frames = (rate / 100.0) as usize;
            for n in 0..(seconds * 100.0) as usize {
                // Device time runs fast, so each buffer's start on the recording clock creeps.
                let first = at + (n * frames) as f64 / rate / CLOCK_RATE;
                let samples: Vec<f32> = (0..frames).map(|i| (self.signal)(first + i as f64 / rate / CLOCK_RATE)).collect();
                deliver(AudioChunk { time: first, rate, channels: vec![samples; channels] });
            }
            at += (seconds + self.gap) / CLOCK_RATE;
        }
        Ok(())
    }
    fn stop(&mut self) {}
}

#[test]
fn a_microphone_at_any_input_format_keeps_its_level_and_timing() {
    let dir = tempfile::tempdir().unwrap();
    let origin = 1200.0;
    let clicks = Clicks { epoch: origin + 0.5, period: 1.0 };
    let amplitude = 0.1f32;
    let voice: Arc<dyn Fn(f64) -> f32 + Send + Sync> =
        Arc::new(move |t| clicks.value(t).unwrap_or(amplitude * (2.0 * std::f64::consts::PI * 180.0 * t).sin() as f32));
    let expected_rms = amplitude / 2f32.sqrt();
    type Case = (&'static str, Vec<(f64, usize, f64)>, f64, f64);
    let cases: Vec<Case> = vec![
        ("16 kHz mono", vec![(16_000.0, 1, 5.2)], 0.0, 0.0),
        ("24 kHz mono, a Bluetooth headset", vec![(24_000.0, 1, 5.2)], 0.0, 0.0),
        ("44.1 kHz mono", vec![(44_100.0, 1, 5.2)], 0.0, 0.0),
        ("48 kHz stereo", vec![(48_000.0, 2, 5.2)], 0.0, 0.0),
        ("48 kHz stereo turning into 24 kHz mono, opened late", vec![(48_000.0, 2, 1.8), (24_000.0, 1, 3.2)], 0.4, 0.2),
    ];
    for (index, (name, formats, delay, gap)) in cases.into_iter().enumerate() {
        let file = dir.path().join(format!("microphone-{index}.m4a"));
        let mic = DeviceSource { formats: formats.clone(), origin, delay, gap, signal: voice.clone() };
        let mut recorder = Recorder::new(Box::new(scripted(300, origin, 60)), Arc::new(SystemEncoders), &dir.path().join("video.mp4"), 0.2)
            .with_microphone(AudioRecording::new(Box::new(mic), &file).mono(true));
        recorder.start(Arc::new(|_| {})).unwrap();
        let report = recorder.stop().unwrap();
        let video_seconds = report.video.duration + 1.0 / 60.0;
        let track = report.track(TrackKind::Microphone).unwrap_or_else(|| panic!("{name}: the track is written"));
        let facts = read_audio(&file).unwrap();
        assert!((track.duration() - video_seconds).abs() < 0.001, "{name}: as long as the video");
        assert!((facts.duration() - video_seconds).abs() < LENGTH_TOLERANCE, "{name}: decodes to the video's length");
        let voiced: Vec<f32> = [1.0, 1.8, 3.0, 4.0].iter().map(|t| level(&facts, 0, *t, t + 0.3).rms).collect();
        eprintln!("FORMAT {name} rms={voiced:?} expected={expected_rms} filled={}", track.filled);
        assert!(
            voiced.iter().all(|v| (v - expected_rms).abs() / expected_rms < 0.1),
            "{name}: the voice keeps its level within 10%: {voiced:?}"
        );
        let peaks: Vec<f32> = [1.0, 1.8, 3.0, 4.0].iter().map(|t| level(&facts, 0, *t, t + 0.3).peak).collect();
        assert!(peaks.iter().all(|p| *p < amplitude * 1.1), "{name}: no click where buffers join: {peaks:?}");
        let onsets = click_onsets(&facts.channels[0], facts.rate);
        let residuals: Vec<f64> = (0..5)
            .map(|n| clicks.epoch + f64::from(n) * clicks.period - report.video.first_frame_time)
            .filter_map(|e| nearest(&onsets, e).map(|o| (o - e) * 1000.0))
            .collect();
        eprintln!("FORMAT {name} clickResidualMs={residuals:?}");
        assert!(residuals.len() == 5 && residuals.iter().all(|r| r.abs() < SYNC_TOLERANCE_MS), "{name}: clicks within 1 ms: {residuals:?}");
        if delay > 0.0 {
            let before = level(&facts, 0, 0.05, delay - 0.05).peak;
            let first_end = delay + formats[0].2;
            let between = level(&facts, 0, first_end + 0.03, first_end + gap - 0.03).peak;
            assert!(before < 0.001 && between < 0.001, "{name}: silence before the device opened and between formats: {before} {between}");
        }
    }
}

#[test]
fn the_finished_video_mixes_both_tracks_into_one() {
    let dir = tempfile::tempdir().unwrap();
    let origin = 10.0;
    let video = dir.path().join("film.mp4");
    let (mic_file, system_file) = (dir.path().join("mic.m4a"), dir.path().join("system.m4a"));
    let mic = ScriptedAudioSource::new(AudioPattern::voice(None, 0.0, false), AudioPacing::Fixed { origin, seconds: 2.0 });
    let tone = AudioPattern::new(2, |t, _, c| if c == 0 { (0.1 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as f32 } else { 0.0 });
    let system = ScriptedAudioSource::new(tone, AudioPacing::Fixed { origin, seconds: 2.0 });
    let mut recorder = Recorder::new(Box::new(scripted(60, origin, 30)), Arc::new(SystemEncoders), &video, 0.2)
        .with_microphone(AudioRecording::new(Box::new(mic), &mic_file).mono(true))
        .with_system_audio(AudioRecording::new(Box::new(system), &system_file));
    recorder.start(Arc::new(|_| {})).unwrap();
    let report = recorder.stop().unwrap();
    let seconds = report.video.duration + 1.0 / 30.0;
    let mixed = dir.path().join("mixed.mp4");
    mix::mux(&video, &[mic_file.clone(), system_file.clone()], seconds, &mixed).unwrap();

    let sound = read_audio(&mixed).unwrap();
    assert!(sound.is_aac && sound.channels.len() == 2 && sound.rate == 48_000.0, "one AAC stereo 48 kHz track");
    assert!((sound.duration() - seconds).abs() < LENGTH_TOLERANCE, "as long as the video: {} vs {seconds}", sound.duration());
    let (mic, sys) = (read_audio(&mic_file).unwrap(), read_audio(&system_file).unwrap());
    // Left holds the voice and the tone; right only the voice (a mono track plays from both sides).
    let left = level(&sound, 0, 0.5, 1.5).rms;
    let right = level(&sound, 1, 0.5, 1.5).rms;
    let voice = level(&mic, 0, 0.5, 1.5).rms;
    let tone = level(&sys, 0, 0.5, 1.5).rms;
    eprintln!("MIX left={left} right={right} voice={voice} tone={tone}");
    assert!((right - voice).abs() / voice < 0.1, "the voice keeps its level on the right");
    let summed = (voice * voice + tone * tone).sqrt();
    assert!((left - summed).abs() / summed < 0.1, "the left carries both tracks at their recorded levels");
    let mut frames = 0;
    let info = read_video(&mixed, &mut |_, _| frames += 1).unwrap();
    assert_eq!((frames, info.width), (60, 320), "the pictures are copied as they are");
}

#[test]
fn realtime_scripted_sound_arrives_as_its_moment_passes() {
    let got = Arc::new(Mutex::new(Vec::<AudioChunk>::new()));
    let sink = got.clone();
    let mut source = ScriptedAudioSource::new(AudioPattern::microphone_tour(), AudioPacing::Realtime);
    let started = cornermark_record::audio::clock_now();
    source.start(Arc::new(move |c| sink.lock().unwrap().push(c))).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    source.stop();
    // A busy machine (CI) oversleeps: the sound matches the time that really passed.
    let ran = cornermark_record::audio::clock_now() - started;
    let chunks = got.lock().unwrap().clone();
    let seconds: f64 = chunks.iter().map(|c| c.frames() as f64 / c.rate).sum();
    assert!(seconds > 0.2 && (seconds - ran).abs() < 0.1, "about the {ran:.3} s that passed of sound: {seconds}");
    assert!((chunks[0].time - started).abs() < 0.05, "stamped on the recording clock");
    let after = chunks.len();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(got.lock().unwrap().len(), after, "nothing arrives after stop");
}
