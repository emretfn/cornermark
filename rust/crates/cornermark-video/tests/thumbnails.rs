//! The clip lane's pictures (Swift `prepare`'s image generator): 24 at even moments of the
//! source, each within half a slot of its moment, at most 240 pixels on a side.

mod support;

use std::sync::atomic::AtomicBool;

use cornermark_core::project::ProjectFile;
use cornermark_platform::media::BgraFrame;
use cornermark_video::thumbnails::{self, COUNT, MAX_SIDE};

#[test]
fn the_pictures_show_the_recording_at_even_moments() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("P.cornermarkvideo");
    let Some(project) = support::project(&folder, 320, 180, 30, 48, &[]) else { return };
    let duration = project.source.duration;
    let pictures = thumbnails::thumbnails(&folder.join(ProjectFile::VIDEO), duration, COUNT, MAX_SIDE, &AtomicBool::new(false));
    assert_eq!(pictures.len(), COUNT);
    let slack = duration / COUNT as f64 / 2.0;
    for (i, p) in pictures.iter().enumerate() {
        assert_eq!((p.width, p.height), (240, 135), "fitted inside 240 × 240, the shape kept");
        let bgra: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0], c[3]]).collect();
        let n = support::number_in(&BgraFrame::packed(p.width, p.height, bgra), (0.0, 0.0, 240.0, 135.0)).expect("a readable frame");
        let t = duration * (i as f64 + 0.5) / COUNT as f64;
        assert!((f64::from(n) / 30.0 - t).abs() <= slack + 1.0 / 30.0 + 1e-9, "picture {i} shows frame {n}, wanted near {t} s");
    }
    let cancelled = thumbnails::thumbnails(&folder.join(ProjectFile::VIDEO), duration, COUNT, MAX_SIDE, &AtomicBool::new(true));
    assert!(cancelled.is_empty());
}

#[test]
fn a_silent_recording_has_no_sound() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("P.cornermarkvideo");
    let Some(project) = support::project(&folder, 64, 36, 30, 3, &[]) else { return };
    assert!(!thumbnails::has_sound(&project, &folder));
}
