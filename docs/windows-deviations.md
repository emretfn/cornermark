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
| URL actions | untested | | Links reach the app only once the installer registers the schemes (W*); parsing and dispatch are tested in CI, delivery is not. | S4 |
| Settings storage | convention | `~/Library/Application Support/<name>/settings.json` (the Swift app's `cornermark.settings` JSON, unchanged). | `%APPDATA%\<name>\settings.json`, the same JSON. | S2 |
| Settings > Permissions, Recording, Audio, Camera | platform | Screen Recording, Input Monitoring, microphone and camera status read from the system. | Desktop apps need no screen or input permission, so both read Allowed; microphone and camera read Allowed until the Windows recording sources (W*) read the privacy switches. | S2 |
| Settings > General save folder | untested | | Choose… opens no folder picker until the Windows shell work (W*); Use Desktop works. | S2 |
| Settings window | untested | | The window, its login item (Run key) and the Open System Settings links (`ms-settings:`) have not run on real Windows. | S2 |
| Global shortcuts: taken key | convention | A key another app or macOS holds reads "Not working: Taken by another app or macOS". | Windows refuses it with `ERROR_HOTKEY_ALREADY_REGISTERED`; the row reads "Not working: Registration failed (error 1409)", since the macOS message names macOS and there is no Windows wording in the catalogs. | S3 |
| Global shortcuts: keys | convention | Carbon key codes, US key positions, ⌘ is Command. | The same stored keys, registered with `RegisterHotKey` by US key position; ⌘ (Command) is the Windows key. Labels read Ctrl/Alt/Shift/Win. | S3 |
| Global shortcuts | untested | | Registration with `RegisterHotKey` and presses from other apps have not run on real Windows; tests register virtually. | S3 |
| Update label | convention | "Update" / "Updating…" beside the menu bar icon; VoiceOver reads "{name}, update available". | Windows draws no text beside tray icons, so the tray tooltip reads "{name}, update available" while an update waits. | M2 |
| What's New dates | convention | The version's date in the system formatter's long style, in the interface language, with the user's calendar (Swift `Date.FormatStyle(date: .long)`). | `GetDateFormatEx(DATE_LONGDATE)` for the interface language, in Windows' own long-date wording. | M2 |
| Update check, What's New | untested | | The HTTP client and both windows are tested headless and against a local server in CI; neither has run on real Windows. | M2 |
