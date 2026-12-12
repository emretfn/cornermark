//! The live screen stream for recordings on Windows (W3; the system side of Swift's
//! `StreamFrameSource`): Windows.Graphics.Capture of one window, whatever covers it, or of one
//! display, cut to the recorded area.
//!
//! - Frames stay on the GPU: the capture's frame pool lives on the recording device
//!   ([`super::gpu`]), each admitted frame is copied (or, at another size, drawn by the video
//!   processor) into a texture of its own, and that texture is what the Media Foundation encoder
//!   reads. Without the video processor a frame of another size is scaled in memory instead.
//! - Times are the frames' `SystemRelativeTime` (the performance counter, as the host clock
//!   [`super::audio::host_clock_ns`] reads it), so pictures, sound and camera share one clock.
//! - Frames are spaced as Swift's `minimumFrameInterval` spaces them ([`Pacer`]).
//! - A display stream keeps this process's windows out of the picture: each visible one gets
//!   `WDA_EXCLUDEFROMCAPTURE` while the stream runs (looked at again four times a second, so
//!   windows opened later are left out too), and its own affinity back when the stream stops. Windows
//!   cannot leave other processes' windows out, so [`content`] lists nothing else.
//! - The yellow capture border is turned off where Windows allows it (Windows 11).
//!
//! Desktop apps need no permission to capture the screen, so nothing here can open a prompt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use ::windows::Foundation::{TimeSpan, TypedEventHandler};
use ::windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use ::windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use ::windows::Graphics::DirectX::DirectXPixelFormat;
use ::windows::Graphics::SizeInt32;
use ::windows::Win32::Foundation::{HWND, RECT};
use ::windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use ::windows::Win32::Graphics::Dwm::DwmFlush;
use ::windows::Win32::Graphics::Dxgi::IDXGIDevice;
use ::windows::Win32::Graphics::Gdi::HMONITOR;
use ::windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use ::windows::Win32::UI::HiDpi::GetDpiForWindow;
use ::windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, GetWindowRect, IsWindow, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WINDOW_DISPLAY_AFFINITY,
};
use ::windows::core::Interface;

use super::gpu::{self, Gpu, Native, Scaler};
use super::screen::{DpiAware, com, frame_of, hwnd, interop, ltrb, monitors, own_windows};
use crate::media::{NativeFrame, Pixels};
use crate::screen::ScreenError;
use crate::stream::{App, Filter, OnFrame, OnStop, StreamConfig, StreamTarget, Window, WindowGeometry};
use crate::windows_record::{Pacer, place, source_pixels};
use crate::windows_screen::{Layout, handle, window_crop};

/// Frames the pool holds: one being read while the next is composed.
const BUFFERS: i32 = 2;

fn fail(what: &'static str) -> impl Fn(::windows::core::Error) -> String {
    move |e| format!("{what}: {e}")
}

fn other(what: &str, e: ::windows::core::Error) -> ScreenError {
    ScreenError::Other(format!("{what}: {e}"))
}

/// Windows can keep only this process's windows out of a capture, so no other application or
/// window is listed for the exclusion plan; the plan always leaves this process out.
pub fn content() -> Result<(Vec<App>, Vec<Window>), ScreenError> {
    Ok((Vec::new(), Vec::new()))
}

pub fn window_geometry(id: u32) -> Result<WindowGeometry, ScreenError> {
    let _dpi = DpiAware::enter();
    let hwnd = hwnd(id);
    // SAFETY: a plain check of a handle.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err(ScreenError::Other(format!("window {id} not found")));
    }
    let frame = frame_of(hwnd).ok_or_else(|| ScreenError::Other(format!("window {id} not found")))?;
    // SAFETY: a plain read of a live window.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
    Ok(WindowGeometry { frame: Layout::new(monitors()).rect(ltrb(frame)), scale })
}

/// Where a frame's picture is cut from.
#[derive(Clone, Copy)]
enum Cut {
    /// The window as seen (DWM's frame, without the invisible resize borders), read every frame.
    Window(isize),
    /// A display-local point rect (or all of it) at the display's scale.
    Display { rect: Option<[f64; 4]>, scale: f64 },
}

struct State {
    stopped: bool,
    failed: bool,
    pacer: Pacer,
    pool_size: SizeInt32,
    scaler: Option<Scaler>,
    /// The capture's textures took a video processor input view (else they are copied first).
    direct_input: bool,
}

