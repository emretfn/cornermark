# Quick Access

The card's geometry (`QuickAccess.swift`, `QuickAccessViews.swift`). Rects are AppKit points.

- `layout.json`: `QuickAccessLayout` — `margin`, `spacing`, and for two visible frames (`bounds`, y up), every
  corner and card size: the card size and the frames of six stacked cards (index 0 in the corner), with whether
  each fits inside the bounds (a card that does not fit is not shown).
- `actions.json`: `CardAction.offered` for a picture, each recording format and an unsaved export, in row order;
  the corner actions; each action's symbol name.
- `cards.json`: `QuickAccessCardView.layout()` for a picture card at each width, for pictures of several shapes,
  left to right and right to left: the button metrics and each button's frame (flipped view: y down from the
  card's top-left) and glyph size.
- `thumbnails.json`: the pixel size `Thumbnailer.make` returns for each input size with a 640 pixel limit.
