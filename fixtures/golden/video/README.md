# Video editor fixtures

- `projects/<name>.project.json`: the `RecordingProject` as the app encodes it.
- `tracks/<name>.json`: `frameState(project, outputTime: t)` sampled at `hz` from 0 to `outputDuration`. Each
  state has `sourceTime`, `cursor` (points, top-left origin; null when hidden), `crop` (the zoom, 0...1 of the
  source), `camera` and `input` (click rings and keystroke badge). These are the zoom-follow and
  cursor-smoothing tracks.
- `export-plans.json`: `ExportPlan(project:settings:sourceBytes:)` for every project, resolution
  (original, short side 1080/720/480) and quality, with and without a 5 MB source size.
- `frames.json` and `frames/*.png`: `ExportFrameRenderer.image` over the synthetic source picture
  `frames/inputs/<project>-source.png` (and `frames/inputs/camera.png` when the project has a camera), at the
  export size for a 360-pixel short side (`ExportResolution.shortSide(360)`). When `frameSamples` gives more
  than one state (`blurSamples`), `-blurred.png` is the motion-blurred frame: the rounded per-byte average of
  those drawings. The app's GPU accumulator matches it within 1 per channel on
  CPU-averaged frames and only to PSNR > 40 dB on zoom-only frames, so compare blurred frames with a tolerance.