struct Shared {
    state: Mutex<State>,
    on_frame: OnFrame,
    on_stop: OnStop,
    config: StreamConfig,
    cut: Cut,
    gpu: &'static Gpu,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ends the stream by itself, once, and says why (never while the state is locked: whoever
    /// hears it may stop the stream).
    fn end(&self, reason: String) {
        {
            let mut s = self.lock();
            if s.stopped || s.failed {
                return;
            }
            s.failed = true;
        }
        (self.on_stop)(reason);
    }

    fn crop(&self, content: (u32, u32)) -> [u32; 4] {
        match self.cut {
            Cut::Display { rect, scale } => source_pixels(rect, scale, content),
            Cut::Window(raw) => {
                let _dpi = DpiAware::enter();
                let hwnd = HWND(raw as *mut _);
                let mut window = RECT::default();
                // SAFETY: plain out-parameter; a closed window fails and the whole picture is kept.
                if unsafe { GetWindowRect(hwnd, &mut window) }.is_err() {
                    return [0, 0, content.0, content.1];
                }
                let window = ltrb(window);
                window_crop(window, frame_of(hwnd).map_or(window, ltrb), content.0, content.1)
            }
        }
    }

    /// The recording's picture of `frame`, or `None` when it is too soon or empty.
    fn picture(&self, s: &mut State, frame: &Direct3D11CaptureFrame) -> Result<Option<(Pixels, i64)>, String> {
        // 100 ns ticks of the performance counter, the host clock.
        let time = frame.SystemRelativeTime().map_err(fail("SystemRelativeTime"))?.Duration * 100;
        if !s.pacer.admit(time) {
            return Ok(None);
        }
        let content = frame.ContentSize().map_err(fail("ContentSize"))?;
        let content = (content.Width.max(0) as u32, content.Height.max(0) as u32);
        let crop = self.crop(content);
        if crop[2] == 0 || crop[3] == 0 {
            return Ok(None);
        }
        let surface = frame.Surface().map_err(fail("Surface"))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(fail("IDirect3DDxgiInterfaceAccess"))?;
        // SAFETY: the surface is a D3D11 texture on the recording device.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(fail("GetInterface"))?;
        let gpu = self.gpu;
        let size = (self.config.width, self.config.height);
        if (crop[2], crop[3]) == size {
            let own = gpu.texture(size.0, size.1).map_err(fail("CreateTexture2D"))?;
            gpu.copy(&own, &texture, crop);
            return Ok(Some((Pixels::Native(NativeFrame(Native::new(own, size.0, size.1))), time)));
        }
        if gpu.has_video() {
            match self.scaled(s, &texture, crop) {
                Ok(own) => return Ok(Some((Pixels::Native(NativeFrame(Native::new(own, size.0, size.1))), time))),
                Err(e) => {
                    eprintln!("cornermark: recording scaler: {e}; scaling in memory");
                    s.scaler = None;
                }
            }
        }
        let bgra = gpu.read(&texture, Some(content)).map_err(fail("read"))?;
        Ok(Some((Pixels::Bgra(place(&bgra, crop, size.0, size.1)), time)))
    }

    /// `crop` of `texture` drawn into a new frame-sized texture by the video processor.
    fn scaled(&self, s: &mut State, texture: &ID3D11Texture2D, crop: [u32; 4]) -> ::windows::core::Result<ID3D11Texture2D> {
        let gpu = self.gpu;
        let to = (self.config.width, self.config.height);
        let from = (crop[2], crop[3]);
        if !s.scaler.as_ref().is_some_and(|sc| sc.fits(from, to)) {
            s.scaler = Some(Scaler::new(gpu, from, to, self.config.fps)?);
        }
        let scaler = s.scaler.as_ref().expect("made above");
        let own = gpu.texture(to.0, to.1)?;
        if s.direct_input {
            match scaler.draw(gpu, texture, crop, &own) {
                Ok(()) => return Ok(own),
                // The capture's texture takes no input view: copy the cut first from now on.
                Err(_) => s.direct_input = false,
            }
        }
        let middle = gpu.texture(from.0, from.1)?;
        gpu.copy(&middle, texture, crop);
        scaler.draw(gpu, &middle, [0, 0, from.0, from.1], &own)?;
        Ok(own)
    }

