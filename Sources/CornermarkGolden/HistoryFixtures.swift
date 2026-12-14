import CoreGraphics
import Foundation
import CornermarkCore
import CornermarkL10n
@testable import CornermarkShell

/// Capture history as the Swift app keeps it: the `index.json` `CaptureStore` writes, what each record says about itself,
/// the History window's filters and day groups, retention pruning, folder names, and the texts the window and the menu
/// panel's recents show. Every date is fixed and every calendar and formatter runs in UTC, so the files do not depend on
/// the machine. Nothing is drawn or shown.
enum HistoryFixtures {
    /// "Now" for every case: 2026-12-12 14:30:15 UTC.
    static let now = Date(timeIntervalSinceReferenceDate: 818_778_615)
    static let utc = TimeZone(identifier: "UTC")!
    static let day: TimeInterval = 24 * 60 * 60

    static var calendar: Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = utc
        return c
    }

    static func id(_ n: Int) -> UUID { UUID(uuidString: String(format: "00000000-0000-4000-8000-%012X", n))! }

    /// One record of every kind, recordings of every format, ages on both sides of each day group and of the 1, 7 and
    /// 30 day retention periods, a fractional date, an equal date, and a video the store owns.
    static func records() -> [CaptureRecord] {
        func record(_ n: Int, _ age: TimeInterval, _ kind: CaptureKind, _ w: CGFloat, _ h: CGFloat, scale: Double = 1,
                    video: RecordedVideo? = nil) -> CaptureRecord {
            let created = now.addingTimeInterval(-age)
            return CaptureRecord(id: id(n), createdAt: created, kind: kind, pixelSize: CGSize(width: w, height: h),
                                 directoryName: directoryName(created, id(n)), pointScale: scale, video: video)
        }
        let movies = URL(fileURLWithPath: "/Users/me/Movies", isDirectory: true)
        let owned = directoryName(now.addingTimeInterval(-45 * day), id(11))
        return [
            record(1, 10, .area, 2880, 1800, scale: 2),
            record(2, 3 * 3600 + 0.25, .window, 1200, 800, scale: 2),
            record(3, day + 2 * 3600, .fullscreen, 1920, 1080),
            record(4, 3 * day, .scrolling, 1440, 5400, scale: 2),
            record(5, 6 * day + 0.5, .timed, 800, 600),
            record(6, 8 * day, .imported, 300, 200, scale: 3),
            record(7, 12 * day, .area, 1280, 720,
                   video: RecordedVideo(location: movies.appendingPathComponent("Cornermark 2026-11-30 at 10.00.00.mp4"), format: .video,
                                        duration: 75.5)),
            record(8, 20 * day, .window, 2560, 1600,
                   video: RecordedVideo(location: movies.appendingPathComponent("Recording.cornermarkvideo", isDirectory: true), format: .project,
                                        duration: 3725.25)),
            record(9, 29.5 * day, .fullscreen, 1920, 1080,
                   video: RecordedVideo(location: movies.appendingPathComponent("Loop ü.gif"), format: .gif, duration: 4)),
            record(10, 30 * day, .area, 640, 480),
            record(11, 45 * day, .fullscreen, 1920, 1080,
                   video: RecordedVideo(location: URL(fileURLWithPath: "/History", isDirectory: true).appendingPathComponent(owned)
                                            .appendingPathComponent("Export.mp4"), format: .video, duration: 12)),
            record(12, 31 * day, .window, 1, 1),
            record(13, 10, .timed, 1024, 768),
        ]
    }

    static func directoryName(_ date: Date, _ id: UUID) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = utc
        f.dateFormat = "yyyy-MM-dd_HHmmss"
        return "\(f.string(from: date))_\(id.uuidString.prefix(8))"
    }

    static func files() -> [String: Data] {
        let records = records()
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-history-golden-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let index = storeWritten(records, root: root)
        let store = try! CaptureStore(root: root)
        L10n.setLanguage(.en, current: Locale(identifier: "en_US"))
        defer { L10n.setLanguage(.en) }
        return [
            "index.json": index,
            "records.json": describe(store).data,
            "filters.json": filters(store).data,
            "sections.json": sections(store).data,
            "prune.json": prune(records).data,
            "directory-names.json": directoryNames().data,
            "texts.json": texts().data,
            "dates.json": dates().data,
            "reads.json": reads().data,
            "README.md": Data(readme.utf8),
        ]
    }

    /// The index as `CaptureStore` itself writes it: a seed index with one extra record is opened, and deleting that
    /// record makes the store write the file again.
    static func storeWritten(_ records: [CaptureRecord], root: URL) -> Data {
        struct Seed: Codable { var version = 1; var records: [CaptureRecord] }
        let extra = CaptureRecord(id: id(99), createdAt: now, kind: .area, pixelSize: CGSize(width: 1, height: 1), directoryName: "extra")
        try! FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try! JSONEncoder().encode(Seed(records: records + [extra])).write(to: root.appendingPathComponent("index.json"))
        let store = try! CaptureStore(root: root)
        try! store.delete(extra.id)
        return try! Data(contentsOf: root.appendingPathComponent("index.json"))
    }

    static func describe(_ store: CaptureStore) -> JSON {
        .array(store.list().map { r in
            let p = store.paths(for: r)
            let rel = { (u: URL) in String(u.path.dropFirst(store.root.path.count + 1)) }
            var o: [String: JSON] = [
                "id": .string(r.id.uuidString), "createdAt": .double(r.createdAt.timeIntervalSinceReferenceDate), "kind": .string(r.kind.rawValue),
                "pixelSize": [.double(r.pixelSize.width), .double(r.pixelSize.height)], "directoryName": .string(r.directoryName),
                "pointScale": .double(r.pointScale), "isRecording": .bool(r.isRecording), "ownsVideo": .bool(r.ownsVideo),
                "opensVideoEditor": .bool(r.opensVideoEditor), "makesGif": .bool(r.video?.format == .video),
                "paths": ["directory": .string(rel(p.directory)), "image": .string(rel(p.image)), "project": .string(rel(p.project)),
                          "assets": .string(rel(p.assets))],
            ]
            if let v = r.video {
                o["video"] = ["location": .string(v.location.absoluteString), "path": .string(v.location.path), "format": .string(v.format.rawValue),
                              "duration": .double(v.duration), "file": .string(v.file.path), "film": .string(v.film.path)]
            }
            return .object(o)
        })
    }

    static func filters(_ store: CaptureStore) -> JSON {
        .array(HistoryFilter.allCases.map { f in
            let ids = store.list(filter: f.captureFilter).map { JSON.string($0.id.uuidString) }
            let count = ids.count
            return ["filter": .int(f.rawValue), "title": .string(f.title), "ids": .array(ids),
                    "count": .string(f == .recordings ? trPlural(one: "{count} recording", other: "{count} recordings", count: count)
                        : trPlural(one: "{count} capture", other: "{count} captures", count: count))]
        })
    }

    /// Day groups at "now" and just after midnight, when yesterday's captures move a group down.
    static func sections(_ store: CaptureStore) -> JSON {
        let midnight = calendar.startOfDay(for: now).addingTimeInterval(30)
        return .array([now, midnight, now.addingTimeInterval(40 * day)].map { at in
            let groups = HistoryGrouping.sections(store.list(), now: at, calendar: calendar)
            return ["now": .double(at.timeIntervalSinceReferenceDate),
                    "sections": .array(groups.map { ["title": .string($0.title), "ids": .array($0.records.map { .string($0.id.uuidString) })] })]
        })
    }

    static func prune(_ records: [CaptureRecord]) -> JSON {
        .array([1, 7, 30, 31, 3650].map { days in
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-prune-\(UUID().uuidString)", isDirectory: true)
            defer { try? FileManager.default.removeItem(at: root) }
            _ = storeWritten(records, root: root)
            let store = try! CaptureStore(root: root)
            let removed = try! store.prune(olderThan: TimeInterval(days) * day, now: now)
            return ["days": .int(days), "removed": .array(removed.map { .string($0.id.uuidString) }),
                    "kept": .array(store.list().map { .string($0.id.uuidString) })]
        })
    }

    static func directoryNames() -> JSON {
        let dates: [TimeInterval] = [0, 818_778_615, 818_778_615.999, 820_454_399.5, -86_400]
        return .array(dates.enumerated().map { i, t in
            let id = UUID(uuidString: ["C0FFEE00-1234-4ABC-8DEF-001122334455", "a1b2c3d4-0000-4000-8000-000000000000"][i % 2])!
            let mine = directoryName(Date(timeIntervalSinceReferenceDate: t), id)
            return ["createdAt": .double(t), "id": .string(id.uuidString), "name": .string(mine)]
        })
    }

    /// The tile's title and length and its spoken label, the window's strings, in a few languages.
    static func texts() -> JSON {
        var rows: [JSON] = []
        let durations: [Double] = [0, 5.9, 59, 60, 75.5, 3599, 3600, 3725.25, 360_000, -3, .nan, .infinity]
        for language in [Language.en, .de, .tr, .ar, .fa, .ja] {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            rows.append([
                "language": .string(language.rawValue),
                "filters": .array(HistoryFilter.allCases.map { .string($0.title) }),
                "kinds": .object(Dictionary(uniqueKeysWithValues: CaptureKind.allCases.map { ($0.rawValue, JSON.string($0.title)) })),
                "nouns": ["video": .string(RecordedVideo.Format.video.noun), "project": .string(RecordedVideo.Format.project.noun),
                          "gif": .string(RecordedVideo.Format.gif.noun)],
                "dimensions": .array([CGSize(width: 2880, height: 1800), CGSize(width: 1, height: 12345)].map { .string(ImageOutput.dimensionText($0)) }),
                "durations": .array(durations.map { ["seconds": .double($0), "text": .string(ImageOutput.durationText($0))] }),
                "counts": .array([0, 1, 2, 5, 21].map {
                    ["count": .int($0), "captures": .string(trPlural(one: "{count} capture", other: "{count} captures", count: $0)),
                     "recordings": .string(trPlural(one: "{count} recording", other: "{count} recordings", count: $0))]
                }),
                "strings": ["title": .string(tr("Capture History")), "empty": .string(tr("No captures yet")), "filter": .string(tr("Filter")),
                            "copy": .string(tr("Copy")), "edit": .string(tr("Edit")), "restore": .string(tr("Show Overlay")),
                            "reveal": .string(tr("Reveal in Finder")), "gif": .string(tr("Convert to GIF")), "delete": .string(tr("Delete")),
                            "today": .string(tr("Today")), "yesterday": .string(tr("Yesterday")), "week": .string(tr("Previous 7 Days")),
                            "earlier": .string(tr("Earlier"))],
                "spoken": [
                    "capture": .string(tr("{kind} capture, {date}", ["kind": CaptureKind.window.title, "date": "12:00"])),
                    "recording": .string(tr("{kind}, {duration}, {date}", ["kind": RecordedVideo.Format.gif.noun, "duration": "0:04", "date": "12:00"])),
                    "recent": .string(tr("{kind} recording, {date}", ["kind": CaptureKind.area.title, "date": "12:00"])),
                ],
            ])
        }
        L10n.setLanguage(.en, current: Locale(identifier: "en_US"))
        return .array(rows)
    }

    /// The date under a tile (`HistoryItem.timeText`, the locale's own calendar) and a recent capture's date in the menu
    /// panel (`MenuPanelModel.dateText`, the user's calendar), in UTC.
    static func dates() -> JSON {
        let instants: [Date] = [now.addingTimeInterval(-5), now.addingTimeInterval(-3 * day - 4000), Date(timeIntervalSinceReferenceDate: 0)]
        var rows: [JSON] = []
        for language in [Language.en, .de, .tr, .ar, .fa, .he, .ja, .th, .hi, .zhHans] {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            rows.append(["language": .string(language.rawValue), "locale": .string(L10n.locale.identifier),
                         "dates": .array(instants.map { at in
                             let tile = DateFormatter()
                             tile.locale = L10n.locale
                             tile.timeZone = utc
                             tile.setLocalizedDateFormatFromTemplate(calendar.isDate(at, inSameDayAs: now) ? "HH:mm:ss" : "d MMM HH:mm")
                             return ["at": .double(at.timeIntervalSinceReferenceDate), "tile": .string(tile.string(from: at)), "menu": .string(menuDate(at))]
                         })])
        }
        L10n.setLanguage(.en, current: Locale(identifier: "en_US"))
        return .array(rows)
    }

    /// The menu panel's `Date.FormatStyle(date: .abbreviated, time: .shortened)` in the Gregorian calendar, written
    /// through its skeleton (`yMMMdjmm` with the hour's default digits) so every process gives the same bytes. Under
    /// XCTest, ICU's pattern for Hindi uses a flexible day period ("दोपहर", `B`) where the app, a plain executable,
    /// writes the a.m./p.m. marker ("अ", `a`); the pattern is written with `a` in both.
    static func menuDate(_ at: Date) -> String {
        let menu = DateFormatter()
        menu.locale = Locale(identifier: L10n.locale.identifier + (L10n.locale.identifier.contains("@") ? ";" : "@") + "calendar=gregorian")
        menu.timeZone = utc
        menu.setLocalizedDateFormatFromTemplate("yMMMdjmm")
        var pattern = "", quoted = false, last: Character?
        for c in menu.dateFormat {
            if c == "'" { quoted.toggle() }
            if !quoted, c == "H" || c == "h", last == c { continue }
            // A flexible day period (B, b) is an a.m./p.m. marker in the app.
            let kept: Character = !quoted && (c == "B" || c == "b") ? "a" : c
            pattern.append(kept)
            last = kept
        }
        menu.dateFormat = pattern
        return menu.string(from: at)
    }

    /// Index files Swift reads, and ones it refuses (and then rebuilds history from the folders).
    static func reads() -> JSON {
        let record = #"{"createdAt":818778615.5,"directoryName":"d","id":"00000000-0000-4000-8000-000000000001","kind":"area","pixelSize":[10,20],"pointScale":2}"#
        let inputs: [(String, String)] = [
            ("minimal", #"{"version":1,"records":[\#(record)]}"#),
            ("empty", #"{"version":1,"records":[]}"#),
            ("unknownKeys", #"{"version":7,"extra":true,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000002","kind":"timed","pixelSize":[1.5,2],"pointScale":1,"note":"x"}]}"#),
            ("lowercaseId", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"abcdef00-0000-4000-8000-000000000002","kind":"area","pixelSize":[1,2],"pointScale":1}]}"#),
            ("video", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000003","kind":"window","pixelSize":[1,2],"pointScale":1,"video":{"duration":2.5,"format":"gif","location":"file:\/\/\/tmp\/a%20b.gif"}}]}"#),
            ("noPointScale", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000004","kind":"area","pixelSize":[1,2]}]}"#),
            ("unknownKind", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000005","kind":"ocr","pixelSize":[1,2],"pointScale":1}]}"#),
            ("unknownFormat", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000006","kind":"area","pixelSize":[1,2],"pointScale":1,"video":{"duration":1,"format":"webm","location":"file:\/\/\/a.webm"}}]}"#),
            ("noVersion", #"{"records":[]}"#),
            ("badId", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"nope","kind":"area","pixelSize":[1,2],"pointScale":1}]}"#),
            ("dateString", #"{"version":1,"records":[{"createdAt":"2026-12-12","directoryName":"d","id":"00000000-0000-4000-8000-000000000007","kind":"area","pixelSize":[1,2],"pointScale":1}]}"#),
            ("nullVideo", #"{"version":1,"records":[{"createdAt":0,"directoryName":"d","id":"00000000-0000-4000-8000-000000000008","kind":"area","pixelSize":[1,2],"pointScale":1,"video":null}]}"#),
            ("notJSON", "index"),
        ]
        struct Index: Codable { var version: Int; var records: [CaptureRecord] }
        return .array(inputs.map { name, text in
            var o: [String: JSON] = ["name": .string(name), "input": .string(text)]
            if let index = try? JSONDecoder().decode(Index.self, from: Data(text.utf8)) {
                o["ids"] = .array(index.records.map { .string($0.id.uuidString) })
                o["paths"] = .array(index.records.map { .string($0.video?.location.path ?? "") })
            } else {
                o["refused"] = true
            }
            return .object(o)
        })
    }

    static let readme = """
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

    """
}
