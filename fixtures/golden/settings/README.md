# Settings

The Swift app keeps every setting in one JSON value, `cornermark.settings` in its defaults (`SettingsStore`).
`stored` strings are the exact bytes its `JSONEncoder` writes, with sorted keys: Rust must write the same
JSON (compared as values, numbers by value), so the migration can copy the stored value across unchanged.

- `defaults.json`: what a fresh install stores.
- `reads.json`: stored values (`input`) and what the app makes of them, written again (`stored`). Decoding is
  per key: a missing or wrongly typed key takes its default, unknown keys are dropped, and the result is
  normalized (timer 1–60 s, history 1–3650 days, auto-close 0 or 1–600 s, frame rate and countdown snapped to
  the offered choices, the camera's full-screen spans dropped).