    /// The frame pool has a frame: hand on the recording's picture of it.
    fn arrived(&self, pool: &Direct3D11CaptureFramePool, device: &IDirect3DDevice) {
        let mut s = self.lock();
        let Ok(frame) = pool.TryGetNextFrame() else { return };
        if s.stopped || s.failed {
            let _ = frame.Close();
            return;
        }
        let picture = self.picture(&mut s, &frame);
        let content = frame.ContentSize();
        let _ = frame.Close();
        // A window that changed size: the pool follows, or its frames would be cut or padded.
        if let Ok(size) = content
            && size != s.pool_size
            && size.Width > 0
            && size.Height > 0
            && pool.Recreate(device, DirectXPixelFormat::B8G8R8A8UIntNormalized, BUFFERS, size).is_ok()
        {
            s.pool_size = size;
        }
        match picture {
            // Delivered under the lock: once `stop` has taken it, no frame reaches the sink.
            Ok(Some((pixels, time))) => (self.on_frame)(pixels, time),
            Ok(None) => {}
            Err(why) => {
                drop(s);
                self.end(why);
            }
        }
    }
}

/// This process's windows kept out of a display stream, with the affinity each had before.
#[derive(Default)]
struct Excluded {
    changed: Vec<(isize, u32)>,
    excepted: Vec<u32>,
}

impl Excluded {
    /// Leaves out every visible window of this process not yet left out (and not excepted).
    fn refresh(&mut self) {
        let mut added = false;
        for hwnd in own_windows() {
            let raw = hwnd.0 as isize;
            if self.changed.iter().any(|(h, _)| *h == raw) || self.excepted.contains(&crate::windows_screen::id(raw)) {
                continue;
            }
            let mut affinity = 0u32;
            // SAFETY: windows of this process; plain out-parameter.
            unsafe {
                if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
                    && affinity != WDA_EXCLUDEFROMCAPTURE.0
                    && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok()
                {
                    self.changed.push((raw, affinity));
                    added = true;
                }
            }
        }
        if added {
            // The next composed frame is without them.
            // SAFETY: no arguments.
            let _ = unsafe { DwmFlush() };
        }
    }

    fn restore(&mut self) {
        for (raw, affinity) in self.changed.drain(..) {
            // SAFETY: the window's own earlier affinity back on it; a closed window just fails.
            let _ = unsafe { SetWindowDisplayAffinity(HWND(raw as *mut _), WINDOW_DISPLAY_AFFINITY(affinity)) };
        }
    }
}

/// The WinRT device the frame pool draws with, moved into the frame handler.
struct Device(IDirect3DDevice);
// SAFETY: a Direct3D device wrapper is agile and the device under it is multithread protected.
unsafe impl Send for Device {}

pub struct Stream {
    shared: Arc<Shared>,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    tokens: (i64, i64),
    excluded: Option<Arc<Mutex<Excluded>>>,
    refresh: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    halted: bool,
}

// SAFETY: the capture item, the free-threaded frame pool and its session are agile WinRT
// objects; the shared state is behind a mutex.
unsafe impl Send for Stream {}
// SAFETY: as above; `update_filter` only touches the mutex-guarded exclusion.
unsafe impl Sync for Stream {}

