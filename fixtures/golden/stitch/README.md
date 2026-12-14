# Scroll stitches

Each `<name>.json` names its frames (`<name>/frame-<i>.png`, fed to `ScrollStitcher.add` in order), the
stitcher options, each frame's `Outcome` (`{"case": ...}`, `appended` carries `lines`), the line count after
each frame, and the stitched page `<name>.png`. Stitching is exact, so the page should match byte for byte.
