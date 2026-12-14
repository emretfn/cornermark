# OCR

Text and QR recognition (`OCR.swift`): the pictures are inputs, the JSON beside each is what the Swift app's
`recognizeSync` (Vision: accurate text with language correction, tr-TR and en-US when supported, and QR codes)
answers for it on the machine that generated the fixtures.

- `<name>.png`: the picture (8-bit sRGB). Text is the system font, medium, 44 pt, black on white; QR codes are
  CoreImage's generator at correction level M, 8 px modules, a 4-module quiet zone.
- `<name>.json`: `lines` in reading order (`text`, Vision's normalized `box`, origin bottom-left, to four places),
  `qrPayloads` (top to bottom), `text` (lines joined by newlines), `clipboardText` (the text, then each payload,
  one per line) and `isEmpty`.
- `reading-order.json`: `readingOrder` on fixed boxes: each case's `input` lines and the `output` texts in order.
