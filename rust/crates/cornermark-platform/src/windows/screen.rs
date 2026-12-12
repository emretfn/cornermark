//! Still pictures of the Windows screen (Swift `ScreenCaptureKitSource`'s counterpart).
//!
//! - Displays: DXGI desktop duplication of the display's output (the frame is already composed
//!   when the duplication starts, and duplication never draws the capture border), falling back
//!   to Windows.Graphics.Capture when duplication is refused (rotated display, another adapter,
//!   too many duplications, secure desktop). Why: learnings/W2.md in the port notes.
//! - Windows: Windows.Graphics.Capture of that one window, whatever covers it, with the yellow
//!   border off (Windows 11; Windows 10 cannot turn it off) and no cursor.
//!
//! Desktop apps need no permission to capture, so nothing here can open a prompt. Every call
//! reads the desktop as Per-Monitor-V2 (`DpiAware`), so pixels are physical pixels whatever the
//! calling thread or process says; [`Layout`] turns them into Cornermark's global points.
//! Display captures leave this process's windows out: the overlays already carry
//! `WDA_EXCLUDEFROMCAPTURE` (Rune's `exclude_from_capture`); every other own window gets it for
//! the length of the capture ([`OwnWindowsExcluded`]), as Swift's filter leaves every window of
//! the app out.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use ::windows::Foundation::TypedEventHandler;
use ::windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use ::windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use ::windows::Graphics::DirectX::DirectXPixelFormat;
use ::windows::Win32::Foundation::{CloseHandle, HMODULE, HWND, LPARAM, POINT, RECT};
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use ::windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use ::windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmFlush, DwmGetWindowAttribute};
use ::windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
};
use ::windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter, IDXGIDevice, IDXGIFactory1, IDXGIOutput1, IDXGIOutput5,
    IDXGIOutputDuplication, IDXGIResource,
};
use ::windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use ::windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use ::windows::Win32::System::Com::CoIncrementMTAUsage;
use ::windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use ::windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use ::windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use ::windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetWindowDisplayAffinity, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    WINDOW_DISPLAY_AFFINITY, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use ::windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};

use crate::screen::{Display, Image, ScreenError, Window};
use crate::windows_screen::{Layout, Monitor, WindowFacts, handle, id, listed_layer, rgba_from_bgra, window_crop};

/// How long a first frame may take before the capture counts as failed.
const TIMEOUT: Duration = Duration::from_secs(5);

/// Reads the desktop in physical pixels on this thread until dropped (Rune does the same for
/// its display reads): a test process or a thread that is not DPI aware would see scaled values.
pub(super) struct DpiAware(DPI_AWARENESS_CONTEXT);

