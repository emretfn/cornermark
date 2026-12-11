# Updates and What's New

What the Swift app makes of GitHub's release feed (`Update.swift`, `WhatsNewWindow.swift`).

- `github/releases-latest.json`, `github/releases.json`: real answers of `GET /repos/emretfn/cornermark/releases/latest`
  and `GET /repos/emretfn/cornermark/releases?per_page=20`, recorded 2026-12-11, trimmed to the fields the app reads.
  Tests serve them as recorded HTTP responses; nothing asks GitHub.
- `versions.json`: `parse` (`AppVersion(string)`, null when not a version) and `order` (`[a, b, "<" | "=" | ">"]`).
- `releases.json`: `AppRelease.parse` of each input, or `"error": "badResponse"`; `summary` is `notesSummary()` (600
  characters), `summary100` `notesSummary(maxCharacters: 100)`, both in English.
- `notes.json`: `ReleaseNotes(markdown:)` sections (`title`, English `displayTitle`, `items`) and `plainText`.
- `history.json`: `ReleaseEntry.parseList` (`publishedAt` in seconds since 1970, null when missing or unreadable), and
  the What's New content for several running versions (`running` null = unknown).
- `states.json`: each `UpdateState`'s menu title, whether the menu item is enabled, and the menu bar label, in five
  languages; `updateAvailable` is the menu bar item's VoiceOver label while an update waits.
- `dates.json`: the date under each version heading (`Date.FormatStyle(date: .long, time: .omitted)` in `L10n.locale`
  on a Mac running en_US), in UTC.
- `errors.json`: what the install alert says (`UpdateError.message` for each case, with the path
  `/Applications/Cornermark.app`, network detail `offline`, process detail `hdiutil failed.`), its title and the download
  notice for 0.7.0, in five languages.
