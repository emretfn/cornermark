# Record Project packages

A Record Project is a folder `<name>.cornermarkvideo` holding `screen.mp4` (the screen, no pointer in it), `project.json`,
and, when recorded, `mic.m4a`, `system.m4a` and `camera.mp4`, each on the video's timeline.

- `decoding.json`: `project.json` texts (`input`) and the bytes the app writes back after reading each (`output`,
  `RecordingProjectFile.write`: pretty printed, sorted keys, slashes escaped, no newline at the end), or null when
  `JSONDecoder` refuses the file. Covers every tolerant rule: missing fields, wrong types, lossy arrays, clamped values,
  the camera's old `corner` key, clip clean-up. Zooms without an `id` get a random one, so none is here.
- `new-recordings.json` and `new-recordings/<name>.project.json`: a finished recording's inputs (size, fps, duration from
  the first frame to the last, area in points, the pointer, clicks and keys on the video's timeline, which tracks were
  written, the camera's look, the panel's cursor, clicks and keystrokes settings) and the exact `project.json` the recording
  controller writes for them (`RecordingReport.project`, then `RecordingController.finish`).
- `pointer-tracks.json`: `PointerTrackBuilder` over raw readings on the recording clock (`[time, x, y]`), its `samples` for
  the first frame and the end, and `pointer`, those samples with pauses taken out as `Recorder.stop` does.
- `pointer-script.json`: the scripted pointer's tour (`PointerScript.tour`, fractions of the area), the readings of a
  `ScriptedPointerSource` with fixed pacing over an area, and `PointerTrack.position` between samples.
- `journal.json`: `written`, the keys and values `RecordingJournal` writes for an entry (Foundation's `JSONEncoder`, whose
  key order is not stable, so the object is stored); `files`, journal files as the Rust port writes them plus damaged ones;
  `read`, the entries `RecordingJournal.entries()` keeps from them (paths decoded, sorted by id).
- `recovery.json` and `recovery/<name>.project.json`: a project whose app quit before it ended (a `screen.mp4` of the
  `blocks` pattern from the `gif` fixtures, no `project.json`), the duration and size `RecordingRecovery.finish` reads,
  and the `project.json` it writes.
