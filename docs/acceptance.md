# Acceptance checklist

The maintainer's pass over the Rust port before the first Rust release (spec [#64], "Maintainer acceptance pass";
ticket [M5]). Walk it once on the Mac and once on a real Windows 11 PC. Every item names the user stories of [#64]
it covers, in brackets.

- **macOS**: every item below, on the Mac the Swift baseline was measured on (docs/perf-baseline.md).
- **Windows**: every item below marked **[Win]** as well, plus the whole
  [Windows acceptance checklist](windows-deviations.md#acceptance-checklist-never-run-on-real-windows). That list
  covers each Windows path that has never run on a real desktop. It is not copied here, so tick it there.
- Performance has its own section, [Performance](#7-performance). It points to the steps in
  [perf-report.md](perf-report.md#maintainer-measures).

The agents could not check anything that needs a real display capture, a real shortcut press, a real microphone or
camera, or a permission prompt ([#64], "Permission rules for the agent"). This pass is the first time those paths run.

## 0. Setup before the pass

### 0.1 Release secrets (once, before the first Rust release)

The release pipeline ([M4]) and the updater ([M3]) need five values. None of them exist yet. Set them under
GitHub → Settings → Secrets and variables → Actions, at repository level:

| Name | Kind | Value | Needed by |
| --- | --- | --- | --- |
| `CORNERMARK_CERT_P12` | secret | base64 of the `Cornermark Self-Signed` .p12 (`base64 -i <backup.p12>`) | job `macos`, which signs the app |
| `CORNERMARK_CERT_PASSWORD` | secret | the password of that .p12 | job `macos` |
| `CORNERMARK_UPDATER_KEY` | secret | contents of `cornermark-updater.key` | job `publish`, which writes the .sig files |
| `CORNERMARK_UPDATER_KEY_PASSWORD` | secret | the key's password. It may be empty, but create the secret anyway | job `publish` |
| `CORNERMARK_UPDATER_PUBKEY` | **variable** | contents of `cornermark-updater.key.pub` | jobs `macos` and `windows` (compiled into the app), job `publish` (checks the signatures) |

- [ ] **Updater key pair.** Make it outside the repo:
  `cd rust && CORNERMARK_UPDATER_KEY_PASSWORD='<password>' cargo run -p cornermark-updater --bin cornermark-update-manifest -- generate <folder outside the repo>`.
  This writes `cornermark-updater.key` (the secret key, base64) and `cornermark-updater.key.pub` (the public key).
  Keep an offline copy of the key file and its password. If either is lost, every user must install the next
  update by hand. The first Rust release must already carry the public key, or it cannot check the update after it.
- [ ] **Certificate: keep the one that signs the Swift releases.** If its backup .p12 still exists, run
  `base64 -i <backup.p12> | gh secret set CORNERMARK_CERT_P12`, then `gh secret set CORNERMARK_CERT_PASSWORD`.
  Run `scripts/make-signing-cert.sh <backup.p12>` **only if no such certificate exists**. A new certificate means
  Swift users install the first Rust release by hand and grant Screen Recording again. The Swift updater installs
  only an app signed with this certificate, and macOS keeps Screen Recording and the other permissions only for it.
- [ ] Settings → Actions → "Allow GitHub Actions to create and approve pull requests" stays on. release-please
  and the uploads use the workflow's `GITHUB_TOKEN`; nothing else is needed. Windows code signing is out of scope.
- [ ] `rust.yml` already checks that the updater secret and variable belong together once both are set: check that
  its run is green after setting them.
- [ ] Without all five values, a merged release PR still makes the GitHub release and tag. Job `preflight` then fails
  with "Release signing is not set up", and nothing is built or uploaded. To recover, set the secrets and re-run the
  failed jobs of that workflow run. Dry runs (pull requests into `main` that touch `rust/**`, or "Run workflow") work
  without the secrets and keep their files as the `release-dry-run` artifact for 7 days.

### 0.2 Screen Recording for the Rust dev bundle

On the dev Mac, `CGPreflightScreenCaptureAccess` reports Screen Recording as granted for the Rust `Cornermark Dev`
bundle. ScreenCaptureKit still shares no display with it (`SCStreamErrorInternalError`, -3811), so the real-capture
self-test skips.

- [ ] Build the dev bundle with `rust/scripts/bundle.sh`. It writes `rust/target/bundle/Cornermark Dev.app`, signed
  with `Cornermark Dev Self-Signed`.
- [ ] Open System Settings → Privacy & Security → Screen & System Audio Recording. Remove Cornermark Dev, add
  `rust/target/bundle/Cornermark Dev.app` again, and turn it on. You can also turn the existing entry off and on again.
- [ ] Run `rust/scripts/check-real-capture.sh`. It must print `PASS`. The app pictures only its own test window.
  If it still prints -3811 while displays are shared, the own-window capture is being refused, and the test window
  must come from a helper process (learnings C1).
- [ ] Run `rust/scripts/check-real-recording.sh`. It must print `PASS`. It records the app's own window for about a
  second and prints the CPU it used.

### 0.3 Local checks that need the dev certificate

- [ ] `rust/scripts/check-link.sh`: a `cornermark-dev://` link reaches the bundled dev app.
- [ ] `rust/scripts/check-bundle.sh "rust/target/bundle/Cornermark Dev.app" <Swift Cornermark Dev.app>`: the bundle
  id, the scheme, LSUIElement, the icon and the designated requirement are the same as the Swift build's.
- [ ] `rust/scripts/check-swift-update.sh`: the last Swift release installs the first Rust release from a fake
  release on 127.0.0.1, inside a scratch folder.
- [ ] CI is green on `feat/rust-port`: `rust.yml` on macOS, Windows x64 and the ARM64 cross-build, and a dry run of
  `release.yml`. Download `cornermark-windows-x64-setup` for the Windows pass.

## 1. Install, update and migration

- [ ] **Update from Swift (Mac).** Install the last Swift release (0.6.0) normally and use it for a while: set
  shortcuts, a save folder, recording options, a language and Open at login, and make a few captures, recordings
  and a `.cornermarkvideo` project. Then install the first Rust release through the Swift app's own updater (a
  test release, or the real one). The Rust app starts with no reinstall [1].
- [ ] Screen Recording, camera and microphone still work with no new prompt [2].
- [ ] Every setting is carried over: shortcuts, save location, recording options, language and appearance [3].
  Editor favourites and style and background presets are carried over too. Saving a background preset afterwards
  keeps the favourites and style presets.
- [ ] History lists the Swift captures in the same order and opens each one [4].
- [ ] A Swift `.cornermarkvideo` project opens, plays and exports the same way [5].
- [ ] Open at login is still on (or still off) [6].
- [ ] A later update installs from the menu bar: the label reads "Update", then "Updating…", and the app reopens
  as the new version [7]. Use a test release made with `cornermark-update-manifest`; see [M3]. The update installed
  is the announced release's own `latest.json`.
- [ ] With "Check for updates automatically" off in Settings > General, the app makes no network request. Watch
  it with Little Snitch or `nettop -p <pid>` [8].
- [ ] What's New shows the release notes from GitHub releases [14].
- [ ] Nothing leaves the machine: no request other than the update feed and GitHub releases [15].
- [ ] Apple silicon and Intel: the universal build runs natively on both (`lipo -archs`, and Activity Monitor's
  Kind column) [13].
- [ ] **[Win]** Install, update from the tray, uninstall cleanly, and x64 and ARM64 on Windows 11 [9–12]:
  [Install, tray and shell](windows-deviations.md#install-tray-and-shell-w1-s1-m2-m3).

## 2. Menu bar and tray

- [ ] The app sits in the menu bar with no Dock icon [16].
- [ ] The menu panel lists the capture modes, recent captures, pins and Settings [18].
- [ ] The panel takes arrow keys and Return without the app in front losing focus [19].
- [ ] An update waiting shows beside the icon [20]. A recording shows its length (or "Cleaning up voice…") with the
  record or pause mark, and stops from the item [21].
- [ ] The dev build shows "DEV" beside the icon and runs next to the release build, with its own settings and data
  [89].
- [ ] **[Win]** The tray with no taskbar button, and the panel beside the icon on each taskbar edge [17, 22]: same
  section.

## 3. Global shortcuts

- [ ] Every default shortcut works from another app in front: each capture mode, record, stop, restore overlay,
  History and the rest [23].
- [ ] Rebinding a shortcut in Settings > Shortcuts works. A duplicate reads "Same shortcut as …", and a key another
  app holds reads "Taken by another app or macOS" [24]. Known gap: no beep when the recorder refuses a key.
- [ ] **[Win]** Labels read Ctrl, Alt and Win, and the 1409 message shows [25]:
  [Settings](windows-deviations.md#settings-s2-s3-w1).

## 4. Capture, Quick Access, OCR, editor, pins, History

Use two displays with different scales, a full-screen app and a second Space.

- [ ] Area selection on each display and across both, with the exact size fields and an aspect-ratio lock [26, 27].
- [ ] Window capture by hovering and clicking [28]. Full-display capture [29].
- [ ] Scrolling capture stitches a long page [30]. Timer capture shows the countdown [31]. Previous area repeats
  the same rectangle [32].
- [ ] No Cornermark window ever appears in a capture: overlay, HUD, cards or pins [33].
- [ ] The overlay works over a full-screen app and on every Space [34]. Escape cancels it from anywhere [36]. The
  global Escape needs Accessibility, which the app reads and never asks for.
- [ ] The Quick Access card shows in the chosen corner and never takes focus. Copy, Save, Edit, Pin, OCR and Close
  work [38, 39]. Dragging the card out drops a PNG into Finder, Mail and Slack [40]. A two-finger swipe dismisses it,
  with natural scrolling both on and off, and it also times out [41].
- [ ] Copy Text reads Turkish and English text [42]. A QR code is found and opens [43].
- [ ] Captures are saved as PNG and as JPEG into the chosen folder [44].
- [ ] Editor [45–51]: arrows, shapes, text, numbered steps, pen, highlighter, blur and pixelate; crop, background,
  padding and shadow; undo and redo for each; the editor's keyboard shortcuts; light and dark appearance; opening a
  PNG, a JPEG and a HEIC from Finder.
- [ ] Pins [52–54]: always on top, zoom, opacity with Option-scroll, arrow-key nudge, and click-through Lock Mode.
  Known gap: a pin cannot be moved to another display.
- [ ] History [55–57]: filter by type, reopen each kind in the right editor, and retention deletes old items (set
  1 day and check the next day).
- [ ] **[Win]** No yellow border, virtual desktops, and every other capture, pin and History path [35, 37]:
  [Capture](windows-deviations.md#capture-c1-c3-c5-c7-w2) and
  [History and files](windows-deviations.md#history-and-files-c8-e3-e4).

## 5. Recording and the video editor

- [ ] Record an area, a window and a display to MP4 [58], straight to GIF [59], and as a Project with video,
  pointer, click and keystroke tracks [60].
- [ ] One take with the microphone [61], system audio [62], the camera bubble [63], and clicks and keystrokes [64].
  The tracks stay in sync, and the control bar never appears in the video [67].
- [ ] The countdown before the start [65]. Pause, restart and stop from the control bar [66].
- [ ] The permission windows explain each permission before macOS asks, for Screen Recording, Input Monitoring,
  the microphone and the camera [68]. Start this on a Mac user account that has granted nothing.
- [ ] Kill the app during a recording (`kill -9`). The next launch recovers the recording up to its last whole
  second.
- [ ] Video editor [69–81]: split, trim and delete on the timeline; automatic and manual zooms; the pointer's style
  and smoothing; click effects, the camera bubble and the keystroke badge; a Track level per track; Voice cleanup
  (Low cut, Noise removal, Noise gate and Leveling, in that order), with the preview playing the cleaned microphone;
  backgrounds, padding, shadow, corners, aspect ratio and motion blur; smooth preview playback; export to MP4; Export
  Frame as PNG (⇧⌘E); and save, then reopen, a `.cornermarkvideo`.
- [ ] A plain Record MP4 with the microphone comes out with its voice cleaned [76]. Listen to it.
- [ ] Listen to Noise removal on a real voice. The sound isolation unit is not deterministic, so it has no golden
  test.
- [ ] **[Win]** Every recording and editor path, with Noise removal through RNNoise: listen to it next to the Mac's
  result. See [Recording](windows-deviations.md#recording-r1-r3-r5-r7-w3) and
  [Video editor](windows-deviations.md#video-editor-v1-v2-v6-w4).

## 6. Settings, language, accessibility and automation

- [ ] The panes General, Shortcuts, Recording, Audio, Camera and Permissions are there, with each option where it
  was [82]. Language is a row in General, not a pane of its own (this differs from the spec).
- [ ] Switch to Arabic and back while the menu panel, Settings, History, an editor and the video editor are open.
  Every window follows at once, mirrored, with the arrows and other directional glyphs flipped [83, 84]. Look at
  Japanese, Chinese and Thai as well: text breaks lines without a dictionary there (ICU4X ships no CJK or Thai
  segmentation model), and those scripts fall back to the system font.
- [ ] VoiceOver reads every control in Settings, the menu panel, the card, the editor and the video editor [85].
  Known gap: the video editor announces nothing (Export finished and similar messages).
- [ ] With Reduce Motion and Increase Contrast on, the app respects them [86].
- [ ] Open at login on and off [87].
- [ ] Every `cornermark://` action works as before [88]. Run the links in `fixtures/golden/url-actions/parses.json`
  through `open`.
- [ ] **[Win]** Narrator, the Windows labels and links in a browser and in Win+R: see the Windows checklist.

## 7. Performance

[perf-report.md](perf-report.md) holds the numbers the agents could measure against the Swift baseline. Fill in the
[Maintainer measures](perf-report.md#maintainer-measures) table on this Mac with the script given there:

- [ ] Cold start of the release app until the menu bar item shows, for Swift and for Rust.
- [ ] Idle CPU and memory over 60 s, for Swift and for Rust.
- [ ] Shortcut to the first overlay frame, for Swift and for Rust.
- [ ] Capture to the Quick Access card, for Swift and for Rust.
- [ ] CPU while recording 1080p60, for Swift and for Rust.
- [ ] Nothing regresses against Swift. Write the numbers in the umbrella PR (#110).
- [ ] **[Win]** Feel and performance on Windows hardware: shortcut to overlay with DXGI and with the Graphics Capture
  fallback, CPU while recording 1080p60, and export time. See the Windows checklist.

## 8. Decisions for the maintainer

Record each answer in the umbrella PR.

From the port notes (user-decisions.md, decided on 2026-12-11; confirm them here):

1. **Icons.** Cornermark draws its own icon set, the same on macOS and Windows: a 16 grid, a 1.25 pt stroke and
   `currentColor` (DESIGN.md "İkonlar"). There are no SF Symbols. The app icon and the menu bar icon are unchanged.
   Review the sheet in the port notes (`icons-f4.png`).
2. **Type.** Inter (400, 500 and 600) is the text face and IBM Plex Mono is the readout face, on both platforms.
   Scripts that Inter lacks fall back to the system fonts. Plex Mono ships only Regular, so readouts that were medium
   or semibold in Swift draw at Regular.
3. **Updater guarantees (macOS).** On top of minisign, an update must meet the running app's designated requirement
   and carry the announced version, and it is swapped in atomically. On Windows the setup runs silently (`/S /R`)
   and reopens the app.

Still open:

4. **Windows wording.** The catalogs have no Windows strings: "Reveal in Finder", Mac key symbols in hints and
   tooltips, "Taken by another app or macOS", "System Settings > …", and more. Should Windows-only keys be added and
   translated into all 40 languages? See [windows-deviations.md, decision 1](windows-deviations.md#maintainer-decisions).
5. **Modifier names are not localized on Windows.** German Windows prints "Strg", but the app shows Ctrl. Keep this,
   or add per-language key names (decision 2 there)?
6. **Password fields with All keys on Windows (security).** Windows has no secure-input flag, so with All keys on,
   a password typed during a recording ends up in the video. Check UI Automation's `IsPassword`, or allow only
   Shortcuts only on Windows (decision 3 there)?
7. **Settings that do nothing on Windows:** Play a sound, Window shadow, Hide notifications, and Keep desktop icons
   out. Hide them, or keep the panes the same (decision 4 there)?
8. **Pins and cards on Windows virtual desktops** stay on the desktop they opened on. Accept this (decision 5 there)?
9. **Still-image rendering runs on the CPU** (tiny-skia, as Swift's CoreGraphics). The spec said GPU. Accept?
10. **JPEG bytes differ from ImageIO's.** The pictures match within tolerance, but the files are not byte-identical.
    Accept?
11. **Logging.** The Rust app logs to stderr, not to the `os_log` subsystem `local.emretufan.cornermark`, so the
    verify skill and Console cannot read it. Fix it in the review pass, or in a logging follow-up?
12. **Spec differences found while porting.** There is no separate Language pane (it is a row in General). Swift has
    357 test functions, not 282. Some "Core" types live in the Capture, Editor and VideoEditor modules.

## 9. Gaps the ticket agents reported

The review pass after [M5] may close some of these. Tick the ones that are gone, and decide on the rest.

User-visible:

- Quick Access cards only fade in and out. Swift springs them in and slides them.
- The card swipe direction is inverted when natural scrolling is off, because Rune does not read that setting.
- A pin cannot move to another display.
- History is written after copy or save. Swift writes it first and skips it on failure.
- The editor has no status bar, no rotate, flip or resize controls, no drag handle, no dropping images onto the
  canvas, and no pinch zoom. The eyedropper cannot sample its own canvas. The colour panel applies its colour on
  close, where Swift applies it live.
- Editors opened from a Quick Access card do not store their edits in History.
- The screen eyedropper is missing in E2's path. A preset's name is edited inline, where Swift uses a popover.
  Slider drags merge into one undo step.
- Video editor: no draggable target frame for a Manual zoom, no Animation Settings panel, no right-click menu on a
  zoom, no arrow keys on the zoom lane, no hover ghost or resize cursor, and the zoom mode is a segmented control
  where Swift uses a menu. There is no "Export Current Frame as Image" menu item (⇧⌘E only). The click colour menu
  has no swatches, and the segment tooltips are missing.
- No HUD for update notices such as "up to date" (they go only to stderr).
- The folder path in Settings is cut at its end, where Swift cuts it in the middle.
- **Windows:** the default save folder ignores a OneDrive-backed or moved Desktop. Use
  `SHGetKnownFolderPath(FOLDERID_Desktop)`; see the
  [known issues](windows-deviations.md#known-issues). The microphone and camera status read "Allowed" (W1/R3).
  The system audio help text is false on Windows. `.cornermarkvideo` has no Windows file association, because it is
  a folder there.

Tests that fail under load (CI must stay green; fix them in the review pass):

- `quick_access_flow.rs` waits for a card created by a capture.
- `recording_flow.rs`: `a_record_link_counts_down…` and `stopping_during_the_countdown_cancels_and_keeps_nothing`.
- `recording_input.rs`: `a_video_with_clicks_and_keystrokes_on_draws_their_marks`.
- OCR fixtures come from macOS 26, and CI's macos-15 Vision differs. The tests now compare loosely there.
- Swift `GoldenFixturesTests.testCheckedInFixturesMatchAFreshRun` fails on `history/dates.json`, but
  `swift run GoldenFixtures` reproduces the bytes. This looks like a timezone or environment difference.

CI note: `rust.yml` runs on both `push` and `pull_request`, which doubles the runs. Restrict the push trigger.

[#64]: https://github.com/emretfn/cornermark/issues/64
[M3]: https://github.com/emretfn/cornermark/issues/107
[M4]: https://github.com/emretfn/cornermark/issues/108
[M5]: https://github.com/emretfn/cornermark/issues/109
