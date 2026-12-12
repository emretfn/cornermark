//! Windows: every launch, including a `cornermark-dev://` link, starts a new process. The first
//! one claims a named pipe (Rune's `single_instance`); later ones hand it their links and exit.

use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::windows_privacy::{self, ConsentStore, Device};

pub fn claim_instance(app_id: &str) -> bool {
    // The taskbar, Start, toasts and the login item group the app under its id, not the
    // executable's name. Before any window exists, as the API asks.
    let id = ::windows::core::HSTRING::from(app_id);
    // SAFETY: the HSTRING outlives the call, which copies it.
    if let Err(e) = unsafe { ::windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) } {
        eprintln!("cornermark: SetCurrentProcessExplicitAppUserModelID: {e}");
    }
    rune::set_app_id(app_id);
    rune::single_instance(app_id)
}

pub fn system_locale() -> Option<String> {
    use ::windows::Win32::Globalization::GetUserDefaultLocaleName;
    // LOCALE_NAME_MAX_LENGTH is 85 UTF-16 units, the terminating NUL included.
    let mut buffer = [0u16; 85];
    // SAFETY: the API writes at most `buffer.len()` units into the buffer it is given.
    let written = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    let len = usize::try_from(written).ok()?.checked_sub(1)?;
    String::from_utf16(&buffer[..len]).ok()
}

// Desktop apps need no screen or input permission on Windows.

pub fn screen_capture_allowed() -> bool {
    true
}

pub fn input_monitoring_allowed() -> bool {
    true
}

/// The privacy switches for `device`, read from the registry (read access only; never prompts).
fn consent(device: Device) -> ConsentStore {
    let key = format!(r"{}\{}", windows_privacy::CONSENT_STORE, device.capability());
    let string = |root: &windows_registry::Key, path: &str| root.open(path).and_then(|k| k.get_string("Value")).ok();
    ConsentStore {
        policy: LOCAL_MACHINE.open(windows_privacy::POLICY_KEY).and_then(|k| k.get_u32(device.policy_value())).ok(),
        machine: string(LOCAL_MACHINE, &key),
        user: string(CURRENT_USER, &key),
        desktop_apps: string(CURRENT_USER, &format!(r"{key}\NonPackaged")),
    }
}

pub fn microphone_access() -> super::DeviceAccess {
    windows_privacy::device_access(&consent(Device::Microphone))
}

pub fn camera_access() -> super::DeviceAccess {
    windows_privacy::device_access(&consent(Device::Camera))
}

/// `ms-settings:` links open the Settings app through the shell.
pub fn open_settings_link(url: &str) -> bool {
    std::process::Command::new("explorer.exe").arg(url).spawn().is_ok()
}