impl DpiAware {
    pub(super) fn enter() -> DpiAware {
        // SAFETY: a predefined context handle; the previous one is restored on drop.
        DpiAware(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for DpiAware {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: restores the context `enter` replaced, on the same thread.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

fn other(what: &str, e: ::windows::core::Error) -> ScreenError {
    ScreenError::Other(format!("{what}: {e}"))
}

pub(super) fn ltrb(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

pub(super) fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` below, alive for the whole enumeration.
        unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) }.push(monitor);
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut handles as *mut _ as isize)) };
    handles
        .into_iter()
        .filter_map(|h| {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            // SAFETY: `info` is a live MONITORINFO with its size set.
            if !unsafe { GetMonitorInfoW(h, &mut info) }.as_bool() {
                return None;
            }
            let (mut x, mut y) = (0u32, 0u32);
            // SAFETY: plain out-parameters.
            let dpi = if unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok() && x > 0 { x } else { 96 };
            Some(Monitor {
                handle: h.0 as isize,
                rect: ltrb(info.rcMonitor),
                work: ltrb(info.rcWork),
                dpi,
                // MONITORINFOF_PRIMARY
                primary: info.dwFlags & 1 != 0,
            })
        })
        .collect()
}

/// The displays as they are now, in global points.
pub fn layout() -> Layout {
    let _dpi = DpiAware::enter();
    Layout::new(monitors())
}

pub fn displays() -> Result<Vec<Display>, ScreenError> {
    let displays = layout().displays();
    if displays.is_empty() { Err(ScreenError::NoDisplay) } else { Ok(displays) }
}

pub fn shared_display_count() -> Result<usize, ScreenError> {
    displays().map(|d| d.len())
}

/// The pointer in desktop pixels.
pub fn cursor() -> Option<(i32, i32)> {
    let _dpi = DpiAware::enter();
    let mut p = POINT::default();
    // SAFETY: plain out-parameter.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// WinRT and COM from any thread: the capture runs on worker threads that never initialised
/// COM. Keeps the process's multithreaded apartment alive for good, once.
pub(super) fn com() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: no arguments; the cookie is never released on purpose (process lifetime).
        if let Err(e) = unsafe { CoIncrementMTAUsage() } {
            eprintln!("cornermark: CoIncrementMTAUsage: {e}");
        }
    });
}

/// A D3D11 device and its immediate context, made once per adapter and kept: making one costs
/// tens of milliseconds, and the scrolling capture pictures the display every 0.15 s.
struct Cached {
    adapter: Option<i64>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

// SAFETY: D3D11 devices are free-threaded; the immediate context is not, so it is only used
// while `DEVICES` is locked.
unsafe impl Send for Cached {}

static DEVICES: std::sync::Mutex<Vec<Cached>> = std::sync::Mutex::new(Vec::new());

/// Runs `f` with the device for `adapter` (the default hardware adapter for `None`), holding the
/// cache's lock so one capture at a time uses a context. A failure forgets the device, in case it
/// was lost (driver update, GPU reset).
fn with_device<T>(
    adapter: Option<&IDXGIAdapter>,
    f: impl FnOnce(&ID3D11Device, &ID3D11DeviceContext) -> Result<T, ScreenError>,
) -> Result<T, ScreenError> {
    // SAFETY: a plain description read of a live adapter.
    let key = adapter
        .and_then(|a| unsafe { a.GetDesc() }.ok())
        .map(|d| (i64::from(d.AdapterLuid.HighPart) << 32) | i64::from(d.AdapterLuid.LowPart));
    let mut cache = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let index = match cache.iter().position(|c| c.adapter == key) {
        Some(i) => i,
        None => {
            let (device, context) = device(adapter)?;
            cache.push(Cached { adapter: key, device, context });
            cache.len() - 1
        }
    };
    let result = f(&cache[index].device, &cache[index].context);
    if result.is_err() {
        cache.remove(index);
    }
    result
}

fn device(adapter: Option<&IDXGIAdapter>) -> Result<(ID3D11Device, ID3D11DeviceContext), ScreenError> {
    let (mut device, mut context) = (None, None);
    let driver = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
    // SAFETY: out-parameters for the device and its immediate context.
    unsafe {
        D3D11CreateDevice(
            adapter,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|e| other("D3D11CreateDevice", e))?;
    match (device, context) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(ScreenError::Other("D3D11CreateDevice gave no device".into())),
    }
}

/// A BGRA texture's pixels (at most `limit` of them) as opaque RGBA, through a staging copy.
fn read(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
    limit: Option<(u32, u32)>,
) -> Result<Image, ScreenError> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: fills `desc`.
    unsafe { texture.GetDesc(&mut desc) };
    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
        return Err(ScreenError::Other(format!("Unexpected pixel format {}", desc.Format.0)));
    }
    let (width, height) = limit.map_or((desc.Width, desc.Height), |(w, h)| (w.min(desc.Width), h.min(desc.Height)));
    if width == 0 || height == 0 {
        return Err(ScreenError::Other("The capture is empty".into()));
    }
    let staging_desc = D3D11_TEXTURE2D_DESC {
        Width: desc.Width,
        Height: desc.Height,
        MipLevels: 1,
        ArraySize: 1,
        Format: desc.Format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut staging = None;
    // SAFETY: a valid description; the texture comes back in `staging`.
    unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }.map_err(|e| other("CreateTexture2D", e))?;
    let staging = staging.ok_or_else(|| ScreenError::Other("No staging texture".into()))?;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: both textures are alive and alike; the map is undone before returning, and the
    // slice covers exactly the mapped rows.
    unsafe {
        context.CopyResource(&staging, texture);
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| other("Map", e))?;
        let pitch = mapped.RowPitch as usize;
        let bytes = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * height as usize);
        let rgba = rgba_from_bgra(bytes, pitch, width as usize, height as usize);
        context.Unmap(&staging, 0);
        Ok(Image { width, height, rgba })
    }
}

/// The display through DXGI desktop duplication: the output's current, composed desktop image.
fn duplicate(monitor: HMONITOR) -> Result<Image, ScreenError> {
    // SAFETY: every DXGI/D3D object is a COM reference used on this thread and released on drop;
    // the acquired frame is released before the duplication goes away.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| other("CreateDXGIFactory1", e))?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                let Ok(desc) = output.GetDesc() else { continue };
                if desc.Monitor != monitor {
                    continue;
                }
                if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED {
                    // Duplication hands over the unrotated scan-out; Graphics Capture rotates.
                    return Err(ScreenError::Other("The display is rotated".into()));
                }
                let adapter: IDXGIAdapter = adapter.cast().map_err(|e| other("IDXGIAdapter", e))?;
                return with_device(Some(&adapter), |device, context| {
                    let duplication: IDXGIOutputDuplication = match output.cast::<IDXGIOutput5>() {
                        Ok(o5) => o5.DuplicateOutput1(device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]),
                        Err(_) => output.cast::<IDXGIOutput1>().and_then(|o1| o1.DuplicateOutput(device)),
                    }
                    .map_err(|e| other("DuplicateOutput", e))?;
                    let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                    let mut resource: Option<IDXGIResource> = None;
                    duplication
                        .AcquireNextFrame(TIMEOUT.as_millis() as u32, &mut info, &mut resource)
                        .map_err(|e| other("AcquireNextFrame", e))?;
                    let image = resource
                        .ok_or_else(|| ScreenError::Other("No desktop image".into()))
                        .and_then(|r| r.cast::<ID3D11Texture2D>().map_err(|e| other("ID3D11Texture2D", e)))
                        .and_then(|texture| read(device, context, &texture, None));
                    let _ = duplication.ReleaseFrame();
                    image
                });
            }
        }
    }
    Err(ScreenError::Other("No output shows this display".into()))
}

/// One frame of `item` through Windows.Graphics.Capture.
fn graphics_capture(item: &GraphicsCaptureItem) -> Result<Image, ScreenError> {
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err(ScreenError::Unsupported);
    }
    with_device(None, |device, context| {
        // SAFETY: the D3D device is alive; WinRT wraps it for the frame pool.
        let direct3d: IDirect3DDevice = unsafe {
            let dxgi: IDXGIDevice = device.cast().map_err(|e| other("IDXGIDevice", e))?;
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi)
                .and_then(|d| d.cast())
                .map_err(|e| other("CreateDirect3D11DeviceFromDXGIDevice", e))?
        };
        let size = item.Size().map_err(|e| other("Size", e))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&direct3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, size)
            .map_err(|e| other("CreateFreeThreaded", e))?;
        let session = pool.CreateCaptureSession(item).map_err(|e| other("CreateCaptureSession", e))?;
        // Windows 10 before 2004 / 20348 has neither switch; the capture still works.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        let (tx, rx) = mpsc::channel();
        let token = pool
            .FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = tx.send(());
                Ok(())
            }))
            .map_err(|e| other("FrameArrived", e))?;
        let result = session.StartCapture().map_err(|e| other("StartCapture", e)).and_then(|()| {
            rx.recv_timeout(TIMEOUT).map_err(|_| ScreenError::Other("No frame arrived".into()))?;
            let frame = pool.TryGetNextFrame().map_err(|e| other("TryGetNextFrame", e))?;
            let content = frame.ContentSize().map_err(|e| other("ContentSize", e))?;
            let surface = frame.Surface().map_err(|e| other("Surface", e))?;
            let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|e| other("IDirect3DDxgiInterfaceAccess", e))?;
            // SAFETY: the surface is a D3D11 texture on `device`.
            let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(|e| other("GetInterface", e))?;
            let image = read(device, context, &texture, Some((content.Width.max(0) as u32, content.Height.max(0) as u32)));
            let _ = frame.Close();
            image
        });
        let _ = pool.RemoveFrameArrived(token);
        let _ = session.Close();
        let _ = pool.Close();
        result
    })
}

pub(super) fn interop() -> Result<IGraphicsCaptureItemInterop, ScreenError> {
    com();
    ::windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(|e| other("GraphicsCaptureItem", e))
}

/// This process's visible top-level windows.
pub(super) fn own_windows() -> Vec<HWND> {
    // SAFETY: a plain read.
    let pid = unsafe { GetCurrentProcessId() };
    top_level().into_iter().filter(|&h| process_of(h) == pid && unsafe { IsWindowVisible(h) }.as_bool()).collect()
}

/// Keeps this process's windows out of display captures while alive: each visible one that does
/// not already exclude itself gets `WDA_EXCLUDEFROMCAPTURE`, and its own affinity back on drop.
struct OwnWindowsExcluded(Vec<(HWND, WINDOW_DISPLAY_AFFINITY)>);

impl OwnWindowsExcluded {
    fn new() -> OwnWindowsExcluded {
        let mut changed = Vec::new();
        for hwnd in own_windows() {
            let mut affinity = 0u32;
            // SAFETY: windows of this process; plain out-parameter.
            unsafe {
                if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
                    && affinity != WDA_EXCLUDEFROMCAPTURE.0
                    && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok()
                {
                    changed.push((hwnd, WINDOW_DISPLAY_AFFINITY(affinity)));
                }
            }
        }
        if !changed.is_empty() {
            // Wait for the desktop to be composed without them.
            // SAFETY: no arguments.
            let _ = unsafe { DwmFlush() };
        }
        OwnWindowsExcluded(changed)
    }
}

impl Drop for OwnWindowsExcluded {
    fn drop(&mut self) {
        for (hwnd, affinity) in self.0.drain(..) {
            // SAFETY: the window's own earlier affinity, back on it.
            let _ = unsafe { SetWindowDisplayAffinity(hwnd, affinity) };
        }
    }
}

pub fn capture_display(id: u32, _width: u32, _height: u32) -> Result<Image, ScreenError> {
    let _dpi = DpiAware::enter();
    let target = handle(id);
    if !monitors().iter().any(|m| m.handle == target) {
        return Err(ScreenError::NoDisplay);
    }
    let monitor = HMONITOR(target as *mut _);
    let _hidden = OwnWindowsExcluded::new();
    duplicate(monitor).or_else(|why| {
        eprintln!("cornermark: desktop duplication: {why:?}; using Graphics Capture");
        // SAFETY: a live monitor handle.
        let item: GraphicsCaptureItem = unsafe { interop()?.CreateForMonitor(monitor) }.map_err(|e| other("CreateForMonitor", e))?;
        graphics_capture(&item)
    })
}

pub(super) fn hwnd(id: u32) -> HWND {
    HWND(handle(id) as *mut _)
}

/// DWM's frame bounds (the window as seen, without the invisible resize borders), else its rect.
pub(super) fn frame_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is the attribute's type and size.
    let dwm = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect as *mut _ as *mut _, size_of::<RECT>() as u32) };
    // SAFETY: plain out-parameter.
    if dwm.is_ok() || unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() { Some(rect) } else { None }
}

pub fn capture_window(id: u32, _include_shadow: bool) -> Result<Image, ScreenError> {
    let _dpi = DpiAware::enter();
    let hwnd = hwnd(id);
    // SAFETY: a plain check of a handle.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err(ScreenError::Other("The window is no longer available".into()));
    }
    // SAFETY: a live window handle.
    let item: GraphicsCaptureItem = unsafe { interop()?.CreateForWindow(hwnd) }.map_err(|e| other("CreateForWindow", e))?;
    let image = graphics_capture(&item)?;
    let mut window = RECT::default();
    // SAFETY: plain out-parameter.
    let window = if unsafe { GetWindowRect(hwnd, &mut window) }.is_ok() { ltrb(window) } else { return Ok(image) };
    let frame = frame_of(hwnd).map_or(window, ltrb);
    Ok(crop(&image, window_crop(window, frame, image.width, image.height)))
}

fn crop(image: &Image, [x, y, w, h]: [u32; 4]) -> Image {
    if [x, y, w, h] == [0, 0, image.width, image.height] || w == 0 || h == 0 {
        return image.clone();
    }
    let stride = image.width as usize * 4;
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y as usize..(y + h) as usize {
        let start = row * stride + x as usize * 4;
        rgba.extend_from_slice(&image.rgba[start..start + w as usize * 4]);
    }
    Image { width: w, height: h, rgba }
}

/// Top-level windows, front to back (`EnumWindows` walks the z-order from the top).
fn top_level() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` below, alive for the whole enumeration.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
        true.into()
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `list`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize)) };
    list
}

pub fn process_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain out-parameter.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn text(read: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut buffer = [0u16; 512];
    let n = read(&mut buffer).clamp(0, buffer.len() as i32) as usize;
    String::from_utf16_lossy(&buffer[..n])
}

fn facts(hwnd: HWND, frame: [i32; 4]) -> WindowFacts {
    let mut cloaked = 0u32;
    // SAFETY: plain reads of a window enumerated just now; `cloaked` is the attribute's type.
    unsafe {
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        WindowFacts {
            visible: IsWindowVisible(hwnd).as_bool(),
            cloaked: cloaked != 0,
            minimized: IsIconic(hwnd).as_bool(),
            tool_window: ex & WS_EX_TOOLWINDOW.0 != 0,
            app_window: ex & WS_EX_APPWINDOW.0 != 0,
            no_activate: ex & WS_EX_NOACTIVATE.0 != 0,
            class_name: text(|b| GetClassNameW(hwnd, b)),
            size: (frame[2] - frame[0], frame[3] - frame[1]),
        }
    }
}

/// The executable behind a process.
fn image_path(pid: u32) -> Option<Vec<u16>> {
    // SAFETY: the handle is closed below; the buffer's length goes in and comes back out.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| {
            buffer.truncate(len as usize);
            buffer
        })
    }
}