impl Stream {
    pub fn start(
        target: StreamTarget,
        config: StreamConfig,
        filter: &Filter,
        on_frame: OnFrame,
        on_stop: OnStop,
    ) -> Result<Stream, ScreenError> {
        let _dpi = DpiAware::enter();
        com();
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(ScreenError::Unsupported);
        }
        let gpu = gpu::shared().ok_or_else(|| ScreenError::Other("No Direct3D 11 device".into()))?;
        let (item, cut, display) = match target {
            StreamTarget::Window(id) => {
                let hwnd = hwnd(id);
                // SAFETY: a plain check of a handle.
                if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                    return Err(ScreenError::Other("The window is no longer available".into()));
                }
                // SAFETY: a live window handle.
                let item: GraphicsCaptureItem = unsafe { interop()?.CreateForWindow(hwnd) }.map_err(|e| other("CreateForWindow", e))?;
                (item, Cut::Window(hwnd.0 as isize), false)
            }
            StreamTarget::Display { id, source_rect } => {
                let raw = handle(id);
                let monitor = monitors().into_iter().find(|m| m.handle == raw).ok_or(ScreenError::NoDisplay)?;
                let scale = if monitor.dpi == 0 { 1.0 } else { f64::from(monitor.dpi) / 96.0 };
                // SAFETY: a live monitor handle.
                let item: GraphicsCaptureItem =
                    unsafe { interop()?.CreateForMonitor(HMONITOR(raw as *mut _)) }.map_err(|e| other("CreateForMonitor", e))?;
                (item, Cut::Display { rect: source_rect, scale }, true)
            }
        };
        // SAFETY: the recording device is alive for the process; WinRT wraps it for the pool.
        let device: IDirect3DDevice = unsafe {
            let dxgi: IDXGIDevice = gpu.device.cast().map_err(|e| other("IDXGIDevice", e))?;
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi)
                .and_then(|d| d.cast())
                .map_err(|e| other("CreateDirect3D11DeviceFromDXGIDevice", e))?
        };
        let size = item.Size().map_err(|e| other("Size", e))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, BUFFERS, size)
            .map_err(|e| other("CreateFreeThreaded", e))?;
        let session = pool.CreateCaptureSession(&item).map_err(|e| other("CreateCaptureSession", e))?;
        // Older Windows has none of these switches; the stream still works without them.
        let _ = session.SetIsCursorCaptureEnabled(config.shows_cursor);
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: (0.92e7 / f64::from(config.fps.max(1))) as i64 });
        let excluded = display.then(|| {
            let mut e = Excluded { excepted: filter.excepted_windows.clone(), ..Excluded::default() };
            e.refresh();
            Arc::new(Mutex::new(e))
        });
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                stopped: false,
                failed: false,
                pacer: Pacer::new(config.fps),
                pool_size: size,
                scaler: None,
                direct_input: true,
            }),
            on_frame,
            on_stop,
            config,
            cut,
            gpu,
        });
        let (frames, pool_device) = (shared.clone(), Device(device));
        let arrived = pool
            .FrameArrived(&TypedEventHandler::new(move |pool: ::windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                let whole = &pool_device;
                if let Ok(pool) = pool.ok() {
                    frames.arrived(pool, &whole.0);
                }
                Ok(())
            }))
            .map_err(|e| other("FrameArrived", e))?;
        let ended = shared.clone();
        let closed = item
            .Closed(&TypedEventHandler::new(move |_, _| {
                ended.end(if display { "The display was disconnected" } else { "The window closed" }.into());
                Ok(())
            }))
            .map_err(|e| other("Closed", e))?;
        let mut stream =
            Stream { shared, item, pool, session, tokens: (arrived, closed), excluded: excluded.clone(), refresh: None, halted: false };
        stream.session.StartCapture().map_err(|e| other("StartCapture", e))?;
        if let Some(excluded) = excluded {
            let running = Arc::new(AtomicBool::new(true));
            let keep = running.clone();
            let handle = std::thread::spawn(move || {
                while keep.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(250));
                    if keep.load(Ordering::SeqCst) {
                        excluded.lock().unwrap_or_else(|e| e.into_inner()).refresh();
                    }
                }
            });
            stream.refresh = Some((running, handle));
        } else if let Cut::Window(raw) = stream.shared.cut {
            // Graphics Capture's Closed event does not always come for a window that goes (CI's
            // runner never sends it), so the window itself is watched too; `end` says it once.
            let running = Arc::new(AtomicBool::new(true));
            let (keep, watched) = (running.clone(), stream.shared.clone());
            let handle = std::thread::spawn(move || {
                while keep.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(100));
                    // SAFETY: a plain check of a handle, which may be gone.
                    if keep.load(Ordering::SeqCst) && !unsafe { IsWindow(Some(HWND(raw as *mut _))) }.as_bool() {
                        watched.end("The window closed".into());
                        return;
                    }
                }
            });
            stream.refresh = Some((running, handle));
        }
        Ok(stream)
    }

    pub fn update_filter(&self, filter: &Filter) -> Result<(), ScreenError> {
        if let Some(excluded) = &self.excluded {
            let mut e = excluded.lock().unwrap_or_else(|e| e.into_inner());
            e.excepted = filter.excepted_windows.clone();
            e.refresh();
        }
        Ok(())
    }

    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        if std::mem::replace(&mut self.halted, true) {
            return;
        }
        // Taking the lock waits for a frame being handed on; none follows.
        self.shared.lock().stopped = true;
        let _ = self.pool.RemoveFrameArrived(self.tokens.0);
        let _ = self.item.RemoveClosed(self.tokens.1);
        let _ = self.session.Close();
        let _ = self.pool.Close();
        if let Some((running, handle)) = self.refresh.take() {
            running.store(false, Ordering::SeqCst);
            let _ = handle.join();
        }
        if let Some(excluded) = self.excluded.take() {
            excluded.lock().unwrap_or_else(|e| e.into_inner()).restore();
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.halt();
    }
}