/// Whether the taskbar (and so the tray) is light: Settings › Personalization › Colors, "Choose
/// your default Windows mode" (`SystemUsesLightTheme`). Dark when unknown, Windows 11's default.
pub fn tray_is_light() -> bool {
    CURRENT_USER.open(PERSONALIZE).and_then(|k| k.get_u32("SystemUsesLightTheme")).is_ok_and(|v| v != 0)
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Waits on the Personalize key (`RegNotifyChangeKeyValue`, which blocks until a value in it is
/// written; no polling) and reports each change of the taskbar's mode.
pub fn watch_tray_theme(on_change: impl Fn(bool) + Send + 'static) {
    use ::windows::Win32::System::Registry::{HKEY, REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue};
    let spawned = std::thread::Builder::new().name("tray theme".into()).spawn(move || {
        // Opened here: a registry key handle is not Send.
        let Ok(key) = CURRENT_USER.open(PERSONALIZE) else { return };
        let mut light = tray_is_light();
        loop {
            // SAFETY: `key` is an open registry key owned by this thread for the whole loop.
            let waited = unsafe { RegNotifyChangeKeyValue(HKEY(key.as_raw()), false, REG_NOTIFY_CHANGE_LAST_SET, None, false) };
            if waited.is_err() {
                return;
            }
            let now = tray_is_light();
            if now != light {
                light = now;
                on_change(now);
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("cornermark: tray theme watch unavailable: {e}");
    }
}

/// The shell's folder chooser (`IFileOpenDialog` with `FOS_PICKFOLDERS`), modal to the app's
/// front window. It runs on the calling (UI) thread, whose modal loop keeps the app's windows
/// painting, as `NSOpenPanel.runModal` does on macOS; on a thread that is not single-threaded
/// COM it runs on a thread of its own and the caller waits.
pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    // SAFETY: balanced with CoUninitialize below when it succeeded (S_OK or S_FALSE).
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if init.is_err() {
        // RPC_E_CHANGED_MODE: this thread is multithreaded COM; the dialog wants an STA.
        let prompt = prompt.to_owned();
        return std::thread::spawn(move || pick_folder(&prompt)).join().ok().flatten();
    }
    let picked = show_folder_dialog(prompt, front_window());
    // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
    unsafe { CoUninitialize() };
    picked
}

/// The shell's save dialog (`IFileSaveDialog`), PNG or JPEG, on the same COM terms as
/// [`pick_folder`].
pub fn save_image_file(name: &str) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    // SAFETY: balanced with CoUninitialize below when it succeeded (S_OK or S_FALSE).
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if init.is_err() {
        let name = name.to_owned();
        return std::thread::spawn(move || save_image_file(&name)).join().ok().flatten();
    }
    let picked = show_save_dialog(name, &IMAGE_TYPES, "png", front_window());
    // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
    unsafe { CoUninitialize() };
    picked
}

const IMAGE_TYPES: [(&str, &str); 2] = [("PNG", "*.png"), ("JPEG", "*.jpg;*.jpeg")];

/// The save dialog for an image project: a folder named `….cornermark` (Windows has no packages).
pub fn save_project_file(name: &str) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    // SAFETY: balanced with CoUninitialize below when it succeeded (S_OK or S_FALSE).
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if init.is_err() {
        let name = name.to_owned();
        return std::thread::spawn(move || save_project_file(&name)).join().ok().flatten();
    }
    let picked = show_save_dialog(name, &[("Cornermark", "*.cornermark")], "cornermark", front_window());
    // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
    unsafe { CoUninitialize() };
    picked
}

/// A picture through WIC, in straight RGBA; every type Windows has a codec for (HEIC needs the
/// HEIF extension from the Store, as in Photos).
pub fn decode_image(bytes: &[u8]) -> Option<crate::DecodedImage> {
    use ::windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand,
    };
    use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use ::windows::Win32::UI::Shell::SHCreateMemStream;
    // SAFETY: balanced with CoUninitialize below when it succeeded; a thread already in another
    // apartment (RPC_E_CHANGED_MODE) keeps it, and WIC works in either.
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // SAFETY: COM is usable on this thread; every interface is released when dropped; the
    // stream copies `bytes`; CopyPixels writes at most `buffer.len()` bytes.
    let decoded = unsafe {
        (|| {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = SHCreateMemStream(Some(bytes))?;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut dpi_x, mut dpi_y) = (0.0f64, 0.0f64);
            let _ = frame.GetResolution(&mut dpi_x, &mut dpi_y);
            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
                .ok()?;
            let (mut width, mut height) = (0u32, 0u32);
            converter.GetSize(&mut width, &mut height).ok()?;
            let stride = width.checked_mul(4)?;
            let mut rgba = vec![0u8; usize::try_from(stride).ok()?.checked_mul(usize::try_from(height).ok()?)?];
            converter.CopyPixels(std::ptr::null(), stride, &mut rgba).ok()?;
            Some(crate::DecodedImage { width, height, rgba, dpi: if dpi_x > 0.0 { dpi_x } else { 72.0 } })
        })()
    };
    if init.is_ok() {
        // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
        unsafe { CoUninitialize() };
    }
    decoded
}

/// The shell's open dialog (`IFileOpenDialog`) for PNG and JPEG pictures, on the same COM terms
/// as [`pick_folder`].
pub fn open_image_file() -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    // SAFETY: balanced with CoUninitialize below when it succeeded (S_OK or S_FALSE).
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if init.is_err() {
        return std::thread::spawn(open_image_file).join().ok().flatten();
    }
    let picked = show_open_image_dialog(front_window());
    // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
    unsafe { CoUninitialize() };
    picked
}

