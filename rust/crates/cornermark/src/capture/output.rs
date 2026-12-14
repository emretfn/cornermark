//! What happens to a capture once it is taken (Swift `AppCoordinator.handleCaptured`/`save` and
//! `ImageOutput`): the sound, the copy, the saved file, and what the HUD says.
//!
//! The history entry Swift writes first is written by the capturer before [`deliver`] runs
//! ([`crate::capture::Capturer::store_with`]); the card and the editor are delivery listeners.

use std::path::{Path, PathBuf};

use cornermark_capture::Bitmap;
use cornermark_l10n::{tr, tr_args};

use crate::settings::{AfterCapture, SaveFormat, Settings};

/// What a capture's output reaches outside the app. Calls may block (the clipboard, the disk):
/// [`deliver`] runs off the UI thread.
pub trait Outputs: Send + Sync {
    /// Puts PNG bytes on the clipboard (with TIFF beside them on macOS, as Swift does). False
    /// when the clipboard refused them.
    fn copy_png(&self, png: &[u8]) -> bool;
    fn play_sound(&self);
    /// The local time now: `[year, month, day, hour, minute, second]`.
    fn now(&self) -> [i32; 6];
    /// Where captures go when no folder is chosen (the Desktop).
    fn default_save_folder(&self) -> PathBuf;
}

/// A short confirmation near the bottom of the pointer's display (Swift `HUD.show`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hud {
    pub message: String,
    /// An icon from the design system's set.
    pub symbol: &'static str,
}

impl Hud {
    /// With the check mark Swift's HUD shows by default.
    pub fn done(message: &str) -> Hud {
        Hud { message: message.to_owned(), symbol: "checkmark.circle.fill" }
    }

    pub fn warning(message: &str) -> Hud {
        Hud { message: message.to_owned(), symbol: "exclamationmark.triangle.fill" }
    }
}

/// A capture's history entry and the folder that holds it (its picture and saved edit).
#[derive(Clone, Debug, PartialEq)]
pub struct StoredCapture {
    pub record: cornermark_core::capture_store::CaptureRecord,
    pub folder: PathBuf,
}

/// What [`deliver`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delivery {
    /// The last confirmation to show; a later one replaces an earlier one, as Swift's HUD does.
    pub hud: Option<Hud>,
    pub copied: bool,
    pub saved: Option<PathBuf>,
    /// The settings ask for the Quick Access card (C2).
    pub show_card: bool,
    /// The settings ask for the editor (E1).
    pub open_editor: bool,
    /// A saved recording rather than a picture (R2): the picture is its first frame.
    pub recording: Option<DeliveredRecording>,
    /// The history entry written before delivery (Swift `handleCaptured`'s `record`): the editor
    /// opens it and the card keeps it, so edits reach History. `None` without History.
    pub stored: Option<StoredCapture>,
}

/// A recording that went through delivery: the card offers its file, history lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveredRecording {
    pub path: PathBuf,
    pub format: crate::quick_access::model::RecordingFormat,
    pub duration: std::time::Duration,
    /// What was filmed (a GIF made from it is listed the same way).
    pub kind: cornermark_core::document::CaptureKind,
}

/// Plays the sound, copies, saves, as `settings` ask, in Swift's order.
pub fn deliver(image: &Bitmap, settings: &Settings, outputs: &dyn Outputs) -> Delivery {
    let after = settings.after_capture;
    let card = after.contains(AfterCapture::SHOW_OVERLAY);
    let mut done = Delivery { show_card: card, open_editor: after.contains(AfterCapture::OPEN_EDITOR), ..Delivery::default() };
    if settings.play_sound {
        outputs.play_sound();
    }
    if after.contains(AfterCapture::COPY) && outputs.copy_png(&png(image)) {
        done.copied = true;
        if !card {
            done.hud = Some(Hud::done(&tr("Copied to clipboard")));
        }
    }
    if after.contains(AfterCapture::SAVE) {
        let folder = settings.resolved_save_folder(&outputs.default_save_folder());
        match save(image, settings.image_format, &folder, outputs.now()) {
            Ok(path) => {
                if !card {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    done.hud = Some(Hud::done(&tr_args("Saved {name}", &[("name", name.into())])));
                }
                done.saved = Some(path);
            }
            Err(e) => {
                crate::log::error(&format!("save failed: {e}"));
                done.hud = Some(Hud::warning(&tr("Could not save")));
            }
        }
    }
    done
}

/// `Cornermark 2026-11-03 at 14.05.09.png` (Swift `ImageOutput.fileName`, `en_US_POSIX`).
pub fn file_name(now: [i32; 6], format: SaveFormat) -> String {
    let [y, mo, d, h, mi, s] = now;
    format!("Cornermark {y:04}-{mo:02}-{d:02} at {h:02}.{mi:02}.{s:02}.{}", extension(format))
}

fn extension(format: SaveFormat) -> &'static str {
    if format == SaveFormat::Jpeg { "jpg" } else { "png" }
}

/// A path in `folder` no file has: a second capture within the same second gets " 2", " 3"…
pub fn unique_path(folder: &Path, now: [i32; 6], format: SaveFormat) -> PathBuf {
    let base = file_name(now, format);
    let stem = base.rsplit_once('.').map_or(base.as_str(), |(stem, _)| stem).to_owned();
    let mut path = folder.join(&base);
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} {n}.{}", extension(format)));
        n += 1;
    }
    path
}

/// Writes the capture into `folder` (made if missing) and returns its path (Swift `ImageOutput.save`).
pub fn save(image: &Bitmap, format: SaveFormat, folder: &Path, now: [i32; 6]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = unique_path(folder, now, format);
    let bytes = encode(image, format)?;
    // Written beside the target and moved in place, so a reader never sees half a file.
    let partial = folder.join(format!(".{}.partial", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// The file's bytes: PNG, or JPEG at quality 0.92 flattened on white (Swift `Exporter.data`).
pub fn encode(image: &Bitmap, format: SaveFormat) -> std::io::Result<Vec<u8>> {
    match format {
        SaveFormat::Png => Ok(png(image)),
        SaveFormat::Jpeg => {
            let rgb: Vec<u8> = image
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let a = u32::from(p[3]);
                    [0, 1, 2].map(|c| ((u32::from(p[c]) * a + 255 * (255 - a) + 127) / 255) as u8)
                })
                .collect();
            let mut out = Vec::new();
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
            image::ImageEncoder::write_image(encoder, &rgb, image.width(), image.height(), image::ExtendedColorType::Rgb8)
                .map_err(std::io::Error::other)?;
            Ok(out)
        }
    }
}

/// PNG bytes marked 72 dpi, as ImageIO writes them for Swift.
pub fn png(image: &Bitmap) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        // 72 dpi = 2835 pixels per metre.
        encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: 2835, yppu: 2835, unit: png::Unit::Meter }));
        let mut writer = encoder.write_header().expect("PNG header into memory");
        writer.write_image_data(image.rgba()).expect("PNG data into memory");
    }
    out
}
