# Windows deviations

Every place the Windows build of the Rust port does something the macOS app does not, on purpose, for the maintainer
to approve (spec [#64], "Deviations document"; finished in [W6]). Each row is one behavior: what macOS does, what
Windows does, and why. The Tickets column links the tickets that built or changed the behavior.

Kinds:

- **Convention**: Windows has its own way of doing this, and the app follows it.
- **Platform**: macOS has something Windows lacks (or the reverse), so the app does what Windows allows.
- **Untested**: written and checked in CI or by pure tests, but never run on a real Windows desktop. These are not
  rows of their own: every one is an item in the [acceptance checklist](#acceptance-checklist-never-run-on-real-windows)
  below, so the maintainer can walk through them on a Windows machine.

Open questions the maintainer has to answer (wording, a security gap, settings that do nothing) are under
[Maintainer decisions](#maintainer-decisions). Things this review found that look like bugs are under
[Known issues](#known-issues).

## Convention

| Area | macOS | Windows | Why | Tickets |
| --- | --- | --- | --- | --- |
| Tray item clicks | Either mouse button on the menu bar item opens the menu panel; there is no menu. | A left click opens the menu panel; a right click opens a menu with Quit Cornermark. | Tray apps on Windows open their main surface on a left click and a context menu on a right click. | [S1] |
| Menu panel placement | Under the menu bar item, right edges level. | Beside the tray icon on whichever edge the taskbar is, kept inside the work area. | The taskbar can sit on any edge; there is no menu bar to hang from. | [S1] |
| Tray icon colour | A template image the menu bar tints. | White on a dark taskbar, black on a light one, redrawn when the Windows mode changes (the record mark keeps its colour). | Windows draws tray icons as they are; it has no template images. | [W1] |
| Update label | "Update" / "Updating…" beside the menu bar icon; VoiceOver reads "{name}, update available". | The tray tooltip reads "{name}, update available" while an update waits. | Windows draws no text beside tray icons. | [M2] |
| Recording time on the item | The recording's length (or Cleaning up voice…) beside the menu bar icon, with the record or pause mark. | The record or pause mark only; the tooltip reads "{name}, {status}". | Windows draws no text beside tray icons. | [R2], [V5] |
| Settings and data folder | `~/Library/Application Support/<name>/` holds `settings.json`, `editor.json`, `History` and `Unfinished Recordings` (the Swift app's files, unchanged). | `%APPDATA%\<name>\`, the same files; a recording's location in the history index is written `file:///C:/…`. A `~` in a stored path means `%USERPROFILE%`. | Roaming app data is where Windows desktop apps keep settings. | [S2], [C8], [R7] |
| Open at login | A login item (`SMAppService`). | A value under `HKCU\…\CurrentVersion\Run` (Rune's login item). The uninstaller removes it. | The per-user Run key is how Windows starts apps at sign-in; Settings > Apps > Startup lists it. | [S2], [W1] |
| Install and uninstall | A DMG; the app is dragged to Applications. | An NSIS setup per user, no administrator rights: `%LOCALAPPDATA%\Programs\<name>`, a Start menu shortcut and a Settings > Apps entry. Uninstalling removes the app, its registrations, login item and notification registration, and keeps the settings. Not code-signed. | Windows apps install with a setup program; per user so no UAC prompt (as Pano does). Unsigned per the spec. | [W1] |
| Files opened with the app | The bundle declares PNG, JPEG, HEIC and MP4/QuickTime as Alternate handler. | Open With entries for `.png .jpg .jpeg .heic .mp4 .mov` (`OpenWithProgids`), never the default app. Windows starts the app with the file as an argument; the running app gets it through the single-instance pipe. | Open With is the Windows form of an Alternate handler. | [W1] |
| Global shortcut keys | Carbon key codes, US key positions; ⌘ is Command. | The same stored keys, registered with `RegisterHotKey` by US key position; ⌘ is the Windows key. Labels read Ctrl/Alt/Shift/Win joined by `+`. | Windows has no Command key; settings stay shared with macOS. | [S3] |
| Global shortcut already taken | "Not working: Taken by another app or macOS". | "Not working: Registration failed (error 1409)" (`ERROR_HOTKEY_ALREADY_REGISTERED`). | The macOS message names macOS and the catalogs have no Windows wording (see [Maintainer decisions](#maintainer-decisions)). | [S3] |
| In-app shortcuts | ⌘ shortcuts (⌘S, ⇧⌘S, ⌘Z…), ⌘-click to add a History tile to the selection, ⌥ and ⌥⌘ with an arrow to trim a clip's start and end. | Ctrl takes ⌘'s place (Ctrl+S, Ctrl+Shift+S, Ctrl+Z, Ctrl-click, Alt and Ctrl+Alt with an arrow); Alt takes Option's. | Windows has no Command or Option key; Ctrl and Alt are their usual stand-ins. | [E4], [C8], [V2] |
| Video editor full-screen preview | ⌃⌘F turns the full-screen preview on and off. | F11. Esc and the button work on both. | F11 is Windows' full-screen key; Ctrl+Command does not exist there. | [V2] |
| Quick Access swipe direction | A card follows the fingers: the swipe reads the natural-scrolling setting per event. | The card follows the touchpad's scroll delta as Windows delivers it; the precision touchpad's scroll-direction setting is not read. | Not verified on a Windows touchpad; reading the setting needs hands-on checking. | [C2] |
| Reduce Motion | A closing Quick Access card only fades when Reduce Motion is on (`accessibilityDisplayShouldReduceMotion`). | The card only fades when "Animation effects" is off (`SPI_GETCLIENTAREAANIMATION`), Windows' own reduce-motion switch. | Not verified on Windows hands-on. | [C2] |
| Pins: fade by scrolling | Option-scroll over a pin changes its opacity. | Alt-scroll. | Windows has no Option key. | [C7] |
| Keystroke badge labels | Menu glyphs: `⇧⌘4`, `⌃⌥A`; Shift or Option with a special key `⇧↩`. | Windows words joined by `+`: `Ctrl+Shift+4`, `Win+D`, `Shift+↩`; Ctrl+Alt that typed a character is AltGr and shows the character typed. Special keys keep their glyphs (↩ ⇥ ⌫ ← …). | Windows names modifiers in words; the glyphs are a Mac convention. | [R5] |
| What's New dates | The version's date in the system formatter's long style, in the interface language, with the user's calendar. | `GetDateFormatEx(DATE_LONGDATE)` for the interface language, in Windows' own long-date wording. | The Windows formatter has its own long-date patterns. | [M2] |
| History and menu panel dates | A tile's and a recent capture's date from the system formatter's templates (`HH:mm:ss`, `d MMM HH:mm`, …), in the interface language. | The same parts in Windows' date and time pictures for the interface language (`GetDateFormatEx` with `d MMM` / `d MMM yyyy`, `GetTimeFormatEx`), in the user's calendar only. | Windows has no template formatter; the pictures are its equivalent. | [C8] |
| Display points | One point space spans the displays; each display is its pixels ÷ its scale. | The displays are laid out the way they touch in pixels, the primary at the origin, each neighbour beside it at its own scale (as Chromium does). A display touching no other keeps its pixels ÷ its scale. | Windows has no shared point space when displays have mixed scales; this layout leaves no gap or overlap when dragging across displays. | [W2] |
| Window list | ScreenCaptureKit's on-screen windows at the normal level, front to back. | `EnumWindows`, front to back: visible, not minimised, not cloaked (on another virtual desktop), not the taskbar or desktop; tool windows and no-activate popups count as floating unless they ask for a taskbar button. The app name is the executable's file description (Task Manager's name); store apps take their window title. | These are the windows Alt+Tab and Task Manager show. | [W2] |
| Recording a window that is resized | ScreenCaptureKit scales the window into the frame size the recording started with. | The window is fitted into the starting frame, keeping its shape, centred with black around it. | Windows.Graphics.Capture hands over the window at its new size; fitting keeps the video's size fixed. | [W3] |
| Installing an update | The new app is unpacked beside the running one, checked against its code signature and swapped in, then reopened. | The setup's minisign signature is checked against the key the app is built with; the setup runs silently (`/S /R`) and the app exits; the setup closes any copy still running, installs over it and reopens the app. The release page opens if the download or its signature fails. | No code signature on Windows (spec); a running exe cannot be replaced, so the setup does the swap. | [M3] |
| Text recognition language | Vision detects the language itself, asked for Turkish and US English first. | Windows.Media.Ocr reads one language at a time: the user's own languages (Settings > Time & language) when Windows has OCR for one, else Turkish, else US English, else any it has. Text in a language with no OCR pack installed may lose its accents or come back wrong. | Windows OCR has no automatic language; the user's profile languages are its equivalent. | [W5] |

## Platform

| Area | macOS | Windows | Why | Tickets |
| --- | --- | --- | --- | --- |
| Dev build badge | "DEV" beside the menu bar icon. | The tooltip reads "Cornermark Dev"; the amber icon shows in Explorer, Start and Settings > Apps. | Windows draws no text beside tray icons. | [W1] |
| URL actions: file paths | `open?path=`, `edit-recording?path=` and `record/test-window?editor=` take a path starting with `/` or a `file://` URL. | Also a drive or UNC path (`C:\…`, `file:///C:/…`). Image and video types are judged by file extension, using the list macOS gives for `public.image` and MP4/QuickTime. | Windows paths start with a drive or `\\`; Windows has no uniform type identifiers. | [S4] |
| URL scheme registration | The bundle declares the scheme. | The installer registers it under `HKCU\Software\Classes\<scheme>` (`"<exe>" "%1"`). | Windows registers schemes in the registry. | [S4], [W1] |
| Permission status | Screen Recording, Input Monitoring, microphone and camera status read from the system; macOS asks the first time. | Screen and input need no permission and read Allowed. Microphone and camera read the privacy switches (group policy, the device-wide and user switches, "Let desktop apps access"): Not allowed when any is off, else Allowed. There is never a "not asked" state or a prompt; Open System Settings opens `ms-settings:privacy-microphone` / `privacy-webcam`. | Windows never asks a desktop app; access is a switch in Settings. | [S2], [W1], [R3] |
| Video project folders | `.cornermarkvideo` is a package Finder opens with the app. | A plain folder: Explorer opens it as a folder, since Windows associates no extension with a folder. The installer adds a folder verb, "Open in Cornermark" (English), shown only on folders named `*.cornermarkvideo` (`Directory\shell` with `AppliesTo`), which opens the project in the app. Save As writes the folder through the shell's save dialog. | Windows has no packages. | [W1], [V2] |
| Editor image projects | Save Project (⇧⌘S) writes a `.cornermark` package. | Save Project (Ctrl+Shift+S) writes a folder named `….cornermark`; the save dialog filters `*.cornermark`. | Windows has no packages. | [E4] |
| Importing the Swift app's data | The first launch reads the Swift app's preferences once (settings, editor favourites and presets) and keeps its history folder. | Nothing to import. | There was never a Swift app on Windows. | [M1] |
| Capture sound | "Grab" (or the alert sound) after a capture when Play a sound is on. | No sound; the Play a sound setting is hidden. | Windows has no capture sound (Snipping Tool and Win+Print Screen play none). | [C1], [W2] |
| Display and window capture | ScreenCaptureKit pictures every display and window, leaving Cornermark's own windows out. | Displays through DXGI desktop duplication (Windows.Graphics.Capture when duplication is refused, e.g. a rotated display); windows through Windows.Graphics.Capture with the yellow border off and no cursor. Cornermark's windows get `WDA_EXCLUDEFROMCAPTURE` during each display capture. Overlay panes open on every display (by `HMONITOR`). | DXGI gives the already-composed desktop with no wait and no border; only Windows.Graphics.Capture pictures one window under others. Windows 10 cannot turn the yellow border off. | [C1], [W2] |
| Window shadow in window captures | Included unless turned off (or Option is held). | Never: the setting is hidden and Option does nothing. Windows 11's rounded corners come out square and opaque. | Windows.Graphics.Capture draws no shadow, as Snipping Tool's window snips have none. | [W2] |
| Escape from any app | An `NSEvent` global monitor while the overlay or countdown is up, only when Accessibility is trusted (read, never asked). | A low-level keyboard hook (`WH_KEYBOARD_LL`) while the overlay or countdown is up. It observes Escape and passes it on. | Windows needs no permission for a low-level hook. | [C3] |
| Activation around a capture | The app activates when the overlay opens and gives the focus back to the previous app when the capture is cancelled. | Nothing activates: the overlay takes keys through Rune's `request_keys`, and Windows returns the foreground to the window under it. | Windows restricts stealing the foreground; it is not needed for keys. | [C1], [C3] |
| HUD placement | 18% of the way up the visible frame of the pointer's display. | The same, from the work area of the monitor under the pointer. | The work area is Windows' visible frame. | [C3], [W2] |
| Overlays and virtual desktops | Overlay panels join every Space and full-screen app. | Before the capture overlay, the HUD, the menu panel and the recording bar show, Cornermark's tool windows on another desktop move to the one in front (`IVirtualDesktopManager.MoveWindowToDesktop`). A Quick Access card or a pin already up stays on its desktop when the user switches. | Windows keeps a window on the desktop it was first shown on and has no public API to pin one to every desktop. | [W2], [C7] |
| Pins | A floating (level 3) non-activating panel on every Space. | A topmost tool window (`WS_EX_NOACTIVATE`) that takes keys when clicked; Lock Mode makes it click-through (`WS_EX_TRANSPARENT`). It stays on the virtual desktop it opened on. | Windows has no window levels or all-desktop windows. | [C7] |
| Recording an area or a window | ScreenCaptureKit streams the area, leaving Cornermark's own windows out. | Windows.Graphics.Capture streams the display (cut to the area) or the window, at most one frame every 0.92 / fps s like Swift's stream, the yellow border off where Windows allows it. Frames stay on the GPU (the D3D11 video processor scales them); without one (Basic Render Driver) frames are scaled in memory. The control bar, countdown and dimming open on the area's display. | Windows.Graphics.Capture is Windows' screen stream. | [R1], [W3] |
| Recording: Cornermark's windows | The stream's filter leaves every Cornermark window out of this recording only. | During a display recording each visible Cornermark window (checked four times a second) gets `WDA_EXCLUDEFROMCAPTURE`, so other apps' screen sharing does not see it either until the recording stops. | Windows can only keep a process's own windows out of every capture at once. | [W3] |
| Recording: Hide notifications | Notification Center's banners stay on screen but out of the video. | Toasts are recorded; the setting is hidden. | Windows cannot keep another process's windows out of a capture. | [W3] |
| Recording: Keep desktop icons out | The Finder's desktop window is left out of the video. | The desktop icons are recorded; the setting is hidden. | Same reason: Windows cannot leave Explorer's windows out. | [R1], [W3] |
| System audio track | The screen stream's own sound, leaving Cornermark's own sounds out. | WASAPI process loopback of the default output that leaves out Cornermark's own process tree (`PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`), so Cornermark's own sounds stay out as on macOS; silence fills the gaps when nothing plays. | Windows has no stream sound tied to the screen capture. | [R3] |
| Microphone access | macOS asks once, when someone turns the microphone on in Settings > Audio; a recording never asks. | No prompt: turning it on reads the privacy switches and answers with them. | Windows never asks a desktop app. | [R3] |
| Camera | AVCaptureSession on the default camera at 1280 × 720 BGRA; the first use asks for access. | The first camera Media Foundation lists, in its native format closest to 1280 × 720 at 30 fps, converted to RGB32 and scaled to fill 1280 × 720 (cut evenly from the sides that stick out). No prompt: nothing opens while the privacy switches say no. | Media Foundation is Windows' camera API; it has no default camera or prompt for desktop apps. | [W3] |
| MP4 encoding | AVAssetWriter (VideoToolbox) writes a fragmented MP4 with a key frame at least every 2 s, so a recording cut off by a crash stays readable to its last second. | The Media Foundation sink writer (hardware encoder when present, else Microsoft's software H.264 encoder) writes a fragmented MP4 (`FMPEG4`) with a key frame every second. A finished file that states no length is rewritten as a plain MP4 (pictures copied, not encoded again). Where the fragmented writer or the GPU device manager is refused, the plainer way is used. | Media Foundation is Windows' encoder; its fragments start at a key frame. | [R1], [W3] |
| Sound tracks in the MP4 | AAC through AVAssetWriter, fragmented like the video. | Microsoft's AAC encoder through the sink writer, fed 16-bit PCM (it takes no float), no fragments; the mix passes the H.264 samples through. | Media Foundation's AAC encoder takes only 16-bit PCM. | [R3] |
| Recovering a cut-off recording | At the next launch the journal's fragmented MP4 is rewritten up to its last whole second, and a project gets its `project.json` back. | The same journal; whole fragments are copied into a plain MP4 through Media Foundation. A file without fragments (a system whose Media Foundation has no fragmented writer) cannot be read when cut off, so its entry is dropped with a log line. | Media Foundation can only read back what it wrote as fragments. | [R7], [W3] |
| Clicks and keystrokes: watching | A listen-only `CGEventTap`, only with Input Monitoring (the recording panel's toggle asks once). | Low-level hooks (`WH_MOUSE_LL`, `WH_KEYBOARD_LL`) on a thread of their own; the toggles read Allowed and nothing is asked. Key repeats are detected by the key still being held. | Windows has no permission for low-level hooks; its hook reports no repeats. | [R5] |
| Clicks and keystrokes: password fields | No key is kept while secure input is on (a password field has the focus). | No key is kept while the focused element is a password field: every key is checked against UI Automation's `IsPassword` (decided 2026-12-14). Fields that don't report `IsPassword` (some custom-drawn ones) are not caught. | Windows has no secure-input flag. | [R5] |
| Text recognition: lines and boxes | Vision gives each block of text its own line, its box padded around it. | Windows.Media.Ocr gives a row's words as one line; Cornermark splits it where two words are more than twice the line's height apart, so columns read as on macOS. A line's box is the box around its words' ink, a little smaller than Vision's; reading order and copied text do not change. | Windows OCR groups by row, not by block. | [W5] |
| Text recognition: QR codes | Vision reads QR codes. | A pure-Rust decoder (`rqrr`). Pictures larger than `OcrEngine.MaxImageDimension` are shrunk for the text (not for QR codes); transparent pixels read as white. | Windows has no QR decoder for a still picture (its barcode API needs a scanner device). | [W5] |
| Opening pictures | ImageIO reads every image type and its resolution. | PNG and JPEG are read by the app; other types go through WIC (HEIC needs Microsoft's HEIF extension, as in Photos). A file without a resolution reads 96 dpi (1×, as 72 dpi is on macOS). | WIC is Windows' image codec layer. | [E4] |
| Editor background colour and image | The Solid colour tile is an `NSColorWell`: the colour panel stays open and the background follows it live. Image… opens an `NSOpenPanel` for any image type. | The common colour dialog (`ChooseColorW`, modal, no alpha: the colour's alpha is kept), applied when it closes. Image… opens `IFileOpenDialog` for PNG and JPEG. | Windows' colour dialog is modal and has no alpha. | [E3] |
| Editor eyedropper | `NSColorSampler`. | The screen is frozen through W2's desktop duplication and shown on every display to pick from (macOS now does the same, see the E4 learnings). | Windows has no system colour sampler. | [E4] |
| Pointer track of a project | `NSEvent.mouseLocation`, 120 times a second. | `GetCursorPos` laid into points per display, 120 times a second. | Windows' pointer API. | [R7] |
| Voice cleanup: Noise removal | Apple's sound isolation unit (`AUSoundIsolation`) keeps the voice; not deterministic from run to run; a Mac without it greys the step out ("Not available on this Mac"). | RNNoise (Xiph's suppressor, pure Rust through `nnnoiseless`, model built in) on every Windows machine; the step is never greyed out. It cleans 48 kHz sound (other rates are resampled) and its 20 ms delay is taken back out. It removes steady noise (fans, hum, hiss) less selectively than Apple's model. The cleaned copy keeps Swift's name, so a copy made on the other platform is reused. Deterministic, so CI checks it against a golden on every OS. | Windows has no voice isolation of its own. | [W4], [V6] |
| Video editor: preview and export | The compositor draws on Metal; AVAssetWriter (VideoToolbox) encodes the H.264 export. | Direct3D 12 (the high-performance adapter, else WARP); Media Foundation's sink writer with a hardware H.264 encoder, or Microsoft's software one when there is none or it refuses the size or settings. Exports larger than the encoder's H.264 level (about 4096 × 2304 for the software encoder) fail with the writer's error. | Direct3D and Media Foundation are Windows' GPU and encoder. | [V1], [W4] |

## Acceptance checklist: never run on real Windows

Everything below was written for Windows and checked only by `cargo xwin clippy`, pure tests on every OS and the CI
Windows job (a GPU-less hosted runner that may picture only windows its tests open). The agent rules in [#64] forbid
capturing the real display, real input hooks, real microphones and cameras, so none of this has run on a real
desktop. Walk through it on a Windows 11 machine (and Windows 10 where noted), with the release setup from CI's
`cornermark-windows-x64-setup` artifact.

### Install, tray and shell ([W1], [S1], [M2], [M3])

- [ ] The setup installs without an administrator prompt; Start shows Cornermark with its icon; Settings > Apps lists it.
- [ ] The dev and release builds install side by side; the dev build's icon is amber and its tooltip reads "Cornermark Dev".
- [ ] The tray icon is white on a dark taskbar and black on a light one, and redraws when Windows switches mode.
- [ ] A left click on the tray icon opens the menu panel beside it, inside the work area, with the taskbar on the bottom, top, left and right edges.
- [ ] A right click opens a menu with Quit Cornermark, and Quit ends the app.
- [ ] Taskbar grouping uses the app's identity (AppUserModelID): the app's windows group under its icon.
- [ ] A `cornermark://` link in a browser or Win+R starts the app, and reaches a running app without a second copy.
- [ ] Open With on a PNG, JPEG, HEIC, MP4 and MOV offers Cornermark and never makes it the default app.
- [ ] Uninstalling removes the app, Start shortcut, scheme, Open With entries and login item, and keeps `%APPDATA%\<name>`.
- [ ] While an update waits, the tooltip reads "Cornermark, update available".
- [ ] Installing an update from a real release: the app exits, the setup runs silently and the new version reopens.
- [ ] What's New shows the date in Windows' long-date wording for the interface language.

### Settings ([S2], [S3], [W1])

- [ ] The Settings window opens; Open at login adds and removes the Run key entry (Settings > Apps > Startup shows it).
- [ ] General > Choose… opens the folder chooser, modal to the Settings window.
- [ ] With the microphone or camera privacy switch off, Settings reads Not allowed; Open System Settings opens the right page.
- [ ] A global shortcut fires from another app in front; a key another app holds reads "Registration failed (error 1409)".
- [ ] Recording a shortcut with the Windows key stores it as ⌘ and the label reads Win+.

### Capture ([C1], [C3], [C5], [C7], [W2])

- [ ] Area, window and full-display capture on one display at 100%, 150% and 200%, and on two displays with mixed scales: no gap or overlap when dragging across.
- [ ] A capture never shows Cornermark's own windows (`WDA_EXCLUDEFROMCAPTURE`); no yellow border flashes on Windows 11.
- [ ] Windows 10: note how the yellow border looks during window captures.
- [ ] A rotated display, an HDR display and a laptop with two GPUs capture correctly (the Graphics Capture fallback).
- [ ] The window list matches Alt+Tab: no cloaked, minimised or other-desktop windows; app names as in Task Manager.
- [ ] The capture overlay takes keys without the app activating, and Escape from any app cancels it.
- [ ] After switching virtual desktop, the shortcut opens the overlay, HUD and menu panel on the desktop in front.
- [ ] The HUD shows on the monitor under the pointer.
- [ ] Scrolling capture polls and stitches; its border and HUD show.
- [ ] Measure shortcut → overlay and capture → card against the Swift baseline, with DXGI and with the Graphics Capture fallback.
- [ ] A pin floats over other windows, takes keys when clicked, fades with Alt-scroll, and Lock Mode clicks through.
- [ ] Capture Text and Copy Text on a card read Turkish and English text and QR codes; note which OCR language Windows picks.

### History and files ([C8], [E3], [E4])

- [ ] The History window opens; Reveal opens Explorer with the file selected; the right-click menu works; Ctrl-click and Shift-click select.
- [ ] Dates in History and the menu panel read naturally in two or three interface languages.
- [ ] Copy File on a recording card pastes the file in Explorer.
- [ ] Captures and recordings save to the Desktop Explorer shows, also with a OneDrive-backed Desktop (`FOLDERID_Desktop`).
- [ ] Editor: Save image (PNG, JPEG), Save Project as a `….cornermark` folder, open it again; the colour dialog and Image… open.
- [ ] Opening a HEIC (with Microsoft's HEIF extension) and a TIFF through WIC.
- [ ] The eyedropper freezes the screen on every display and picks a colour.

### Recording ([R1], [R3], [R5], [R7], [W3])

- [ ] Recording a display area, a full display and a window, on a real GPU (hardware encoder) and on a machine without one; the control bar, countdown and dimming show on the area's display.
- [ ] A recording on a display that is not the primary, and one at 4K, play back correctly.
- [ ] During a display recording Cornermark's windows stay out of the video; note that screen sharing in another app also loses them.
- [ ] Measure CPU while recording 1080p60 and the stop time of a long recording against the Swift baseline.
- [ ] Camera bubble: the first camera opens, fills 1280 × 720 and stays in sync; with the camera switch off nothing opens.
- [ ] Microphone and system audio (process loopback) record and stay in sync, and Cornermark's own sounds (the capture sound, the video editor's preview) are not in the system audio track; check length and sync against the looser CI tolerances (50 ms, 25 ms) and whether Media Foundation trims the AAC encoder's delay.
- [ ] Clicks and keystrokes show in a recording; AltGr characters show as typed; the pointer track lines up on mixed-scale displays.
- [ ] Kill the app mid-recording; the next launch recovers the recording to its last whole second.

### Video editor ([V1], [V2], [V6], [W4])

- [ ] The editor window opens and plays with sound; F11 toggles the full-screen preview; Ctrl+Alt+arrow trims a clip's end.
- [ ] Save As writes a `….cornermarkvideo` folder that opens again, also from Explorer's "Open in Cornermark" on the folder.
- [ ] Export on a hardware GPU and encoder; measure the export time.
- [ ] Noise removal on a real voice recording sounds acceptable next to the macOS result.

## Maintainer decisions

1. **Windows wording.** Decided 2026-12-14: Windows-only catalog keys, translated into all 40 languages, replace the
   Mac wording on Windows (the Swift side lists them in `Sources/CornermarkShell/WindowsWording.swift`, which the macOS
   app never reads, so `L10nCheck` keeps them in `Localization/en.json`): "Show in Explorer", the recorder hint with
   key names, "Taken by another app or Windows", "Open Settings" and the Settings > Privacy & security paths for the
   microphone and camera, "Records what your PC plays…", "Anywhere on your PC", the Shortcuts only note, the editor
   and video editor tooltips and key help with Ctrl keys, the record panel's Enter keys, and the editor keys list in
   Settings > Shortcuts (Command keys shown as Ctrl). Screen Recording and Input Monitoring texts stay Mac-only: Windows
   never shows them.
2. **Modifier names are localized.** Decided 2026-12-14: Ctrl/Alt/Shift/Win/Enter come from the catalogs (German
   "Strg", "Umschalt", "Eingabe") in shortcut labels, the recorder, tooltips and key help. The keystroke badges drawn
   into recordings keep the English names.
3. **Password fields and All keys** ([R5]). Decided 2026-12-14: keys typed while UI Automation reports a focused
   password field are dropped, as macOS does with secure input; All keys stays.
4. **Settings that do nothing on Windows.** Decided 2026-12-14: hidden on Windows (`cornermark_platform::SUPPORTS`):
   Play a sound after capture (and its Feedback group), Include window shadow, Keep desktop icons out of the video and
   Keep notifications out of the video. Their stored values are kept, so a settings file moved between platforms
   keeps them.
5. **Pins and Quick Access cards on virtual desktops** stay on the desktop they opened on. Pinning to all desktops
   needs the shell's private, build-specific interface; accept the gap?

## Known issues

Found while checking each row against the code; not fixed in [W6] (a documentation ticket).

- None open. (Fixed in the review pass: the default save folder is the known folder `FOLDERID_Desktop`, so a Desktop
  backed up by OneDrive or moved elsewhere is where captures and recordings land.)

[#64]: https://github.com/emretfn/cornermark/issues/64
[S1]: https://github.com/emretfn/cornermark/issues/70
[S2]: https://github.com/emretfn/cornermark/issues/71
[S3]: https://github.com/emretfn/cornermark/issues/72
[S4]: https://github.com/emretfn/cornermark/issues/73
[C1]: https://github.com/emretfn/cornermark/issues/74
[C3]: https://github.com/emretfn/cornermark/issues/76
[C5]: https://github.com/emretfn/cornermark/issues/78
[C7]: https://github.com/emretfn/cornermark/issues/80
[C8]: https://github.com/emretfn/cornermark/issues/81
[E3]: https://github.com/emretfn/cornermark/issues/84
[E4]: https://github.com/emretfn/cornermark/issues/85
[R1]: https://github.com/emretfn/cornermark/issues/86
[R2]: https://github.com/emretfn/cornermark/issues/87
[R3]: https://github.com/emretfn/cornermark/issues/88
[R5]: https://github.com/emretfn/cornermark/issues/90
[R7]: https://github.com/emretfn/cornermark/issues/92
[V1]: https://github.com/emretfn/cornermark/issues/93
[V2]: https://github.com/emretfn/cornermark/issues/94
[V5]: https://github.com/emretfn/cornermark/issues/97
[V6]: https://github.com/emretfn/cornermark/issues/98
[W1]: https://github.com/emretfn/cornermark/issues/99
[W2]: https://github.com/emretfn/cornermark/issues/100
[W3]: https://github.com/emretfn/cornermark/issues/101
[W4]: https://github.com/emretfn/cornermark/issues/102
[W5]: https://github.com/emretfn/cornermark/issues/103
[W6]: https://github.com/emretfn/cornermark/issues/104
[M1]: https://github.com/emretfn/cornermark/issues/105
[M2]: https://github.com/emretfn/cornermark/issues/106
[M3]: https://github.com/emretfn/cornermark/issues/107