fn show_open_image_dialog(owner: Option<::windows::Win32::Foundation::HWND>) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use ::windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use ::windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use ::windows::core::{HSTRING, PCWSTR};
    let (name, spec) = (HSTRING::from("PNG, JPEG"), HSTRING::from("*.png;*.jpg;*.jpeg"));
    let filters = [COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }];
    // SAFETY: COM is initialised on this thread (STA). The filter strings outlive the dialog
    // call; the path string the shell allocates is freed with CoTaskMemFree.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST).ok()?;
        dialog.SetFileTypes(&filters).ok()?;
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let out = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        out.map(std::path::PathBuf::from)
    }
}

/// The common colour dialog (`ChooseColorW`) on `rgba`; the alpha is kept.
pub fn pick_color(rgba: [f64; 4]) -> Option<[f64; 4]> {
    use ::windows::Win32::Foundation::COLORREF;
    use ::windows::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let initial = byte(rgba[0]) | (byte(rgba[1]) << 8) | (byte(rgba[2]) << 16);
    let mut custom = [COLORREF(0x00FF_FFFF); 16];
    let mut choose = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: front_window().unwrap_or_default(),
        rgbResult: COLORREF(initial),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: `choose` and the custom colours it points at live across the modal call.
    if !unsafe { ChooseColorW(&mut choose) }.as_bool() {
        return None;
    }
    let c = choose.rgbResult.0;
    let channel = |shift: u32| f64::from((c >> shift) & 0xFF) / 255.0;
    Some([channel(0), channel(8), channel(16), rgba[3]])
}

fn show_save_dialog(
    name: &str,
    types: &[(&str, &str)],
    extension: &str,
    owner: Option<::windows::Win32::Foundation::HWND>,
) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use ::windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use ::windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    use ::windows::core::{HSTRING, PCWSTR};
    let strings: Vec<(HSTRING, HSTRING)> = types.iter().map(|(n, s)| (HSTRING::from(*n), HSTRING::from(*s))).collect();
    let filters: Vec<COMDLG_FILTERSPEC> =
        strings.iter().map(|(n, s)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) }).collect();
    // SAFETY: COM is initialised on this thread (STA). The filter strings outlive the dialog
    // call; the path string the shell allocates is freed with CoTaskMemFree.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT).ok()?;
        dialog.SetFileTypes(&filters).ok()?;
        let _ = dialog.SetDefaultExtension(&HSTRING::from(extension));
        let _ = dialog.SetFileName(&HSTRING::from(name));
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let out = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        out.map(std::path::PathBuf::from)
    }
}

fn show_folder_dialog(prompt: &str, owner: Option<::windows::Win32::Foundation::HWND>) -> Option<std::path::PathBuf> {
    use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use ::windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use ::windows::core::HSTRING;
    // SAFETY: COM is initialised on this thread (STA). Every interface is used on it and released
    // when dropped; the path string the shell allocates is freed with CoTaskMemFree.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dialog.SetOkButtonLabel(&HSTRING::from(prompt));
        // Cancel comes back as ERROR_CANCELLED.
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(std::path::PathBuf::from)
    }
}

/// The foreground window when it is this process's (the Settings window whose button was
/// clicked), so the dialog is modal to it.
fn front_window() -> Option<::windows::Win32::Foundation::HWND> {
    use ::windows::Win32::System::Threading::GetCurrentProcessId;
    use ::windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain reads of window and process ids; the pid out-pointer is a local.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid == GetCurrentProcessId()).then_some(hwnd)
    }
}

pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    use ::windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use ::windows::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx};
    use ::windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    use ::windows::core::PCWSTR;
    // 100 ns ticks since 1601.
    let ticks = ((seconds + 11_644_473_600.0) * 10_000_000.0) as u64;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: both point at live values of the right types.
    if unsafe { FileTimeToSystemTime(&file, &mut time) }.is_err() {
        return super::iso_date(seconds);
    }
    if !utc {
        let mut local = SYSTEMTIME::default();
        // SAFETY: as above; no time zone argument means the system's.
        if unsafe { SystemTimeToTzSpecificLocalTime(None, &time, &mut local) }.is_ok() {
            time = local;
        }
    }
    // Windows names locales without BCP 47 extensions (`ar`, not `ar-u-nu-arab`).
    let name: Vec<u16> = locale.split("-u-").next().unwrap_or(locale).encode_utf16().chain(Some(0)).collect();
    let mut buffer = [0u16; 128];
    // SAFETY: `name` is NUL-terminated and outlives the call; the API writes at most `buffer.len()` units.
    let written =
        unsafe { GetDateFormatEx(PCWSTR(name.as_ptr()), DATE_LONGDATE, Some(&time), PCWSTR::null(), Some(&mut buffer), PCWSTR::null()) };
    match usize::try_from(written).ok().and_then(|n| n.checked_sub(1)) {
        Some(len) if len > 0 => String::from_utf16_lossy(&buffer[..len]),
        _ => super::iso_date(seconds),
    }
}

/// `seconds` after 1970 as a `SYSTEMTIME`, in the system's zone unless `utc`.
fn system_time(seconds: f64, utc: bool) -> Option<::windows::Win32::Foundation::SYSTEMTIME> {
    use ::windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use ::windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // 100 ns ticks since 1601.
    let ticks = ((seconds + 11_644_473_600.0) * 10_000_000.0).max(0.0) as u64;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: both point at live values of the right types.
    unsafe { FileTimeToSystemTime(&file, &mut time) }.ok()?;
    if !utc {
        let mut local = SYSTEMTIME::default();
        // SAFETY: as above; no time zone argument means the system's.
        if unsafe { SystemTimeToTzSpecificLocalTime(None, &time, &mut local) }.is_ok() {
            time = local;
        }
    }
    Some(time)
}

/// Windows has no date templates: the template's date part is written with a picture built from
/// it (`d MMM`, `d MMM yyyy`), and its time part in the user's time format for `locale`, with or
/// without seconds as the template asks. The user's calendar is the only one (see
/// docs/windows-deviations.md).
pub fn format_date(seconds: f64, template: &str, locale: &str, _user_calendar: bool, utc: bool) -> String {
    use ::windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use ::windows::core::PCWSTR;
    let Some(time) = system_time(seconds, utc) else { return super::iso_date(seconds) };
    let name: Vec<u16> = locale.split("-u-").next().unwrap_or(locale).encode_utf16().chain(Some(0)).collect();
    let has_year = template.contains('y');
    let has_day = template.contains('d');
    let has_time = template.contains('H') || template.contains('h') || template.contains('j');
    let mut parts = Vec::new();
    if has_day {
        let picture: Vec<u16> = (if has_year { "d MMM yyyy" } else { "d MMM" }).encode_utf16().chain(Some(0)).collect();
        let mut buffer = [0u16; 128];
        // SAFETY: both strings are NUL-terminated and outlive the call; the API writes at most `buffer.len()` units.
        let written = unsafe {
            GetDateFormatEx(
                PCWSTR(name.as_ptr()),
                Default::default(),
                Some(&time),
                PCWSTR(picture.as_ptr()),
                Some(&mut buffer),
                PCWSTR::null(),
            )
        };
        if let Some(len) = usize::try_from(written).ok().and_then(|n| n.checked_sub(1)) {
            parts.push(String::from_utf16_lossy(&buffer[..len]));
        }
    }
    if has_time {
        let flags = if template.contains('s') { Default::default() } else { TIME_NOSECONDS };
        let mut buffer = [0u16; 128];
        // SAFETY: as above.
        let written = unsafe { GetTimeFormatEx(PCWSTR(name.as_ptr()), flags, Some(&time), PCWSTR::null(), Some(&mut buffer)) };
        if let Some(len) = usize::try_from(written).ok().and_then(|n| n.checked_sub(1)) {
            parts.push(String::from_utf16_lossy(&buffer[..len]));
        }
    }
    if parts.is_empty() { super::iso_date(seconds) } else { parts.join(" ") }
}

