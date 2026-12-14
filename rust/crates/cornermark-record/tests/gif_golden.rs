//! The golden seam for GIF output (`fixtures/golden/gif/`): the synthetic videos Swift's
//! `GifConverter` turned into GIFs are written again here with the system's own H.264 encoder,
//! converted by [`cornermark_record::gif::convert`], and compared with what the Swift GIFs held:
//! size, frame count, every delay, the file's structure, which colour each frame shows where, and
//! how much the palette loses. No screen, input or permission is touched.

use std::path::{Path, PathBuf};

use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_record::gif::{self, GifOptions};
use serde_json::Value;

/// The `blocks` pattern's colours (fixture README), RGB.
const COLORS: [(&str, [i32; 3]); 6] = [
    ("red", [230, 40, 40]),
    ("green", [40, 180, 60]),
    ("blue", [40, 80, 220]),
    ("yellow", [240, 200, 40]),
    ("purple", [150, 60, 190]),
    ("white", [240, 240, 240]),
];
const BLACK: (&str, [i32; 3]) = ("black", [16, 16, 16]);
/// How much worse than ImageIO the palette may be, as the mean difference per channel over the
/// gradient's frames (ImageIO loses 9.8). The video here is tagged BT.709 like a recording, so it
/// decodes to a wider spread of colours than Swift's untagged fixture video: on that very video
/// the Rust palette loses 9.6 (measured), here about 12.
const PALETTE_SLACK: f64 = 2.5;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/gif")
}

fn picture(pattern: &str, i: usize, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![255u8; w * h * 4];
    let mut put = |x: usize, y: usize, rgb: [i32; 3]| {
        let o = (y * w + x) * 4;
        out[o] = rgb[2] as u8;
        out[o + 1] = rgb[1] as u8;
        out[o + 2] = rgb[0] as u8;
    };
    if pattern == "blocks" {
        let background = COLORS[i % COLORS.len()].1;
        let q = i % 4;
        let bx = if q == 1 || q == 2 { w / 2 } else { 0 } + w / 8;
        let by = if q >= 2 { h / 2 } else { 0 } + h / 8;
        for y in 0..h {
            for x in 0..w {
                let block = x >= bx && x < bx + w / 4 && y >= by && y < by + h / 4;
                put(x, y, if block { BLACK.1 } else { background });
            }
        }
    } else {
        for y in 0..h {
            for x in 0..w {
                put(x, y, [(x * 255 / (w - 1)) as i32, (y * 255 / (h - 1)) as i32, ((i * 40) % 256) as i32]);
            }
        }
    }
    out
}

fn ns(t600: i64) -> i64 {
    t600 * 1_000_000_000 / 600
}

/// Writes a case's video; false (with a note) where this system has no H.264 encoder.
fn write_video(case: &Value, path: &Path) -> bool {
    let (w, h) = (case["width"].as_u64().unwrap() as u32, case["height"].as_u64().unwrap() as u32);
    let settings =
        VideoSettings { width: w, height: h, fps: 30, bit_rate: u64::from(w * h * 30), real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(path, &settings) {
        Ok(w) => w,
        Err(media::MediaError::Unsupported) => {
            eprintln!("SKIPPED: no system H.264 encoder here");
            return false;
        }
        Err(e) => panic!("{e}"),
    };
    let pattern = case["pattern"].as_str().unwrap();
    for (i, t) in case["times600"].as_array().unwrap().iter().enumerate() {
        while !writer.is_ready() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let frame = BgraFrame::packed(w, h, picture(pattern, i, w as usize, h as usize));
        writer.append(&Pixels::Bgra(frame), ns(t.as_i64().unwrap())).unwrap();
    }
    writer.finish(ns(case["end600"].as_i64().unwrap())).unwrap();
    true
}

fn label(rgba: &[u8]) -> &'static str {
    let d = |c: [i32; 3]| (0..3).map(|i| (c[i] - i32::from(rgba[i])).pow(2)).sum::<i32>();
    COLORS.iter().chain([&BLACK]).min_by_key(|(_, c)| d(*c)).unwrap().0
}