/// An executable's "File description" (`Notepad`, `Google Chrome`), the name Task Manager shows.
fn description(path: &[u16]) -> Option<String> {
    let path: Vec<u16> = path.iter().copied().chain(Some(0)).collect();
    let path = PCWSTR(path.as_ptr());
    // SAFETY: `data` holds the whole version block; the strings VerQueryValueW points at live
    // inside it and are copied out before it drops.
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |sub: &str| -> Option<(*const u16, usize)> {
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(sub), &mut ptr, &mut len)
                .as_bool()
                .then_some((ptr as *const u16, len as usize))
        };
        let (translations, bytes) = query(r"\VarFileInfo\Translation")?;
        let pairs = std::slice::from_raw_parts(translations, bytes / 2);
        let mut keys: Vec<String> = pairs.as_chunks::<2>().0.iter().map(|p| format!("{:04x}{:04x}", p[0], p[1])).collect();
        keys.push("040904b0".into());
        keys.iter().find_map(|key| {
            let (ptr, chars) = query(&format!(r"\StringFileInfo\{key}\FileDescription"))?;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, chars));
            let s = s.trim_end_matches('\0').trim().to_owned();
            (!s.is_empty()).then_some(s)
        })
    }
}

fn app_name(pid: u32) -> String {
    let Some(path) = image_path(pid) else { return String::new() };
    let path_string = String::from_utf16_lossy(&path);
    let stem = std::path::Path::new(&path_string).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    description(&path).unwrap_or(stem)
}

