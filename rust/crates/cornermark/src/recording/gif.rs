//! GIF output (R6; Swift `RecordingOutput.finishGif`/`makeGif`/`gifBeside`, `AppCoordinator.makeGif`).
//!
//! A GIF recording films an H.264 video hidden beside the GIF (`.<name>.gif.mp4`, Swift
//! `RecordedVideo.film`); once it ends, the recorder is free again and the GIF is made from that
//! video on the finishing thread, which then removes it. When the GIF cannot be made, the video is
//! kept beside where the GIF would be, as a plain recording, so nothing filmed is lost.
//!
//! [`Gifs`] is Convert to GIF on a finished video (the Quick Access card, History): the GIF sits
//! beside the video under the same name and is listed as its own recording, with its own card.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_core::capture_store::{RecordedVideo, VideoFormat};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Rect;
use cornermark_l10n::tr;
use cornermark_record::gif::{self, GifError, GifOptions, GifReport};

use super::Saved;
use crate::dispatch::Outcome;
use crate::hud::Hud;
use crate::url_action::RecordingStyle;

/// `folder/<base><suffix>`, or `<base> 2<suffix>`, `<base> 3<suffix>` … when taken (Swift `unique`).
fn unique(folder: &Path, base: &str, suffix: &str) -> PathBuf {
    let mut path = folder.join(format!("{base}{suffix}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{base} {n}{suffix}"));
        n += 1;
    }
    path
}

fn parts(file: &Path) -> (PathBuf, String) {
    let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let base = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (folder, base)
}

/// A GIF made from an existing video sits beside it under the same name, never overwriting.
pub fn gif_beside(video: &Path) -> PathBuf {
    let (folder, base) = parts(video);
    unique(&folder, &base, ".gif")
}

/// The H.264 file a GIF recording films into, hidden beside the GIF.
pub fn film_of(gif: &Path) -> PathBuf {
    RecordedVideo::at(gif, VideoFormat::Gif, 0.0).film()
}

/// Makes a GIF from a video. [`live_convert`] is the real converter.
pub type Convert = Arc<dyn Fn(&Path, &Path) -> Result<GifReport, GifError> + Send + Sync>;

/// Swift's `GifOptions.standard`, on the standard number of threads.
pub fn live_convert() -> Convert {
    Arc::new(|video, out| gif::convert(video, out, &GifOptions::default(), None))
}

