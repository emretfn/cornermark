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