pub fn windows() -> Result<Vec<Window>, ScreenError> {
    let _dpi = DpiAware::enter();
    let layout = Layout::new(monitors());
    // SAFETY: a plain read.
    let me = unsafe { GetCurrentProcessId() };
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut list = Vec::new();
    for hwnd in top_level() {
        let Some(frame) = frame_of(hwnd).map(ltrb) else { continue };
        let facts = facts(hwnd, frame);
        let Some(layer) = listed_layer(&facts) else { continue };
        let pid = process_of(hwnd);
        // SAFETY: reads the title of a window enumerated just now.
        let title = text(|b| unsafe { GetWindowTextW(hwnd, b) });
        let mut app = names.entry(pid).or_insert_with(|| app_name(pid)).clone();
        // Store apps all run in the frame host; their window title names them.
        if facts.class_name == "ApplicationFrameWindow" && !title.is_empty() {
            app = title.clone();
        }
        list.push(Window { id: id(hwnd.0 as isize), title, app_name: app, frame: layout.rect(frame), layer, own: pid == me });
    }
    Ok(list)
}

/// A plain window of this process for tests: four coloured quadrants (top-left, top-right,
/// bottom-left, bottom-right), on a thread of its own with its own message loop. Closed on drop.
pub mod test_window {
    use std::sync::mpsc;