pub fn local_time(seconds: i64) -> ([i32; 6], i64) {
    let fields = |t: ::windows::Win32::Foundation::SYSTEMTIME| [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond].map(i32::from);
    match (system_time(seconds as f64, true), system_time(seconds as f64, false)) {
        (Some(u), Some(l)) => {
            let (u, l) = (fields(u), fields(l));
            let secs = |f: [i32; 6]| super::days_from_civil(f[0], f[1], f[2]) * 86_400 + i64::from(f[3] * 3600 + f[4] * 60 + f[5]);
            (l, secs(l) - secs(u))
        }
        _ => (super::civil(seconds), 0),
    }
}

pub fn local_now() -> [i32; 6] {
    // SAFETY: fills and returns a plain struct; no pointers involved.
    let t = unsafe { ::windows::Win32::System::SystemInformation::GetLocalTime() };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond].map(i32::from)
}

/// Windows has no capture sound (Snipping Tool and Win+Print Screen play none).
pub fn play_capture_sound() {}

/// `GetCursorPos`, laid into global points with the displays.
pub fn pointer_location() -> Option<(f64, f64)> {
    screen::layout().point(screen::cursor()?)
}

/// Displays, windows and their pictures (DXGI duplication and Windows.Graphics.Capture).
pub mod screen;

pub fn swap_paths(_: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Windows needs no activation: the overlay takes the keys through Rune's `request_keys`, and
/// Windows gives the foreground back to the window under it when the overlay hides. What it does
/// need is the overlays on the virtual desktop in front ([`follow_current_desktop`]).
pub fn activate_app() -> Option<i32> {
    follow_current_desktop();
    None
}

pub fn reactivate_app(_pid: i32) {}

type EscapeHandler = Box<dyn Fn() + Send + Sync>;

static ESCAPE: std::sync::Mutex<Option<EscapeHandler>> = std::sync::Mutex::new(None);

/// A low-level keyboard hook (it observes, it never swallows a key); removed on drop.
pub struct KeyWatch(windows::Win32::UI::WindowsAndMessaging::HHOOK);

// SAFETY: an HHOOK is a plain handle; `UnhookWindowsHookEx` accepts it from any thread.
unsafe impl Send for KeyWatch {}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        // SAFETY: the hook came from `SetWindowsHookExW` and is removed once.
        let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::UnhookWindowsHookEx(self.0) };
        *ESCAPE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

unsafe extern "system" fn escape_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, HC_ACTION, KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_SYSKEYDOWN};
    if code == HC_ACTION as i32 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
        // SAFETY: for HC_ACTION, `lparam` points at the key's KBDLLHOOKSTRUCT.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // VK_ESCAPE.
        if key.vkCode == 0x1B
            && let Ok(guard) = ESCAPE.try_lock()
            && let Some(f) = guard.as_ref()
        {
            f();
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub fn watch_escape(on_escape: impl Fn() + Send + Sync + 'static) -> Option<KeyWatch> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowsHookExW, WH_KEYBOARD_LL};
    *ESCAPE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(on_escape));
    // SAFETY: the hook procedure is a plain function for the life of the process; the hook runs
    // on this thread's message loop (the UI thread's).
    let hook = unsafe {
        let module = GetModuleHandleW(None).ok()?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(escape_hook), Some(module.into()), 0).ok()?
    };
    Some(KeyWatch(hook))
}

/// The monitor under `GetCursorPos`: its frame and work area (without the taskbar).
pub fn pointer_screen() -> Option<([f64; 4], [f64; 4])> {
    screen::layout().screen(screen::cursor()?)
}

