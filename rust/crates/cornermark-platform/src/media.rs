//! The Media boundary's system side: H.264 in MP4 with the system's own encoder and decoder
//! (macOS: AVAssetWriter/AVAssetReader over VideoToolbox; Windows: the Media Foundation sink
//! writer and source reader). No ffmpeg.
//!
//! Pictures reach the encoder as [`Pixels`]: either 8-bit BGRA rows in memory (a synthetic
//! source, a compositor's read-back), or a [`NativeFrame`] the system already holds (macOS: the
//! `CVPixelBuffer` ScreenCaptureKit delivered), which goes to the encoder without a copy.
//!
//! Times are nanoseconds on the video's timeline; the first frame of a file is at 0.

use std::path::Path;
use std::sync::Arc;

/// 8-bit BGRA (premultiplied, opaque for screen pictures), top row first. `stride` bytes per row.
#[derive(Clone, PartialEq, Eq)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub data: Arc<[u8]>,
}

impl BgraFrame {
    /// A picture whose rows are packed (`stride = width × 4`).
    pub fn packed(width: u32, height: u32, data: impl Into<Arc<[u8]>>) -> BgraFrame {
        let data = data.into();
        assert_eq!(data.len(), width as usize * height as usize * 4, "packed BGRA needs width × height × 4 bytes");
        BgraFrame { width, height, stride: width as usize * 4, data }
    }

    /// `[b, g, r, a]` at `(x, y)`.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = y as usize * self.stride + x as usize * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }
}

impl std::fmt::Debug for BgraFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BgraFrame({}x{})", self.width, self.height)
    }
}

/// A picture the system holds (macOS: a retained `CVPixelBuffer`). Cloning retains it again.
#[derive(Clone)]
pub struct NativeFrame(pub(crate) super::os::media::Native);

impl NativeFrame {
    pub fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    /// A copy of its pixels in memory.
    pub fn to_bgra(&self) -> BgraFrame {
        self.0.to_bgra()
    }
}

impl std::fmt::Debug for NativeFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (w, h) = self.size();
        write!(f, "NativeFrame({w}x{h})")
    }
}

/// One picture for the encoder.
#[derive(Clone, Debug)]
pub enum Pixels {
    Bgra(BgraFrame),
    Native(NativeFrame),
}

impl Pixels {
    pub fn size(&self) -> (u32, u32) {
        match self {
            Pixels::Bgra(b) => (b.width, b.height),
            Pixels::Native(n) => n.size(),
        }
    }

    pub fn to_bgra(&self) -> BgraFrame {
        match self {
            Pixels::Bgra(b) => b.clone(),
            Pixels::Native(n) => n.to_bgra(),
        }
    }
}

/// How a video is encoded (Swift `RecordingWriter`'s output settings): H.264 High, BT.709 colour,
/// a key frame at least every two seconds, no frame reordering.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSettings {
    /// Even, like every H.264 frame.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Average bits a second.
    pub bit_rate: u64,
    /// Pictures arrive at the pace of the screen and cannot wait (AVFoundation
    /// `expectsMediaDataInRealTime`).
    pub real_time: bool,
    /// Close a fragment this often, so a file cut off by a crash stays readable up to its last
    /// fragment (Swift: 1 s). `None` writes a plain file only.
    pub fragment_seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaError {
    /// No encoder or decoder on this system.
    Unsupported,
    Failed(String),
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MediaError::Unsupported => f.write_str("unsupported"),
            MediaError::Failed(m) => f.write_str(m),
        }
    }
}

/// An H.264 MP4 being written. Use it from one thread at a time; it may move between threads.
pub struct Mp4Writer(super::os::media::Writer);

impl Mp4Writer {
    /// Starts a file at `path`, replacing one already there.
    pub fn create(path: &Path, settings: &VideoSettings) -> Result<Mp4Writer, MediaError> {
        super::os::media::Writer::create(path, settings).map(Mp4Writer)
    }

    /// Whether the encoder takes another picture now. A real-time writer drops a picture it is
    /// not ready for; an offline one waits.
    pub fn is_ready(&self) -> bool {
        self.0.is_ready()
    }

    /// Appends one picture at `time_ns`, which must be later than the last one. A picture of
    /// another size is scaled by the system.
    pub fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), MediaError> {
        self.0.append(pixels, time_ns)
    }

    /// Writes the end of the file and waits for it. `end_ns` is where the last picture ends.
    pub fn finish(self, end_ns: i64) -> Result<(), MediaError> {
        self.0.finish(end_ns)
    }

    /// Stops writing and deletes the file.
    pub fn cancel(self) {
        self.0.cancel()
    }
}

/// What a video file holds, as read back by the system's decoder.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// Every decoded picture's presentation time, in order.
    pub frame_times_ns: Vec<i64>,
    /// The video track's duration.
    pub duration_ns: i64,
    /// The frame rate the file states for its video track (AVFoundation's `nominalFrameRate`,
    /// Media Foundation's `MF_MT_FRAME_RATE`); 0 when it states none.
    pub nominal_fps: f64,
}

/// Decodes the first video track of `path`, handing each picture and its time to `each`.
pub fn read_video(path: &Path, each: &mut dyn FnMut(i64, &BgraFrame)) -> Result<VideoInfo, MediaError> {
    super::os::media::read_video(path, 0, &mut |t, f| {
        each(t, f);
        true
    })
}

/// Decodes `path`'s video track from `start_ns` on, handing each picture and its time to `each`
/// until it answers false (the video editor's reader). Pictures may begin a little before
/// `start_ns`, at the key frame the decoder starts from. `VideoInfo.frame_times_ns` lists only
/// the pictures handed over.
pub fn read_video_from(path: &Path, start_ns: i64, each: &mut dyn FnMut(i64, &BgraFrame) -> bool) -> Result<VideoInfo, MediaError> {
    super::os::media::read_video(path, start_ns, each)
}

/// The size and duration of `path`'s video track, decoding one picture (a GIF needs the length
/// before its frames).
pub fn video_info(path: &Path) -> Result<VideoInfo, MediaError> {
    super::os::media::read_video(path, 0, &mut |_, _| false)
}

/// Copies the pictures of `input` as they are into a new, complete `output` (Swift
/// `RecordingRecovery`'s passthrough export): a file cut off after its last one-second fragment
/// becomes one any player reads (Windows: its whole fragments are copied through Media
/// Foundation; a file without fragments is complete when it opens, and is copied as it is).
pub fn remux(input: &Path, output: &Path) -> Result<(), MediaError> {
    if !input.exists() {
        return Err(MediaError::Failed(format!("{} does not exist", input.display())));
    }
    let _ = std::fs::remove_file(output);
    super::os::audio::remux(input, output)
}

/// The first picture of `path`'s video track, decoding nothing after it (a recording's poster).
pub fn first_frame(path: &Path) -> Result<BgraFrame, MediaError> {
    let mut first = None;
    super::os::media::read_video(path, 0, &mut |_, f| {
        first = Some(f.clone());
        false
    })?;
    first.ok_or_else(|| MediaError::Failed("No picture".into()))
}
