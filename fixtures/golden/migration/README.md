# Migration (importing the Swift app's data)

What the Swift app leaves on disk and what it reads back from it, for the Rust app's one-time import (ticket M1).

- `local.emretufan.cornermark.plist`: the app's preferences file. `SettingsStore` and `EditorPreferences` write through
  `UserDefaults` (an absolute-path suite in a scratch folder, so cfprefsd writes it exactly as it writes
  `~/Library/Preferences/<bundle id>.plist`): `cornermark.settings`, `cornermark.palette.favorites`,
  `cornermark.presets.style` and `cornermark.presets.background` (JSON as Data), and `cornermark.inputMonitoringAsked`.
  `JSONEncoder` orders keys differently on every run, so the stored JSON values are rewritten with sorted keys (same
  values) to keep the file's bytes stable.
- `History/`: a capture history as `CaptureStore` keeps it (`index.json` plus one folder per capture with `image.png`).
- `expected.json`: `settings` and `editor` are the stored JSON values as they are; `settingsRead` is the settings the app
  reads back from them, encoded with sorted keys; `editorRead` what the editor reads back (favourite count, preset
  names); `inputMonitoringAsked` the stored flag; `history` the ids `CaptureStore.list()` returns, newest first.
