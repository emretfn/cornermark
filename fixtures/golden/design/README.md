# Design system tokens and look tables

From `Sources/CornermarkDesign` (`DS`, `Palette`, the components' `look` tables).

- `colors.json`: every semantic colour role → appearance → `[r, g, b, a]` in sRGB, as the colour resolves while drawing
  in that appearance: `light` (aqua), `dark` (darkAqua), and `lightIncreased` / `darkIncreased` (the high-contrast
  appearances, which is what Increase Contrast selects). `hudBase` is the HUD's colour before its 88% alpha; with
  Reduce Transparency the HUD is that colour, opaque. `focusRing` is the system's keyboard focus colour and is not
  recorded.
- `tokens.json`: spacing, sizes, radii, text styles (`weight` is `NSFont.Weight.rawValue`: regular 0, medium 0.23,
  semibold 0.3), elevation shadow pairs, motion durations, curves (`[x1, y1, x2, y2]`) and scales.
- `looks.json`: which role each component takes in each `InteractionState`, by token name (`null` = nothing drawn).
  Icon buttons are keyed `tone/selection/selected`; segment tiles `tiles/symbol|label|quiet/selected`.
