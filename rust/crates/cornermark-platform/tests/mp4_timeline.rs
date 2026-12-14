//! The system's MP4 writer keeps the frame times it is given: a gap the source left stays a gap,
//! no picture is repeated to fill it, and the first frame shows at zero (no B-frame delay). Each
//! frame is one flat grey, so the decoder's picture says which frame it is. The file's own sample
//! tables are printed, so a failure shows whether the writer or the reader moved the frames.

use std::path::Path;

use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};

const FPS: u32 = 30;
const SKIPPED: [u32; 3] = [10, 11, 20];

fn grey(frame: u32) -> Pixels {
    let v = (frame * 8) as u8;
    let data: Vec<u8> = (0..64 * 64).flat_map(|_| [v, v, v, 255]).collect();
    Pixels::Bgra(BgraFrame::packed(64, 64, data))
}

/// The boxes under `moov` that place samples on the timeline, as `name: payload length` with
/// the sample count of `stsz` and the entries of `stts`, `ctts` and `elst`.
fn sample_tables(bytes: &[u8]) -> Vec<String> {
    fn walk(bytes: &[u8], out: &mut Vec<String>) {
        let mut at = 0;
        while at + 8 <= bytes.len() {
            let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let name = String::from_utf8_lossy(&bytes[at + 4..at + 8]).into_owned();
            if size < 8 || at + size > bytes.len() {
                break;
            }
            let body = &bytes[at + 8..at + size];
            let word = |i: usize| body.get(i..i + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()));
            match name.as_str() {
                "moov" | "trak" | "mdia" | "minf" | "stbl" | "edts" => walk(body, out),
                "stsz" => out.push(format!("stsz samples={}", word(8))),
                "stts" | "ctts" | "elst" => {
                    let entries: Vec<String> = (0..word(4).min(8) as usize)
                        .map(|i| {
                            if name == "elst" {
                                format!("{}@{}", word(8 + i * 12), word(12 + i * 12) as i32)
                            } else {
                                format!("{}x{}", word(8 + i * 8), word(12 + i * 8) as i32)
                            }
                        })
                        .collect();
                    out.push(format!("{name} {}", entries.join(" ")));
                }
                _ => {}
            }
            at += size;
        }
    }
    let mut out = Vec::new();
    walk(bytes, &mut out);
    out
}

fn write(path: &Path) -> Option<u32> {
    let settings = VideoSettings { width: 64, height: 64, fps: FPS, bit_rate: 1_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(path, &settings) {
        Err(media::MediaError::Unsupported) => return None,
        other => other.expect("a writer"),
    };
    let mut written = 0;
    for frame in (0..30).filter(|f| !SKIPPED.contains(f)) {
        let asked = std::time::Instant::now();
        while !writer.is_ready() {
            assert!(asked.elapsed() < std::time::Duration::from_secs(10), "the encoder takes frame {frame}");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        writer.append(&grey(frame), i64::from(frame) * 1_000_000_000 / i64::from(FPS)).expect("appended");
        written += 1;
    }
    writer.finish(30 * 1_000_000_000 / i64::from(FPS)).expect("finished");
    Some(written)
}

#[test]
fn frames_keep_their_times_and_a_gap_stays_a_gap() {
    let dir = std::env::temp_dir().join(format!("cornermark-mp4-timeline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("timeline.mp4");
    let Some(written) = write(&path) else { return eprintln!("SKIPPED: no system H.264 encoder here") };
    let tables = sample_tables(&std::fs::read(&path).unwrap());
    let mut decoded = Vec::new();
    let info = media::read_video(&path, &mut |t, f| decoded.push((t, (f64::from(f.pixel(32, 32)[1]) / 8.0).round() as u32))).unwrap();
    let context = format!("file {tables:?}, decoded (ns, frame) {decoded:?}");
    let expected: Vec<u32> = (0..30).filter(|f| !SKIPPED.contains(f)).collect();
    assert_eq!(decoded.len(), written as usize, "one decoded picture per frame written; {context}");
    assert_eq!(decoded.iter().map(|d| d.1).collect::<Vec<_>>(), expected, "each picture once, in order; {context}");
    for (t, frame) in &decoded {
        let want = i64::from(*frame) * 1_000_000_000 / i64::from(FPS);
        assert!((t - want).abs() <= 2_000_000, "frame {frame} at {t} ns, not {want}; {context}");
    }
    assert!((info.duration_ns - 1_000_000_000).abs() <= 34_000_000, "lasts one second: {} ns; {context}", info.duration_ns);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A width that is no whole number of macroblocks (1000 × 562) comes back unsheared: on every row
/// the picture turns from black to white at its middle, and the colours come back.
#[test]
fn an_odd_size_comes_back_unsheared() {
    let (w, h) = (1000u32, 562u32);
    let dir = std::env::temp_dir().join(format!("cornermark-mp4-odd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("odd.mp4");
    let settings = VideoSettings { width: w, height: h, fps: 30, bit_rate: 8_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(&path, &settings) {
        Err(media::MediaError::Unsupported) => return eprintln!("SKIPPED: no system H.264 encoder here"),
        other => other.expect("a writer"),
    };
    // Left half black, right half red (230, 40, 40).
    let data: Vec<u8> = (0..h).flat_map(|_| (0..w).flat_map(|x| if x < w / 2 { [16, 16, 16, 255] } else { [40, 40, 230, 255] })).collect();
    let picture = Pixels::Bgra(BgraFrame::packed(w, h, data));
    for frame in 0..3i64 {
        while !writer.is_ready() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        writer.append(&picture, frame * 1_000_000_000 / 30).expect("appended");
    }
    writer.finish(100_000_000).expect("finished");
    let mut first = None;
    let info = media::read_video(&path, &mut |_, f| {
        first.get_or_insert_with(|| f.clone());
    })
    .unwrap();
    let f = first.expect("a picture");
    let edges: Vec<(u32, Option<u32>)> =
        [0, h / 4, h / 2, 3 * h / 4, h - 1].iter().map(|&y| (y, (0..w).find(|&x| f.pixel(x, y)[2] > 120))).collect();
    let red = f.pixel(3 * w / 4, h / 2);
    let context = format!("{}x{}, edges (row, first red column) {edges:?}, red {red:?}", info.width, info.height);
    assert_eq!((info.width, info.height), (w, h), "{context}");
    assert!(edges.iter().all(|(_, x)| x.is_some_and(|x| x.abs_diff(w / 2) <= 4)), "unsheared: {context}");
    assert!(red[2].abs_diff(230) <= 12 && red[1].abs_diff(40) <= 12 && red[0].abs_diff(40) <= 12, "the colour: {context}");
    std::fs::remove_dir_all(&dir).unwrap();
}
