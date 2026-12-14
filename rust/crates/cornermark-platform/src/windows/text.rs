//! Text and QR codes on Windows (W5): Windows.Media.Ocr for the text, `rqrr` (pure Rust, see
//! `windows_text`) for QR codes, which Windows cannot decode from a still picture. Both run on
//! the calling thread (a worker, never the UI thread); no screen, no permission.

use ::windows::Globalization::Language;
use ::windows::Graphics::Imaging::{BitmapAlphaMode, BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use ::windows::Media::Ocr::OcrEngine;
use ::windows::Win32::System::Com::CoIncrementMTAUsage;
use ::windows::Win32::System::WinRT::IMemoryBufferByteAccess;
use ::windows::core::{HSTRING, Interface};

use crate::text::{RecognizeError, Recognized};
use crate::windows_text::{PixelRect, Word, lines, ocr_picture, qr_codes};

pub const AVAILABLE: bool = true;

/// Vision is asked for these when it has them (`macos/text.rs`); Windows takes the first it
/// has an OCR language for, after the user's own languages.
const PREFERRED: [&str; 2] = ["tr-TR", "en-US"];

pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<Recognized, RecognizeError> {
    com();
    // QR codes on a second thread while Windows reads the text.
    std::thread::scope(|s| {
        let codes = s.spawn(|| qr_codes(width, height, rgba));
        let text = read_text(width, height, rgba).map_err(|e| RecognizeError::Failed(e.message()));
        let codes = codes.join().unwrap_or_default();
        text.map(|lines| Recognized { lines, qr_codes: codes })
    })
}

/// WinRT from any thread: recognition runs on worker threads that never initialised COM. Keeps
/// the process's multithreaded apartment alive for good, once.
fn com() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: no arguments; the cookie is never released on purpose (process lifetime).
        if let Err(e) = unsafe { CoIncrementMTAUsage() } {
            eprintln!("cornermark: CoIncrementMTAUsage: {e}");
        }
    });
}

/// An OCR engine for the user's languages (Windows' own choice, as Vision detects the language
/// itself), else Turkish or US English, else any language Windows has OCR for.
fn engine() -> ::windows::core::Result<OcrEngine> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    for tag in PREFERRED {
        let language = Language::CreateLanguage(&HSTRING::from(tag))?;
        if OcrEngine::IsLanguageSupported(&language)?
            && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language)
        {
            return Ok(engine);
        }
    }
    let available = OcrEngine::AvailableRecognizerLanguages()?;
    match available.Size()? {
        0 => Err(::windows::core::Error::new(::windows::Win32::Foundation::E_FAIL, "Windows has no text recognition language installed")),
        _ => OcrEngine::TryCreateFromLanguage(&available.GetAt(0)?),
    }
}

fn read_text(width: u32, height: u32, rgba: &[u8]) -> ::windows::core::Result<Vec<crate::text::Found>> {
    let engine = engine()?;
    let (w, h, bgra) = ocr_picture(width, height, rgba, OcrEngine::MaxImageDimension()?);
    let bitmap = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, w as i32, h as i32, BitmapAlphaMode::Ignore)?;
    {
        let buffer = bitmap.LockBuffer(BitmapBufferAccessMode::Write)?;
        let plane = buffer.GetPlaneDescription(0)?;
        let reference = buffer.CreateReference()?;
        let access: IMemoryBufferByteAccess = reference.cast()?;
        let mut data = std::ptr::null_mut();
        let mut capacity = 0u32;
        // SAFETY: `reference` keeps the locked buffer alive while `data` is written below.
        unsafe { access.GetBuffer(&mut data, &mut capacity)? };
        let (row, stride, start) = (w as usize * 4, plane.Stride as usize, plane.StartIndex as usize);
        if data.is_null()
            || plane.Width as u32 != w
            || plane.Height as u32 != h
            || start + stride * (h as usize - 1) + row > capacity as usize
        {
            return Err(::windows::core::Error::new(::windows::Win32::Foundation::E_FAIL, "Could not read the picture"));
        }
        // SAFETY: the bounds check above keeps every row inside the buffer's `capacity` bytes.
        let pixels = unsafe { std::slice::from_raw_parts_mut(data, capacity as usize) };
        for (y, src) in bgra.chunks_exact(row).enumerate() {
            pixels[start + y * stride..][..row].copy_from_slice(src);
        }
        reference.Close()?;
        buffer.Close()?;
    }
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut found = Vec::new();
    let found_lines = result.Lines()?;
    for i in 0..found_lines.Size()? {
        let line = found_lines.GetAt(i)?;
        let words = line.Words()?;
        let mut parts = Vec::new();
        for j in 0..words.Size()? {
            let word = words.GetAt(j)?;
            let r = word.BoundingRect()?;
            parts.push(Word {
                text: word.Text()?.to_string(),
                bounds: PixelRect::from_xywh(r.X as f64, r.Y as f64, r.Width as f64, r.Height as f64),
            });
        }
        found.extend(lines(&line.Text()?.to_string(), &parts, w, h));
    }
    Ok(found)
}
