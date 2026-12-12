//! The editor's preview over a synthetic project: the frame at a paused playhead, frames that
//! follow the clock while playing, and a new look drawn at once.

mod support;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use cornermark_core::project::VideoFill;
use cornermark_video::Gpu;
use cornermark_video::preview::{Preview, PreviewFrame};

fn wait(rx: &mpsc::Receiver<()>, preview: &Preview, until: impl Fn(&PreviewFrame) -> bool) -> PreviewFrame {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no such frame in 10 s");
        let _ = rx.recv_timeout(left);
        if let Some(f) = preview.latest()
            && until(&f)
        {
            return f;
        }
    }
}

fn number(f: &PreviewFrame) -> Option<u32> {
    let bgra: Vec<u8> = f.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let frame = cornermark_platform::media::BgraFrame::packed(f.width, f.height, bgra);
    support::number_in(&frame, (0.0, 0.0, f64::from(f.width), f64::from(f.height)))
}

#[test]
fn a_paused_preview_shows_the_frame_at_the_playhead_and_playing_follows_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    // 2 s at 30 fps; clips keep 0–1 s and 1.5–2 s.
    let Some(project) = support::project(&folder, 320, 180, 30, 60, &[(0.0, 1.0), (1.5, 2.0)]) else { return };
    let (tx, rx) = mpsc::channel();
    let gpu = Gpu::new().expect("a GPU");
    let preview = Preview::new(
        gpu,
        folder.join("screen.mp4"),
        project.clone(),
        None,
        (320, 180),
        std::sync::Arc::new(move || {
            let _ = tx.send(());
        }),
    );
    let first = wait(&rx, &preview, |_| true);
    assert_eq!((first.width, first.height), (320, 180));
    assert_eq!(number(&first), Some(0));
    // 1.2 s into the video is 1.7 s of the recording: source frame 51.
    preview.pause(1.2);
    let f = wait(&rx, &preview, |f| f.time == 1.2);
    assert_eq!(number(&f), Some(51));
    // Back to 0.5 s: frame 15.
    preview.pause(0.5);
    assert_eq!(number(&wait(&rx, &preview, |f| f.time == 0.5)), Some(15));
    // Playing from 0.2 s, frames keep coming with later times, at about the clock's pace.
    let started = Instant::now();
    preview.play(0.2, started);
    let later = wait(&rx, &preview, |f| f.time >= 0.6);
    let elapsed = started.elapsed().as_secs_f64();
    assert!(elapsed >= 0.35, "it waited for the clock: {elapsed}");
    let n = number(&later).unwrap();
    assert!((18..=45).contains(&n), "frame {n} at {}", later.time);
    // A new look is drawn without being asked twice.
    preview.pause(0.0);
    wait(&rx, &preview, |f| f.time == 0.0);
    let mut framed = project.clone();
    framed.edits.background.fill = VideoFill::Gradient(3);
    framed.edits.background.padding = 40.0;
    preview.set_project(&framed, None);
    let f = wait(&rx, &preview, |f| f.rgba[0..3] != first.rgba[0..3]);
    assert_eq!(f.time, 0.0);
}

#[test]
fn the_preview_follows_zooms_and_shows_motion_blur_only_while_paused() {
    use cornermark_core::project::{Zoom, ZoomMode, ZoomPoint};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut project) = support::project(&folder, 320, 180, 30, 60, &[]) else { return };
    project.edits.zooms = vec![Zoom { mode: ZoomMode::Manual, center: ZoomPoint { x: 0.25, y: 0.5 }, ..Zoom::new(0.2, 1.8) }];
    let (tx, rx) = mpsc::channel();
    let notify = std::sync::Arc::new(move || {
        let _ = tx.send(());
    });
    let preview = Preview::new(Gpu::new().expect("a GPU"), folder.join("screen.mp4"), project, None, (320, 180), notify);
    wait(&rx, &preview, |_| true);
    // Paused in the move in: the blurred frame. In the hold: sharp, at 2× on the left half, so
    // x = 200 shows source block 3 (frame 30 = 0b0000011110: black) instead of block 6 (white).
    preview.pause(0.5);
    assert!(wait(&rx, &preview, |f| f.time == 0.5).blurred);
    preview.pause(1.0);
    let held = wait(&rx, &preview, |f| f.time == 1.0);
    assert!(!held.blurred);
    let i = (90 * 320 + 200) * 4;
    assert!(held.rgba[i..i + 3].iter().all(|&c| c < 60), "{:?}", &held.rgba[i..i + 3]);
    // Playing through the move out: every frame sharp.
    preview.play(1.2, Instant::now());
    let playing = wait(&rx, &preview, |f| f.time > 1.3 && f.time < 1.7);
    assert!(!playing.blurred);
}