/// Moves this process's overlays (top-level tool windows) that live on another virtual desktop
/// to the one in front, through the shell's public `IVirtualDesktopManager`. Windows keeps a
/// window on the desktop it was first shown on, so a prewarmed overlay would otherwise open
/// out of sight after the user switched desktops. Windows has no public way to pin a window to
/// every desktop (the shell's own pinning API is private), so this runs each time one shows.
pub fn follow_current_desktop() {
    use ::windows::Win32::Foundation::{HWND, LPARAM};
    use ::windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use ::windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    use ::windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GWL_EXSTYLE, GetWindowLongW, IsWindowVisible, WS_EX_TOOLWINDOW};
    use ::windows::core::{BOOL, GUID};

    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` below, alive for the whole enumeration.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
        true.into()
    }
    // SAFETY: balanced below when it succeeded; on a thread already in another apartment COM
    // is usable as it is.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // SAFETY: COM objects used on this thread and released on drop; window handles are only read
    // or moved (MoveWindowToDesktop accepts only this process's windows).
    unsafe {
        if let Ok(manager) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) {
            let mut all: Vec<HWND> = Vec::new();
            let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
            let me = ::windows::Win32::System::Threading::GetCurrentProcessId();
            // The desktop in front: that of the frontmost visible window on it (EnumWindows walks
            // the z-order from the top). Windows shown on every desktop answer GUID_NULL.
            let current = all.iter().find_map(|&h| {
                (IsWindowVisible(h).as_bool() && manager.IsWindowOnCurrentVirtualDesktop(h).is_ok_and(|on| on.as_bool()))
                    .then(|| manager.GetWindowDesktopId(h).ok())
                    .flatten()
                    .filter(|id| *id != GUID::zeroed())
            });
            if let Some(current) = current {
                for &h in all.iter().filter(|&&h| screen::process_of(h) == me) {
                    let tool = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
                    if tool && manager.IsWindowOnCurrentVirtualDesktop(h).is_ok_and(|on| !on.as_bool()) {
                        let _ = manager.MoveWindowToDesktop(h, &current);
                    }
                }
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
    }
}

pub fn pointer_pixels() -> Option<(f64, f64)> {
    screen::cursor().map(|(x, y)| (f64::from(x), f64::from(y)))
}

/// No live stream on this system yet.
pub mod stream {
    use crate::screen::ScreenError;
    use crate::stream::{App, Filter, OnFrame, OnStop, StreamConfig, StreamTarget, Window, WindowGeometry};

    pub fn content() -> Result<(Vec<App>, Vec<Window>), ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn window_geometry(_id: u32) -> Result<WindowGeometry, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub enum Stream {}

    impl Stream {
        pub fn start(_: StreamTarget, _: StreamConfig, _: &Filter, _: OnFrame, _: OnStop) -> Result<Stream, ScreenError> {
            Err(ScreenError::Unsupported)
        }
        pub fn update_filter(&self, _: &Filter) -> Result<(), ScreenError> {
            match *self {}
        }
        pub fn stop(self) {
            match self {}
        }
    }
}

pub fn process_cpu_time() -> Option<std::time::Duration> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut exited, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the current process's pseudo handle and four writable FILETIMEs.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Some(std::time::Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
}

/// H.264 MP4 through Media Foundation.
pub mod audio;
pub mod input;
pub mod media;

pub mod text {
    use crate::text::{RecognizeError, Recognized};

    /// Windows' OCR arrives with W5.
    pub const AVAILABLE: bool = false;

    pub fn recognize(_width: u32, _height: u32, _rgba: &[u8]) -> Result<Recognized, RecognizeError> {
        Err(RecognizeError::Unsupported)
    }
}

/// No live camera on this system yet (W3 brings Windows' capture).
pub mod camera {
    use crate::camera::{CameraError, OnPicture};

    pub enum Stream {}

    impl Stream {
        pub fn start(_: u32, _: u32, _: OnPicture) -> Result<Stream, CameraError> {
            Err(CameraError::NoDevice)
        }
        pub fn stop(self) {
            match self {}
        }
    }

    pub fn sessions_opened() -> u32 {
        0
    }

    pub fn request_access(done: Box<dyn FnOnce(bool) + Send>) {
        done(crate::camera_access() == crate::DeviceAccess::Allowed);
    }

    pub fn requests() -> u32 {
        0
    }

    pub fn host_clock_ns() -> i64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
    }
}