/// Writes `out` from the video at `video`, which stays as it is (Swift `RecordingOutput.makeGif`).
pub fn make_gif(convert: &Convert, video: &Path, out: &Path) -> Result<GifReport, GifError> {
    let started = std::time::Instant::now();
    let report = convert(video, out)?;
    eprintln!(
        "cornermark: gif written file={} from={} frames={} size={}x{} seconds={:.2} bytes={} took={:.2}",
        name(out),
        name(video),
        report.frames,
        report.width,
        report.height,
        report.duration,
        report.bytes,
        started.elapsed().as_secs_f64()
    );
    Ok(report)
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What became of a GIF recording's film.
#[derive(Clone, Debug, PartialEq)]
pub enum Finished {
    Gif(GifReport),
    /// The GIF could not be made; the video was kept at `path` as a plain recording.
    KeptVideo {
        path: PathBuf,
        duration: f64,
        pixel_size: (u32, u32),
    },
    /// Neither the GIF nor the video could be kept.
    Lost,
}

/// Writes the GIF a recording asked for from the video it filmed, then removes that video (Swift
/// `RecordingOutput.finishGif`).
pub fn finish_gif(convert: &Convert, out: &Path) -> Finished {
    let film = film_of(out);
    match make_gif(convert, &film, out) {
        Ok(report) => {
            let _ = std::fs::remove_file(&film);
            Finished::Gif(report)
        }
        Err(e) => {
            eprintln!("cornermark: gif not written file={}: {e}", name(out));
            let _ = std::fs::remove_file(out);
            let (folder, base) = parts(out);
            let kept = unique(&folder, &base, ".mp4");
            if std::fs::rename(&film, &kept).is_err() {
                return Finished::Lost;
            }
            let info = cornermark_platform::media::video_info(&kept).ok();
            Finished::KeptVideo {
                duration: info.as_ref().map_or(0.0, |i| i.duration_ns as f64 / 1e9),
                pixel_size: info.as_ref().map_or((0, 0), |i| (i.width, i.height)),
                path: kept,
            }
        }
    }
}

/// Hands a saved recording on (to Quick Access and History).
pub type Deliver = Arc<dyn Fn(&Saved) + Send + Sync>;

/// Convert to GIF on finished videos (Swift `AppCoordinator.makeGif`). Cheap to clone.
#[derive(Clone)]
pub struct Gifs(Arc<GifsInner>);

struct GifsInner {
    /// Videos a GIF is being made from; a second request for one is ignored.
    making: Mutex<HashSet<PathBuf>>,
    notice: Arc<dyn Fn(Hud) + Send + Sync>,
    deliver: Deliver,
    convert: Convert,
}

impl Gifs {
    pub fn new(notice: Arc<dyn Fn(Hud) + Send + Sync>, deliver: Deliver, convert: Convert) -> Gifs {
        Gifs(Arc::new(GifsInner { making: Mutex::default(), notice, deliver, convert }))
    }

    /// Made GIFs go where a finished recording goes: its card, History, or a HUD (Swift
    /// `recordingFinished`).
    pub fn live(capturer: &crate::capture::Capturer) -> Gifs {
        let (huds, delivery) = (capturer.huds(), capturer.clone());
        let notice = huds.clone();
        Gifs::new(
            Arc::new(move |h| huds.show(h)),
            Arc::new(move |saved| {
                if let Some(hud) = delivery.deliver_recording(saved) {
                    notice.show(hud);
                }
            }),
            live_convert(),
        )
    }

    /// Whether a GIF is being made from any video.
    pub fn is_busy(&self) -> bool {
        !self.0.making.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    /// Makes a GIF beside `video` on its own thread and delivers it as a recording of `kind`.
    pub fn make(&self, video: &Path, kind: CaptureKind) -> Outcome {
        if !video.exists() {
            (self.0.notice)(Hud::warning(&tr("Recording not found. Look for it in the save folder.")));
            return Outcome::Done;
        }
        if !self.0.making.lock().unwrap_or_else(|e| e.into_inner()).insert(video.to_path_buf()) {
            return Outcome::Done;
        }
        eprintln!("cornermark: gif requested from={}", name(video));
        (self.0.notice)(Hud { message: tr("Converting to GIF"), symbol: crate::history::model::video_symbol(VideoFormat::Gif) });
        let (inner, video) = (self.0.clone(), video.to_path_buf());
        std::thread::spawn(move || {
            match make_gif(&inner.convert, &video, &gif_beside(&video)) {
                Ok(report) => {
                    // Swift lists a converted recording at one pixel a point.
                    let area = Rect::new(0.0, 0.0, f64::from(report.width), f64::from(report.height));
                    let saved = Saved {
                        path: report.path.clone(),
                        style: RecordingStyle::Gif,
                        duration: report.duration,
                        pixel_size: (report.width, report.height),
                        kind,
                        area,
                    };
                    (inner.deliver)(&saved);
                }
                Err(e) => {
                    eprintln!("cornermark: gif not written from={}: {e}", name(&video));
                    (inner.notice)(Hud::warning(&tr("Could not convert to GIF. Check that the video plays, then try again.")));
                }
            }
            inner.making.lock().unwrap_or_else(|e| e.into_inner()).remove(&video);
        });
        Outcome::Done
    }
}

/// Quick Access' Convert to GIF and a recording card's Play, Reveal and Copy, in front of the
/// seams the rest of the card reaches (the editor, pins, text recognition).
pub struct CardSeams {
    pub gifs: Gifs,
    pub others: Arc<dyn crate::quick_access::Seams>,
}

impl crate::quick_access::Seams for CardSeams {
    fn annotate(&self, card: &crate::quick_access::model::Card) -> Outcome {
        self.others.annotate(card)
    }
    fn pin(&self, card: &crate::quick_access::model::Card) -> Outcome {
        self.others.pin(card)
    }
    fn recognize_text(&self, card: &crate::quick_access::model::Card) -> Outcome {
        self.others.recognize_text(card)
    }
    fn play(&self, file: &Path) -> Outcome {
        crate::quick_access::Live.play(file)
    }
    fn reveal(&self, file: &Path) -> Outcome {
        crate::quick_access::Live.reveal(file)
    }
    fn copy_file(&self, file: &Path) -> Outcome {
        crate::quick_access::Live.copy_file(file)
    }
    fn make_gif(&self, recording: &crate::capture::output::DeliveredRecording) -> Outcome {
        self.gifs.make(&recording.path, recording.kind)
    }
    fn edit_recording(&self, folder: &Path) -> Outcome {
        self.others.edit_recording(folder)
    }
}

/// History's Convert to GIF, in front of the seams other tickets fill.
pub struct HistorySeams {
    pub gifs: Gifs,
    pub others: Arc<dyn crate::history::Seams>,
}

impl crate::history::Seams for HistorySeams {
    fn edit_picture(&self, record: &cornermark_core::capture_store::CaptureRecord, image: &Path) -> Outcome {
        self.others.edit_picture(record, image)
    }
    fn open_project(&self, folder: &Path) -> Outcome {
        self.others.open_project(folder)
    }
    fn make_gif(&self, record: &cornermark_core::capture_store::CaptureRecord) -> Outcome {
        match &record.video {
            Some(video) if video.format == VideoFormat::Video => self.gifs.make(&video.file(), record.kind),
            _ => Outcome::Done,
        }
    }
    fn restore_recording(&self, record: &cornermark_core::capture_store::CaptureRecord) -> Outcome {
        self.others.restore_recording(record)
    }
}
