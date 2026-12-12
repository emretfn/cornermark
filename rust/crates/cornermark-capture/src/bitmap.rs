//! A picture in memory: 8-bit sRGB RGBA, straight alpha, top row first. Pixels are shared, so a
//! display's frozen picture can sit behind the overlay and feed the compositor without a copy.

use std::sync::Arc;

#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({}×{})", self.width, self.height)
    }
}

impl Bitmap {
    /// `rgba` must hold `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Bitmap {
        let rgba = rgba.into();
        assert_eq!(rgba.len(), width as usize * height as usize * 4, "a {width}×{height} bitmap needs {} bytes", width * height * 4);
        Bitmap { width, height, rgba }
    }

    /// Fully transparent.
    pub fn clear(width: u32, height: u32) -> Bitmap {
        Bitmap::new(width, height, vec![0u8; width as usize * height as usize * 4])
    }

    /// One colour everywhere.
    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Bitmap {
        Bitmap::new(width, height, rgba.repeat(width as usize * height as usize))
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

    /// The shared pixel buffer, for handing to a renderer without a copy.
    pub fn shared(&self) -> Arc<[u8]> {
        self.rgba.clone()
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// The pixels inside `x, y, w, h` (clipped to the bitmap), as a picture of their own.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Bitmap {
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        let (w, h) = (x1.saturating_sub(x), y1.saturating_sub(y));
        let mut out = Vec::with_capacity(w as usize * h as usize * 4);
        for row in y..y + h {
            let start = (row as usize * self.width as usize + x as usize) * 4;
            out.extend_from_slice(&self.rgba[start..start + w as usize * 4]);
        }
        Bitmap::new(w, h, out)
    }

    /// PNG bytes (8-bit RGBA).
    pub fn encode_png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("PNG header into memory");
            writer.write_image_data(&self.rgba).expect("PNG data into memory");
        }
        out
    }

    /// Decodes an 8-bit PNG (RGB, RGBA, gray or gray-alpha). `None` for anything else.
    pub fn decode_png(bytes: &[u8]) -> Option<Bitmap> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buf).ok()?;
        let buf = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => buf.to_vec(),
            png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return None,
        };
        Some(Bitmap::new(info.width, info.height, rgba))
    }
}