fn cases() -> Vec<Value> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(golden_dir().join("conversions.json")).unwrap())
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn gifs_match_the_swift_converter() {
    let dir = tempfile::tempdir().unwrap();
    for case in cases() {
        let name = case["name"].as_str().unwrap();
        let video = dir.path().join(format!("{name}.mp4"));
        if !write_video(&case, &video) {
            return;
        }
        let o = &case["options"];
        let options = GifOptions::new(o["fps"].as_i64().unwrap(), o["maxPixel"].as_i64().unwrap());
        let out = dir.path().join(format!("{name}.gif"));
        let report = gif::convert(&video, &out, &options, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = &case["report"];
        assert_eq!((report.width, report.height), (r["width"].as_u64().unwrap() as u32, r["height"].as_u64().unwrap() as u32), "{name}");
        assert_eq!(report.frames, r["frames"].as_u64().unwrap() as usize, "{name}");
        assert!((report.duration - r["duration"].as_f64().unwrap()).abs() < 1e-9, "{name}: {}", report.duration);
        assert_eq!(report.bytes, std::fs::metadata(&out).unwrap().len(), "{name}");

        let read = gif::read(&out).unwrap();
        assert_eq!(read.loops, case["loops"].as_u64().map(|n| n as u16), "{name}: loops forever");
        assert_eq!(read.global_palette, case["globalPalette"].as_bool().unwrap(), "{name}");
        let swift = case["frames"].as_array().unwrap();
        assert_eq!(read.frames.len(), swift.len(), "{name}");
        // The video as this system decodes it, for the palette's loss.
        let mut decoded: Vec<(f64, BgraFrame)> = Vec::new();
        media::read_video(&video, &mut |t, f| decoded.push((t as f64 / 1e9, f.clone()))).unwrap();
        let mut losses = Vec::new();
        for (n, (ours, theirs)) in read.frames.iter().zip(swift).enumerate() {
            assert_eq!(i64::from(ours.delay), theirs["delay"].as_i64().unwrap(), "{name} frame {n}: delay");
            assert_eq!(i64::from(ours.disposal), theirs["disposal"].as_i64().unwrap(), "{name} frame {n}: disposal");
            assert_eq!(ours.transparent, theirs["transparent"].as_bool().unwrap(), "{name} frame {n}: transparency");
            let rect: Vec<u32> = theirs["rect"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
            assert_eq!(ours.rect.to_vec(), rect, "{name} frame {n}: rect");
            assert_eq!(ours.local_palette, theirs["localPalette"].as_bool().unwrap(), "{name} frame {n}");
            assert!(ours.palette_size.is_power_of_two() && ours.palette_size <= 256, "{name} frame {n}: {}", ours.palette_size);
            assert!(!ours.interlaced, "{name} frame {n}");
            let (w, h) = (read.width as usize, read.height as usize);
            if let Some(quadrants) = theirs["quadrants"].as_array() {
                let points = [(w / 4, h / 4), (3 * w / 4, h / 4), (3 * w / 4, 3 * h / 4), (w / 4, 3 * h / 4)];
                for ((x, y), want) in points.iter().zip(quadrants) {
                    let o = (y * w + x) * 4;
                    // On failure: what the decoded video shows at that point, frame by frame.
                    let video_at = || {
                        decoded
                            .iter()
                            .map(|(t, f)| {
                                let (vx, vy) = ((x * f.width as usize / w) as u32, (y * f.height as usize / h) as u32);
                                let [b, g, r, a] = f.pixel(vx, vy);
                                format!("{t:.4}:{}", label(&[r, g, b, a]))
                            })
                            .collect::<Vec<_>>()
                    };
                    // And the shown video frame as an 8 × 6 map of labels, first three letters.
                    let map = || {
                        let at = n as f64 / f64::from(options.fps) + 1e-6;
                        let f = &decoded.iter().rev().find(|(t, _)| *t <= at).unwrap_or(&decoded[0]).1;
                        (0..6)
                            .map(|gy| {
                                (0..8)
                                    .map(|gx| {
                                        let [b, g, r, a] = f.pixel((gx * 2 + 1) * f.width / 16, (gy * 2 + 1) * f.height / 12);
                                        &label(&[r, g, b, a])[..3]
                                    })
                                    .collect::<String>()
                            })
                            .collect::<Vec<_>>()
                            .join("/")
                    };
                    assert_eq!(
                        label(&ours.rgba[o..o + 4]),
                        want.as_str().unwrap(),
                        "{name} frame {n} at {x},{y}; video {:?}; shown frame {}x{} {}",
                        video_at(),
                        decoded[0].1.width,
                        decoded[0].1.height,
                        map()
                    );
                }
            }
            if let Some(swift_error) = theirs["meanError"].as_f64() {
                let at = n as f64 / f64::from(options.fps) + 1e-6;
                let shown = &decoded.iter().rev().find(|(t, _)| *t <= at).unwrap_or(&decoded[0]).1;
                let mut sum = 0u64;
                for y in 0..h {
                    for x in 0..w {
                        let [b, g, r, _] = shown.pixel(x as u32, y as u32);
                        let o = (y * w + x) * 4;
                        for (c, v) in [r, g, b].into_iter().enumerate() {
                            sum += u64::from(ours.rgba[o + c].abs_diff(v));
                        }
                    }
                }
                losses.push((sum as f64 / (w * h * 3) as f64, swift_error));
            }
        }
        if !losses.is_empty() {
            let mean = |f: fn(&(f64, f64)) -> f64| losses.iter().map(f).sum::<f64>() / losses.len() as f64;
            let (ours, theirs) = (mean(|l| l.0), mean(|l| l.1));
            assert!(ours <= theirs + PALETTE_SLACK, "{name}: the palette loses {ours:.2} a channel, ImageIO {theirs:.2}");
        }
    }
}

#[test]
fn options_clamp_like_swift() {
    assert_eq!(GifOptions::new(0, 10), GifOptions { fps: 1, max_pixel: 16 });
    assert_eq!(GifOptions::new(60, 960), GifOptions { fps: 50, max_pixel: 960 });
    assert_eq!(GifOptions::default(), GifOptions { fps: 15, max_pixel: 960 });
}

#[test]
fn a_file_with_no_video_is_unreadable_and_leaves_no_gif() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("not-a-video.mp4");
    std::fs::write(&video, b"nothing").unwrap();
    let out = dir.path().join("out.gif");
    let e = gif::convert(&video, &out, &GifOptions::default(), None).unwrap_err();
    assert!(matches!(e, gif::GifError::Unreadable(_)), "{e}");
    assert!(!out.exists());
}

/// The file is the same whatever the number of workers (Swift `workers`).
#[test]
fn workers_do_not_change_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let case = cases().into_iter().find(|c| c["name"] == "blocks-30fps").unwrap();
    let video = dir.path().join("in.mp4");
    if !write_video(&case, &video) {
        return;
    }
    let (one, many) = (dir.path().join("one.gif"), dir.path().join("many.gif"));
    gif::convert(&video, &one, &GifOptions::default(), Some(1)).unwrap();
    gif::convert(&video, &many, &GifOptions::default(), Some(6)).unwrap();
    assert_eq!(std::fs::read(&one).unwrap(), std::fs::read(&many).unwrap());
}