    use ::windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use ::windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT, UpdateWindow};
    use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use ::windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
        SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_PAINT, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use ::windows::core::w;

    /// `[r, g, b]` per quadrant.
    pub const COLOURS: [[u8; 3]; 4] = [[230, 40, 40], [40, 200, 60], [40, 80, 230], [240, 200, 30]];

    pub struct TestWindow {
        pub id: u32,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    unsafe extern "system" fn proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: standard window procedure work on the window it was called for.
        unsafe {
            match message {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut ps);
                    let mut client = RECT::default();
                    let _ = GetClientRect(hwnd, &mut client);
                    let (mx, my) = (client.right / 2, client.bottom / 2);
                    let quads =
                        [[0, 0, mx, my], [mx, 0, client.right, my], [0, my, mx, client.bottom], [mx, my, client.right, client.bottom]];
                    for (q, [r, g, b]) in quads.iter().zip(COLOURS) {
                        let brush = CreateSolidBrush(COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16));
                        FillRect(dc, &RECT { left: q[0], top: q[1], right: q[2], bottom: q[3] }, brush);
                        let _ = DeleteObject(brush.into());
                    }
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, message, wparam, lparam),
            }
        }
    }

    impl TestWindow {
        /// Opens it `width × height` pixels at `(x, y)` on the desktop, titled `title`, without
        /// taking the focus.
        pub fn open(title: &str, x: i32, y: i32, width: i32, height: i32) -> Option<TestWindow> {
            let (tx, rx) = mpsc::channel();
            let title = ::windows::core::HSTRING::from(title);
            let thread = std::thread::spawn(move || {
                let _dpi = super::DpiAware::enter();
                // SAFETY: a window class and window owned by this thread, with a message loop
                // that runs until the window is destroyed.
                unsafe {
                    let Ok(module) = GetModuleHandleW(None) else { return tx.send(None).unwrap_or(()) };
                    let class = WNDCLASSW {
                        lpfnWndProc: Some(proc),
                        hInstance: module.into(),
                        lpszClassName: w!("CornermarkTestWindow"),
                        ..Default::default()
                    };
                    RegisterClassW(&class);
                    let Ok(hwnd) = CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        w!("CornermarkTestWindow"),
                        &title,
                        WS_OVERLAPPEDWINDOW,
                        x,
                        y,
                        width,
                        height,
                        None,
                        None,
                        Some(module.into()),
                        None,
                    ) else {
                        return tx.send(None).unwrap_or(());
                    };
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let _ = UpdateWindow(hwnd);
                    let _ = tx.send(Some(super::id(hwnd.0 as isize)));
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            });
            let id = rx.recv().ok().flatten()?;
            Some(TestWindow { id, thread: Some(thread) })
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: asks the window's own thread to close it; WM_CLOSE → DestroyWindow → quit.
            let _ = unsafe { PostMessageW(Some(super::hwnd(self.id)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}
