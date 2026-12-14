# Camera bubble fixtures

- `layout.json`: `CameraLayout` for fixed inputs. `margins` per area; `rests` is `bubbleRect` and `cornerRadius` for
  every area × shape × size × grid cell (points, top-left origin, y down); `timeline` is `fullScreenAmount(spans, at: t)`
  and `frame(moving, area: 1280 × 720, at: t)` at each `t`; `hidden` is the frame of a hidden bubble (null);
  `aspectFill` is `CameraBubblePainter.aspectFill(image, in: rect)`.
- `frames.json` and `frames/*.png`: `CameraBubblePainter.draw` as the recorder's `CameraCompositor` calls it: the
  screen picture `frames/inputs/screen-<w>x<h>.png` (the video fixtures' synthetic source), then the camera picture
  `frames/inputs/camera.png` (320 × 240, a black block in its top-left corner, so mirroring shows) in the bubble's
  frame at `t`, with the context scaled from the recorded `area` (points) to the `width` × `height` frame.
  Shadows and the scaled camera picture come from CoreGraphics' high-quality filter and blur, so compare with a
  tolerance.
