//! A synthetic project: a `screen.mp4` whose frame `n` carries `n` as a band of black and white
//! blocks over a plain colour, written by the system's real encoder, and its `project.json`.
#![allow(dead_code)]

use std::path::Path;

use cornermark_core::clip_timeline::Clip;
use cornermark_core::project::{ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject};
use cornermark_platform::media::{BgraFrame, Mp4Writer, Pixels, VideoSettings};

pub const BITS: u32 = 10;
/// The source's plain colour, BGRA.
pub const COLOUR: [u8; 4] = [40, 160, 220, 255];

/// Frame `n` of a `w` × `h` source: the colour, and in the middle third of the rows `BITS`
/// blocks, white for a 1.
pub fn frame(w: u32, h: u32, n: u32) -> BgraFrame {
    let mut data = vec![0u8; (w * h * 4) as usize];
    for px in data.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&COLOUR);
    }
    for y in h / 3..h * 2 / 3 {
        for bit in 0..BITS {
            let on = (n >> (BITS - 1 - bit)) & 1 == 1;
            let v = if on { 255 } else { 0 };
            for x in w * bit / BITS..w * (bit + 1) / BITS {
                let i = ((y * w + x) * 4) as usize;
                data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
    }
    BgraFrame::packed(w, h, data)
}

/// Reads the number back from the part of `frame` (x, y, w, h in its pixels) the source fills.
pub fn number_in(frame: &BgraFrame, area: (f64, f64, f64, f64)) -> Option<u32> {
    let (x0, y0, w, h) = area;
    let y = (y0 + h / 2.0) as u32;
    let mut n = 0;
    for bit in 0..BITS {
        let x = (x0 + w * (2 * bit + 1) as f64 / (2 * BITS) as f64) as u32;
        let [b, g, r, _] = frame.pixel(x, y);
        let level = (u32::from(b) + u32::from(g) + u32::from(r)) / 3;
        let on = match level {
            0..=60 => false,
            196..=255 => true,
            _ => return None,
        };
        n = (n << 1) | u32::from(on);
    }
    Some(n)
}

/// Writes a project of `frames` frames at `fps`, `w` × `h` pixels (as many points), into
/// `folder`. `None` where the system has no H.264 encoder.
pub fn project(folder: &Path, w: u32, h: u32, fps: u32, frames: u32, clips: &[(f64, f64)]) -> Option<RecordingProject> {
    std::fs::create_dir_all(folder).unwrap();
    let settings = VideoSettings { width: w, height: h, fps, bit_rate: 4_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(&folder.join(ProjectFile::VIDEO), &settings) {
        Ok(w) => w,
        Err(cornermark_platform::media::MediaError::Unsupported) => {
            eprintln!("SKIPPED: no system H.264 encoder here");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    let step = 1_000_000_000 / i64::from(fps);
    for n in 0..frames {
        while !writer.is_ready() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        writer.append(&Pixels::Bgra(frame(w, h, n)), i64::from(n) * step).unwrap();
    }
    writer.finish(i64::from(frames) * step).unwrap();
    let duration = f64::from(frames) / f64::from(fps);
    let source = ProjectSource {
        pixel_width: i64::from(w),
        pixel_height: i64::from(h),
        point_width: f64::from(w),
        point_height: f64::from(h),
        fps: i64::from(fps),
        duration,
        ..ProjectSource::default()
    };
    let clips = if clips.is_empty() {
        vec![Clip { start: 0.0, end: duration }]
    } else {
        clips.iter().map(|&(start, end)| Clip { start, end }).collect()
    };
    let edits = ProjectEdits { clips, ..ProjectEdits::default() };
    let project = RecordingProject::new(source, ProjectEvents::default(), edits);
    ProjectFile::write(&project, folder).unwrap();
    Some(project)
}
