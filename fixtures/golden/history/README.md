# Capture history

What `CaptureStore` (CornermarkCore) and the History window (`HistoryModel.swift`, `HistoryWindow.swift`) make of a fixed
set of 13 records (`HistoryFixtures.records()`): "now" is 2026-12-12 14:30:15 UTC (`818778615` seconds since 2001), and
every calendar and formatter runs in UTC.

- `index.json`: the exact bytes `CaptureStore` writes for those records (`JSONEncoder`, `.prettyPrinted`, `.sortedKeys`,
  dates as seconds since 2001, sizes as `[w, h]`, a video's `location` as its file URL). A Rust store must write the same.
- `records.json`: each record, newest first, as `list()` returns them, with `isRecording`, `ownsVideo`, `opensVideoEditor`,
  whether Convert to GIF applies, the paths `paths(for:)` gives (relative to the history folder) and, for a recording,
  the video's location, path, file and film.
- `filters.json`: each History filter's English title, the ids it lists (newest first) and the count under it.
- `sections.json`: the day groups (Today, Yesterday, Previous 7 Days, Earlier) at three moments.
- `prune.json`: which records retention removes and keeps for 1, 7, 30, 31 and 3650 days.
- `directory-names.json`: a capture's folder name for a date and id.
- `texts.json`: titles, kind names, recording nouns, sizes, lengths, counts, the window's strings and spoken labels in
  six languages.
- `dates.json`: a tile's date (`HistoryItem.timeText`, the locale's own calendar) and a recent capture's date in the
  menu panel (`MenuPanelModel.dateText`, the user's calendar), in ten languages.
- `reads.json`: index texts and whether Swift's decoder reads them (the ids and video paths) or refuses them.
