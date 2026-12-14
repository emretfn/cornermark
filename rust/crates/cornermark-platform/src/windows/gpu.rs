//! The GPU side of recording on Windows (W3): one D3D11 device the screen stream, the frame
//! scaler and the Media Foundation encoder share, so a screen frame goes from
//! Windows.Graphics.Capture to the H.264 encoder without coming back to memory.
//!
//! - The device is made once (default hardware adapter, BGRA and video support) and kept for the
//!   process; it is multithread protected, because the capture's thread pool, the recorder's
//!   writer thread and Media Foundation's own threads all use its immediate context.
//! - [`Native`] is one recorded frame: a texture of its own at the recording's size, made from
//!   the capture's frame by a GPU copy (same size) or the D3D11 video processor (scaled, fitted,
//!   black around). [`Native::to_bgra`] copies it to memory when a compositor needs the pixels
//!   (camera bubble, click marks), the encoder never does.
//! - Without video support (the GPU-less CI runner has only the Basic Render Driver), frames are
//!   scaled in memory instead and reach the encoder as BGRA, as before W3.

use std::sync::OnceLock;

use ::windows::Win32::Foundation::{HMODULE, RECT};
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use ::windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_COLOR,
    D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
};
use ::windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use ::windows::core::Interface;

use crate::media::BgraFrame;
use crate::windows_record::fit;

/// The shared device. Its context is used under the device's own multithread lock.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    /// The video processor's interfaces, when the driver has them.
    video: Option<(ID3D11VideoDevice, ID3D11VideoContext)>,
}

// SAFETY: D3D11 devices are free-threaded, and the device is multithread protected, so the
// immediate context serialises its callers.
unsafe impl Send for Gpu {}
// SAFETY: as above.
unsafe impl Sync for Gpu {}

fn create(flags: D3D11_CREATE_DEVICE_FLAG) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: out-parameters for the device and its immediate context.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .ok()?;
    Some((device?, context?))
}

/// The process's recording device, made on first use; `None` when Direct3D 11 cannot be used.
pub fn shared() -> Option<&'static Gpu> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    GPU.get_or_init(|| {
        let (device, context) = create(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
            .or_else(|| create(D3D11_CREATE_DEVICE_BGRA_SUPPORT))
            .or_else(|| {
                eprintln!("cornermark: no Direct3D 11 device for recording");
                None
            })?;
        // SAFETY: a plain switch on a device made here.
        if let Ok(m) = device.cast::<ID3D11Multithread>() {
            let _ = unsafe { m.SetMultithreadProtected(true) };
        }
        let video = device.cast::<ID3D11VideoDevice>().ok().zip(context.cast::<ID3D11VideoContext>().ok());
        Some(Gpu { device, context, video })
    })
    .as_ref()
}

impl Gpu {
    /// Whether frames can be scaled on the GPU (and so stay there).
    pub fn has_video(&self) -> bool {
        self.video.is_some()
    }

    /// A BGRA texture the video processor can draw into and the encoder can read.
    pub fn texture(&self, width: u32, height: u32) -> windows::core::Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: a valid description; the texture comes back in `texture`.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture)) }?;
        texture.ok_or_else(|| windows::core::Error::from(::windows::Win32::Foundation::E_FAIL))
    }

    /// Copies `[x, y, w, h]` of `source` to the top-left of `target`.
    pub fn copy(&self, target: &ID3D11Texture2D, source: &ID3D11Texture2D, [x, y, w, h]: [u32; 4]) {
        let region = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
        // SAFETY: both textures live on this device; the box lies inside `source` (the caller
        // clamps it) and the copy lands inside `target`.
        unsafe { self.context.CopySubresourceRegion(target, 0, 0, 0, 0, source, 0, Some(&region)) };
    }

    /// `texture`'s pixels (at most `limit` of them) in memory, as packed opaque BGRA.
    pub fn read(&self, texture: &ID3D11Texture2D, limit: Option<(u32, u32)>) -> windows::core::Result<BgraFrame> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills `desc`.
        unsafe { texture.GetDesc(&mut desc) };
        let (width, height) = limit.map_or((desc.Width, desc.Height), |(w, h)| (w.min(desc.Width), h.min(desc.Height)));
        let staging_desc = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut staging = None;
        // SAFETY: a valid description; the texture comes back in `staging`.
        unsafe { self.device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }?;
        let staging = staging.ok_or_else(|| windows::core::Error::from(::windows::Win32::Foundation::E_FAIL))?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let row = width as usize * 4;
        let mut out = vec![0u8; row * height as usize];
        // SAFETY: both textures are alike and alive; each copied row lies inside the mapping
        // (`RowPitch` ≥ the texture's row), which is undone before returning.
        unsafe {
            self.context.CopyResource(&staging, texture);
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            for y in 0..height as usize {
                std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(y * pitch), out.as_mut_ptr().add(y * row), row);
            }
            self.context.Unmap(&staging, 0);
        }
        // The desktop leaves alpha undefined; recorded pictures are opaque.
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(BgraFrame::packed(width, height, out))
    }
}