/// The fake source's numbered frames, filmed at 30 fps for 2 s and turned into a 15 fps GIF: every
/// second frame shows, in order, on Swift's delays, scaled to the 960-pixel cap.
#[test]
fn a_synthetic_recording_becomes_a_gif_with_the_expected_frames_and_timing() {
    use cornermark_record::synthetic::{self, DISPLAY_FRAME, Pacing, SyntheticFrameSource};
    use cornermark_record::{Recorder, RecordingError, RecordingOptions, SystemEncoders};
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("film.mp4");
    let options = RecordingOptions { fps: 30, ..RecordingOptions::default() };
    let source = SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, None, options, Pacing::scripted(60));
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &video, 0.2);
    recorder.start(Arc::new(|e| panic!("the synthetic source failed: {e}"))).unwrap();
    match recorder.stop() {
        Err(RecordingError::Writer(m)) if m == "unsupported" => return eprintln!("SKIPPED: no system H.264 encoder here"),
        r => r.unwrap(),
    };
    let out = dir.path().join("film.gif");
    let report = gif::convert(&video, &out, &GifOptions::default(), None).unwrap();
    assert_eq!((report.width, report.height), (960, 540));
    assert_eq!(report.frames, 30);
    assert!((report.duration - 2.0).abs() < 1e-9);
    let read = gif::read(&out).unwrap();
    let numbers: Vec<Option<u32>> = read
        .frames
        .iter()
        .map(|f| {
            let bgra: Vec<u8> = f.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            synthetic::frame_number(&BgraFrame::packed(read.width, read.height, bgra))
        })
        .collect();
    assert_eq!(numbers, (0..30).map(|i| Some(i * 2)).collect::<Vec<_>>());
    let delays: Vec<u16> = read.frames.iter().map(|f| f.delay).collect();
    assert_eq!(delays, [7, 6, 7].repeat(10));
}
