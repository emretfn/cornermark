//! Pictures in and out of the renderer, and the asset store a document names them from (Swift
//! `AssetStore`, `Bitmap`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use cornermark_core::document::AssetId;
use cornermark_core::geometry::Rect;
use tiny_skia::{IntSize, Pixmap};

/// 8-bit sRGB RGBA with straight alpha, top row first (what PNG files and Rune's `Pixels` hold).
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}×{})", self.width, self.height)
    }
}

impl Image {
    /// `rgba` must hold `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Image {
        let rgba = rgba.into();
        assert_eq!(rgba.len(), width as usize * height as usize * 4, "a {width}×{height} image needs {} bytes", width * height * 4);
        Image { width, height, rgba }
    }

    /// One colour everywhere.
    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Image {
        Image::new(width, height, rgba.repeat(width as usize * height as usize))
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The shared buffer, for handing to Rune's `Pixels` without a copy.
    pub fn shared(&self) -> Arc<[u8]> {
        self.rgba.clone()
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Reads a PNG of any colour type and bit depth.
    pub fn decode_png(bytes: &[u8]) -> Result<Image, png::DecodingError> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut buf)?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err(png::DecodingError::LimitsExceeded),
        };
        Ok(Image::new(info.width, info.height, rgba))
    }

    /// PNG bytes, 8-bit RGBA. `dpi` marks the physical size, as ImageIO does for Swift's
    /// `Exporter` (`None` = 72).
    pub fn encode_png(&self, dpi: Option<f64>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let per_metre = (dpi.unwrap_or(72.0) / 0.0254).round() as u32;
            encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: per_metre, yppu: per_metre, unit: png::Unit::Meter }));
            let mut writer = encoder.write_header().expect("PNG header into memory");
            writer.write_image_data(&self.rgba).expect("PNG data into memory");
        }
        out
    }

    /// Premultiplied, as the rasterizer (and CoreGraphics' bitmap contexts) hold pixels.
    pub(crate) fn to_pixmap(&self) -> Pixmap {
        let mut data = self.rgba.to_vec();
        for p in data.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
        Pixmap::from_vec(data, IntSize::from_wh(self.width, self.height).expect("non-empty image")).expect("sized buffer")
    }

    /// Straight alpha again.
    pub(crate) fn from_pixmap(pixmap: &Pixmap) -> Image {
        Image::new(pixmap.width(), pixmap.height(), demultiplied(pixmap.data()))
    }
}

/// Premultiplied RGBA bytes to straight alpha (CoreGraphics' rounding).
pub(crate) fn demultiplied(premultiplied: &[u8]) -> Vec<u8> {
    let mut out = premultiplied.to_vec();
    demultiply_in_place(&mut out);
    out
}

pub(crate) fn demultiply_in_place(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a == 0 {
            p[..3].fill(0);
        } else if a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

struct Entry {
    image: Image,
    premultiplied: Option<Arc<Pixmap>>,
}

#[derive(Default)]
struct Inner {
    images: HashMap<AssetId, Entry>,
    margins: HashMap<String, Rect>,
}

/// Asset id → picture (Swift `AssetStore`). Cheap to clone (clones share the store) and safe to
/// read from a render thread while the editor adds pictures.
#[derive(Clone, Default)]
pub struct Assets {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Assets({:?})", self.ids())
    }
}

impl Assets {
    pub fn new() -> Assets {
        Assets::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn insert(&self, id: impl Into<AssetId>, image: Image) {
        let mut inner = self.lock();
        inner.images.insert(id.into(), Entry { image, premultiplied: None });
        inner.margins.clear();
    }

    pub fn remove(&self, id: &str) {
        let mut inner = self.lock();
        inner.images.remove(id);
        inner.margins.clear();
    }

    pub fn image(&self, id: &str) -> Option<Image> {
        self.lock().images.get(id).map(|e| e.image.clone())
    }

    pub fn contains(&self, id: &str) -> bool {
        self.lock().images.contains_key(id)
    }

    /// Sorted.
    pub fn ids(&self) -> Vec<AssetId> {
        let mut ids: Vec<AssetId> = self.lock().images.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// The picture premultiplied, converted once.
    pub(crate) fn pixmap(&self, id: &str) -> Option<Arc<Pixmap>> {
        let image = {
            let inner = self.lock();
            let entry = inner.images.get(id)?;
            if let Some(p) = &entry.premultiplied {
                return Some(p.clone());
            }
            entry.image.clone()
        };
        let pixmap = Arc::new(image.to_pixmap());
        if let Some(entry) = self.lock().images.get_mut(id) {
            entry.premultiplied = Some(pixmap.clone());
        }
        Some(pixmap)
    }

    pub(crate) fn cached_margin(&self, key: String, compute: impl FnOnce() -> Rect) -> Rect {
        if let Some(hit) = self.lock().margins.get(&key) {
            return *hit;
        }
        let value = compute();
        self.lock().margins.insert(key, value);
        value
    }
}