/// One recorded frame held on the GPU: a texture of its own, never written again.
#[derive(Clone)]
pub struct Native {
    texture: ID3D11Texture2D,
    width: u32,
    height: u32,
}

// SAFETY: the texture is never written after it is made; the device it belongs to is
// multithread protected, so reading it back from any thread is serialised.
unsafe impl Send for Native {}
// SAFETY: as above.
unsafe impl Sync for Native {}

impl Native {
    pub fn new(texture: ID3D11Texture2D, width: u32, height: u32) -> Native {
        Native { texture, width, height }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    pub fn to_bgra(&self) -> BgraFrame {
        shared()
            .and_then(|gpu| gpu.read(&self.texture, None).ok())
            .unwrap_or_else(|| BgraFrame::packed(self.width, self.height, vec![0u8; self.width as usize * self.height as usize * 4]))
    }
}

fn rect([x, y, w, h]: [u32; 4]) -> RECT {
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

/// Draws part of one texture into a frame of another size on the GPU, keeping its shape (the
/// D3D11 video processor). Made again when the source or frame size changes.
pub struct Scaler {
    from: (u32, u32),
    to: (u32, u32),
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

// SAFETY: used by one stream under its lock; the device is multithread protected.
unsafe impl Send for Scaler {}

impl Scaler {
    pub fn new(gpu: &Gpu, from: (u32, u32), to: (u32, u32), fps: u32) -> windows::core::Result<Scaler> {
        let (video, _) = gpu.video.as_ref().ok_or_else(|| windows::core::Error::from(::windows::Win32::Foundation::E_NOTIMPL))?;
        let rate = DXGI_RATIONAL { Numerator: fps.max(1), Denominator: 1 };
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: to.0,
            OutputHeight: to.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        // SAFETY: video processor objects made from a valid description on this device.
        unsafe {
            let enumerator = video.CreateVideoProcessorEnumerator(&desc)?;
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;
            Ok(Scaler { from, to, enumerator, processor })
        }
    }

    pub fn fits(&self, from: (u32, u32), to: (u32, u32)) -> bool {
        self.from == from && self.to == to
    }

    /// Draws `crop` of `source` into all of `target`, fitted and centred, black around it.
    pub fn draw(&self, gpu: &Gpu, source: &ID3D11Texture2D, crop: [u32; 4], target: &ID3D11Texture2D) -> windows::core::Result<()> {
        let (video, context) = gpu.video.as_ref().ok_or_else(|| windows::core::Error::from(::windows::Win32::Foundation::E_NOTIMPL))?;
        let placed = fit((crop[2], crop[3]), self.to);
        let input_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
        };
        let output_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let black =
            D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } } };
        // SAFETY: views of textures on this device, made with this processor's enumerator; the
        // stream description's input view is released by hand after the blit (ManuallyDrop).
        unsafe {
            let mut input: Option<ID3D11VideoProcessorInputView> = None;
            video.CreateVideoProcessorInputView(source, &self.enumerator, &input_desc, Some(&mut input))?;
            let mut output: Option<ID3D11VideoProcessorOutputView> = None;
            video.CreateVideoProcessorOutputView(target, &self.enumerator, &output_desc, Some(&mut output))?;
            let output = output.ok_or_else(|| windows::core::Error::from(::windows::Win32::Foundation::E_FAIL))?;
            context.VideoProcessorSetStreamFrameFormat(&self.processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&rect(crop)));
            context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&rect(placed)));
            context.VideoProcessorSetOutputTargetRect(&self.processor, true, Some(&rect([0, 0, self.to.0, self.to.1])));
            context.VideoProcessorSetOutputBackgroundColor(&self.processor, false, &black);
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(input),
                ..Default::default()
            };
            let blit = context.VideoProcessorBlt(&self.processor, &output, 0, std::slice::from_ref(&stream));
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            blit
        }
    }
}
