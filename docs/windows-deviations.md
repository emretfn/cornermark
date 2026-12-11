# Windows deviations

Every place the Windows build of the Rust port does something the macOS app does not, on purpose, one line each, for the
maintainer to approve (spec #64, "Deviations document"). Kinds: **convention** (Windows does it differently and the app
follows Windows), **platform** (macOS has it and Windows has no equivalent), **untested** (written, never run on real
Windows hardware before the acceptance pass).

| Area | Kind | macOS | Windows | Since |
| --- | --- | --- | --- | --- |
| Tray item | convention | Either mouse button on the menu bar item opens the menu panel; no menu. | A left click opens the menu panel; a right click opens a menu with Quit Cornermark. | S1 |
| Menu panel placement | convention | Under the menu bar item, right edges level. | Beside the tray icon on whichever edge the taskbar is, kept in the work area. | S1 |
| Tray icon, panel | untested | | The tray item, its right-click menu and the panel's placement and keys have not run on real Windows. | S1 |
| URL actions: file paths | platform | `open?path=`, `edit-recording?path=` and `record/test-window?editor=` take a path starting with `/` or a `file://` URL. | Also a drive or UNC path (`C:\…`, `file:///C:/…`); image and video types are judged by file extension, using the list macOS gives for `public.image` and MP4/QuickTime. | S4 |
| URL actions | untested | | The installer registers the scheme (`HKCU\Software\Classes\<scheme>`, `"<exe>" "%1"`); CI installs it and sends links through it (`scripts/check-installer.ps1`). Not run on a real desktop. | S4, W1 |
| Settings storage | convention | `~/Library/Application Support/<name>/settings.json` (the Swift app's `cornermark.settings` JSON, unchanged). | `%APPDATA%\<name>\settings.json`, the same JSON. | S2 |
| Settings > Permissions, Recording, Audio, Camera | platform | Screen Recording, Input Monitoring, microphone and camera status read from the system. | Desktop apps need no screen or input permission, so both read Allowed. Microphone and camera read the privacy switches (group policy, the device-wide and user switches, "Let desktop apps access"): Denied when any is off, else Allowed. Windows never asks a desktop app, so there is no "not asked" state. | S2, W1 |
| Settings > General save folder | untested | | Choose… opens the shell's folder chooser (`IFileOpenDialog`, folders only), modal to the Settings window; not run on real Windows. | S2, W1 |
| Settings window | untested | | The window, its login item (Run key) and the Open System Settings links (`ms-settings:`) have not run on real Windows. | S2 |
| Global shortcuts: taken key | convention | A key another app or macOS holds reads "Not working: Taken by another app or macOS". | Windows refuses it with `ERROR_HOTKEY_ALREADY_REGISTERED`; the row reads "Not working: Registration failed (error 1409)", since the macOS message names macOS and there is no Windows wording in the catalogs. | S3 |
| Global shortcuts: keys | convention | Carbon key codes, US key positions, ⌘ is Command. | The same stored keys, registered with `RegisterHotKey` by US key position; ⌘ (Command) is the Windows key. Labels read Ctrl/Alt/Shift/Win. | S3 |
| Global shortcuts | untested | | Registration with `RegisterHotKey` and presses from other apps have not run on real Windows; tests register virtually. | S3 |
| Install and uninstall | convention | A DMG; the app is dragged to Applications. | An NSIS setup per user, no administrator rights: `%LOCALAPPDATA%\Programs\<name>`, a Start menu shortcut and a Settings > Apps entry. Uninstalling removes the app, its registrations, login item and notification registration, and keeps the settings, as Pano's does. Not code-signed (spec). | W1 |
| Files opened with the app | convention | The bundle declares PNG, JPEG, HEIC and MP4/QuickTime as Alternate handler, and owns the video project package. | Open With entries for `.png .jpg .jpeg .heic .mp4 .mov` (`OpenWithProgids`), never the default app. Windows starts the app with the file as an argument; the running app gets it through the single-instance pipe. | W1 |
| Video project folders | platform | `.cornermarkvideo` is a package: Finder opens it with the app. | A folder: Explorer opens it as a folder, so no association is registered; projects open from the app or `cornermark://edit-recording`. | W1 |
| Tray icon colour | convention | A template image the menu bar tints. | Windows shows tray icons as drawn: white on a dark taskbar, black on a light one, redrawn when the Windows mode changes. | W1 |
| Dev build badge | platform | "DEV" beside the menu bar icon. | The tray has no text beside its icon: the dev build shows "Cornermark Dev" in its tooltip and the amber icon in Explorer, Start and Settings > Apps. | W1 |
| App icon and identity | untested | | The executable carries the icon and version (`build.rs`) and sets its AppUserModelID to the bundle identifier at launch. Not looked at on a real taskbar. | W1 |
| Update label | convention | "Update" / "Updating…" beside the menu bar icon; VoiceOver reads "{name}, update available". | Windows draws no text beside tray icons, so the tray tooltip reads "{name}, update available" while an update waits. | M2 |
| What's New dates | convention | The version's date in the system formatter's long style, in the interface language, with the user's calendar (Swift `Date.FormatStyle(date: .long)`). | `GetDateFormatEx(DATE_LONGDATE)` for the interface language, in Windows' own long-date wording. | M2 |
| Update check, What's New | untested | | The HTTP client and both windows are tested headless and against a local server in CI; neither has run on real Windows. | M2 |
| Area capture | untested | ScreenCaptureKit pictures every display, leaving Cornermark's own windows out. | No Windows screen source until W2 (Windows.Graphics.Capture): the shortcut and link answer "Capture failed". The overlay panes open on the primary display only until W2 maps displays to HMONITORs. | C1 |
| Capture sound | platform | "Grab" (or the alert sound) after a capture when Play a sound is on. | No sound yet; W2 picks the Windows equivalent. | C1 |
| Capture overlay keys and cursor | untested | | The overlay takes keys without activating the app (`WS_EX_NOACTIVATE` off, `request_keys`); never run on real Windows. | C1 |
