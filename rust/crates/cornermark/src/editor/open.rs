//! A picture opened from the system (Finder's or Explorer's Open With, a `cornermark://open`
//! link): Swift `AppCoordinator.importFile`. It joins History as an imported capture at the scale
//! its resolution says, then opens in the editor from there, so its edits are kept like a
//! capture's.

use std::path::Path;

use cornermark_capture::Bitmap;
use cornermark_core::document::CaptureKind;
use cornermark_l10n::tr;
use cornermark_render::Image;

use crate::capture::output::Hud;
use crate::dispatch::Outcome;
use crate::history::History;

/// A picture file's pixels and its resolution in dots per inch (72 when it names none). PNG and
/// JPEG are read here, on every system; anything else (HEIC, TIFF, …) by the system's image
/// decoder (ImageIO on macOS, WIC on Windows), as Swift reads every type ImageIO knows.
pub fn decode(bytes: &[u8]) -> Option<(Image, f64)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((Image::decode_png(bytes).ok()?, png_dpi(bytes).unwrap_or(72.0)));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
        return Some((Image::new(decoded.width(), decoded.height(), decoded.into_raw()), jfif_dpi(bytes).unwrap_or(72.0)));
    }
    let decoded = cornermark_platform::decode_image(bytes)?;
    Some((Image::new(decoded.width, decoded.height, decoded.rgba), decoded.dpi))
}

/// Swift's point scale for a picture of `dpi`: 72 dpi is 1×, rounded, 1× to 4×.
pub fn point_scale(dpi: f64) -> f64 {
    (dpi / 72.0).round().clamp(1.0, 4.0)
}

/// The horizontal resolution a PNG's `pHYs` chunk gives in pixels per metre, as dots per inch.
fn png_dpi(bytes: &[u8]) -> Option<f64> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = decoder.read_info().ok()?;
    let dims = reader.info().pixel_dims?;
    (dims.unit == png::Unit::Meter && dims.xppu > 0).then(|| f64::from(dims.xppu) * 0.0254)
}

/// The horizontal density of a JPEG's JFIF header, as dots per inch.
fn jfif_dpi(bytes: &[u8]) -> Option<f64> {
    let app0 = bytes.get(2..18)?;
    if app0[0..2] != [0xFF, 0xE0] || &app0[4..9] != b"JFIF\0" {
        return None;
    }
    let density = f64::from(u16::from_be_bytes([app0[12], app0[13]]));
    match app0[11] {
        1 if density > 0.0 => Some(density),
        2 if density > 0.0 => Some(density * 2.54),
        _ => None,
    }
}

/// Opens the picture at `file` (Swift `importFile` for an image): read it, add it to History as
/// an imported capture, and open that in the editor. A picture that can't be read or stored
/// says so in a HUD.
pub fn open_file(history: &History, file: &Path) -> Outcome {
    let Some((image, dpi)) = std::fs::read(file).ok().and_then(|bytes| decode(&bytes)) else {
        crate::log::error(&format!("could not read the image {}", file.display()));
        history.hud(Hud::warning(&tr("Could not read the image")));
        return Outcome::Done;
    };
    let bitmap = Bitmap::new(image.width(), image.height(), image.shared());
    let Some(record) = history.add(&bitmap, CaptureKind::Imported, point_scale(dpi), None) else {
        history.hud(Hud::warning(&tr("Could not import the image")));
        return Outcome::Done;
    };
    match history.edit(&record) {
        crate::history::Opened::Done(outcome) => outcome,
        crate::history::Opened::Play(_) => Outcome::Done,
    }
}
