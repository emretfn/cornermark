# Pins

A pinned screenshot (`Pin.swift`, `PinController`). Rects are AppKit points, y up. No window is shown.

- `open.json`: `minWidth`, and for two visible frames (`screen`) and several pictures (pixels and capture scale),
  the frame the pin opens at: the picture's point size, scaled to fit 80% of the screen, centered.
- `pin.json`: one 400 × 300 pin on the first screen. `zooms`: the frame after each `zoom(by:)` in turn (about the
  center, between `minWidth` and 4× the opening width); `actualSize`: after `resetSize()`; `nudges`: the origin
  after each key (arrows move 1 pt, with Shift 10 pt; other keys are not handled); `resizes`: the size
  `windowWillResize` turns each proposed size into (aspect kept); `opacities`: the alpha after each set (0.1–1).
- `texts.json`: the window title, the menu bar panel's row title for three pins, and the pin's right-click menu at
  50% opacity (titles, separators, checked state, submenus); `opacityTitles`: the opacity items in every language
  (language tag → titles), with the Mac set to US English so each language formats with its own locale.
