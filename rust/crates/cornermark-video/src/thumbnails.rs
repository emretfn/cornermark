//! Small pictures of the recording for the timeline's clip lane (Swift
//! `VideoEditorWindowController.prepare`: `AVAssetImageGenerator`, 24 pictures at even source
//! times, at most 240 points on a side, each within half a slot of its moment), and whether the
//! recording has any sound (Swift `SourceFrames.hasAudio`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use cornermark_core::project::RecordingProject;
use cornermark_platform::media::{self, BgraFrame};

/// How many pictures the clip lane gets.
pub const COUNT: usize = 24;
/// The largest side of a picture, in pixels.
pub const MAX_SIDE: u32 = 240;

/// A picture in straight RGBA, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// `count` pictures of `video` at `duration × (i + ½) / count`, each the first decoded picture
/// within half a slot before its moment or after it. A picture that cannot be read is left out
/// (Swift appends only the ones the generator made); `cancel` stops between pictures.
pub fn thumbnails(video: &Path, duration: f64, count: usize, max_side: u32, cancel: &AtomicBool) -> Vec<Thumbnail> {
    let mut out = Vec::new();
    if duration <= 0.0 || count == 0 {
        return out;
    }
    let slack = duration / count as f64 / 2.0;
    for i in 0..count {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let t = duration * (i as f64 + 0.5) / count as f64;
        let from = ((t - slack).max(0.0) * 1e9) as i64;
        let mut picked: Option<BgraFrame> = None;
        let _ = media::read_video_from(video, from, &mut |at, frame| {
            picked = Some(frame.clone());
            at < from
        });
        if let Some(frame) = picked {
            out.push(shrink(&frame, max_side));
        }
    }
    out
}

/// `frame` fitted inside `max_side` × `max_side` (never enlarged), each pixel the mean of the box
/// of source pixels it covers, in RGBA.
pub fn shrink(frame: &BgraFrame, max_side: u32) -> Thumbnail {
    let (sw, sh) = (frame.width.max(1), frame.height.max(1));
    let k = (max_side as f64 / sw as f64).min(max_side as f64 / sh as f64).min(1.0);
    let (w, h) = (((sw as f64 * k).round() as u32).max(1), ((sh as f64 * k).round() as u32).max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let (y0, y1) = (y * sh / h, ((y + 1) * sh / h).max(y * sh / h + 1).min(sh));
        for x in 0..w {
            let (x0, x1) = (x * sw / w, ((x + 1) * sw / w).max(x * sw / w + 1).min(sw));
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                let row = yy as usize * frame.stride;
                for xx in x0..x1 {
                    let p = row + xx as usize * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(frame.data.get(p + c).copied().unwrap_or(0));
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1);
            let o = ((y * w + x) * 4) as usize;
            rgba[o] = (sum[2] / n) as u8;
            rgba[o + 1] = (sum[1] / n) as u8;
            rgba[o + 2] = (sum[0] / n) as u8;
            rgba[o + 3] = (sum[3] / n) as u8;
        }
    }
    Thumbnail { width: w, height: h, rgba }
}

/// Whether playing the project makes any sound: a recorded Microphone or System audio track, or
/// a sound track in the video file itself (Swift reads the player's audio tracks).
pub fn has_sound(project: &RecordingProject, folder: &Path) -> bool {
    let tracks = [&project.source.microphone, &project.source.system_audio];
    if tracks.iter().any(|t| t.as_ref().is_some_and(|name| folder.join(name).is_file())) {
        return true;
    }
    cornermark_platform::audio::read_audio(&folder.join(&project.source.video)).is_ok_and(|a| !a.channels.is_empty() && a.frames() > 0)
}
