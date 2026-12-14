import CoreGraphics
import Foundation
import CornermarkCore
@testable import CornermarkEditor
@testable import CornermarkShell

/// What the Swift app leaves behind for the Rust app to import on its first launch: its preferences file, written by the
/// app's own stores through `UserDefaults` (cfprefsd writes the binary plist), and a capture history folder written by
/// `CaptureStore`. `expected.json` is what Swift itself reads back from them. Every value is fixed, and the defaults live in a
/// scratch folder (an absolute-path suite), never in `~/Library/Preferences`.
enum MigrationFixtures {
    static let now = Date(timeIntervalSinceReferenceDate: 818_778_615)

    static func id(_ n: Int) -> UUID { UUID(uuidString: String(format: "00000000-0000-4000-8000-%012X", n))! }

    static func files() -> [String: Data] {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-migration-golden-\(UUID().uuidString)", isDirectory: true)
        try! FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        var files: [String: Data] = ["README.md": Data(readme.utf8)]
        let (plist, expected) = preferences(scratch)
        files["local.emretufan.cornermark.plist"] = plist
        var expect = expected
        let history = scratch.appendingPathComponent("History", isDirectory: true)
        expect["history"] = writeHistory(history)
        for (path, data) in try! Golden.read(history) { files["History/" + path] = data }
        files["expected.json"] = JSON.object(expect).data
        return files
    }

    /// The app's stores write into a defaults suite that is a file in `scratch`, as they write the real one.
    static func preferences(_ scratch: URL) -> (Data, [String: JSON]) {
        let domain = scratch.appendingPathComponent("local.emretufan.cornermark").path
        let defaults = UserDefaults(suiteName: domain)!
        defer { defaults.removePersistentDomain(forName: domain) }
        let settings: Settings = MainActor.assumeIsolated {
            let store = SettingsStore(defaults: defaults)
            store.update { s in
                s.afterCapture = [.copy, .save]
                s.saveFolder = "~/Pictures/Shots"
                s.imageFormat = .jpeg
                s.playSound = false
                s.customShortcuts["area"] = HotKey(keyCode: 40, modifiers: 6144)
                s.disabledShortcuts = ["ocr"]
                s.overlayCorner = .topLeft
                s.autoCloseSeconds = 0
                s.timerSeconds = 9
                s.retentionDays = 7
                s.lastRunVersion = "0.6.0"
                s.language = .tr
                s.recording.fps = 30
                s.recording.audio.microphone = true
                s.recording.audio.voiceCleanup = false
            }
            return SettingsStore(defaults: defaults).value
        }
        let prefs = EditorPreferences(defaults: defaults)
        prefs.favoriteColors = [RGBA(1, 0, 0), RGBA(0.2, 0.4, 0.6, 0.5)]
        prefs.stylePresets = [StylePreset(id: id(1), name: "Thick red", tool: "arrow",
                                          style: ToolStyle(color: RGBA(1, 0, 0), width: 8, arrowStyle: .classic))]
        var background = BackgroundStyle()
        background.fill = .gradient(RGBA(0.1, 0.2, 0.3), RGBA(0.9, 0.8, 0.7), angleDegrees: 45)
        background.padding = 32
        prefs.backgroundPresets = [BackgroundPreset(id: id(2), name: "Dusk", style: background),
                                   BackgroundPreset(id: id(3), name: "Plain", style: BackgroundStyle())]
        defaults.set(true, forKey: RecordingSourceToggles.inputAskedKey)
        // `JSONEncoder` writes keys in an order that changes from run to run; the same values with sorted keys keep the
        // fixture's bytes stable. The import copies whatever bytes it finds, so the order changes nothing it does.
        for key in [SettingsStore.key, "cornermark.palette.favorites", "cornermark.presets.style", "cornermark.presets.background"] {
            let value = try! JSONSerialization.jsonObject(with: defaults.data(forKey: key)!)
            defaults.set(try! JSONSerialization.data(withJSONObject: value, options: [.sortedKeys]), forKey: key)
        }
        CFPreferencesAppSynchronize(domain as CFString)
        let plist = try! Data(contentsOf: URL(fileURLWithPath: domain + ".plist"))

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let read = EditorPreferences(defaults: defaults)
        let raw = { (key: String) in JSON.string(String(decoding: defaults.data(forKey: key)!, as: UTF8.self)) }
        return (plist, [
            "settings": raw(SettingsStore.key),
            "settingsRead": .string(String(decoding: try! encoder.encode(settings), as: UTF8.self)),
            "editor": ["cornermark.palette.favorites": raw("cornermark.palette.favorites"),
                       "cornermark.presets.style": raw("cornermark.presets.style"),
                       "cornermark.presets.background": raw("cornermark.presets.background")],
            "editorRead": ["favorites": .int(read.favoriteColors.count), "stylePresets": .array(read.stylePresets.map { .string($0.name) }),
                           "backgroundPresets": .array(read.backgroundPresets.map { .string($0.name) })],
            "inputMonitoringAsked": .bool(defaults.bool(forKey: RecordingSourceToggles.inputAskedKey)),
        ])
    }

    /// Three captures and a recording, written the way `CaptureStore` keeps them: each folder holds its `image.png`, and the
    /// store writes the index itself (a seed with one extra record is opened, and deleting that record rewrites it).
    static func writeHistory(_ root: URL) -> JSON {
        struct Seed: Codable { var version = 1; var records: [CaptureRecord] }
        func record(_ n: Int, _ age: TimeInterval, _ kind: CaptureKind, _ w: Int, _ h: Int, video: RecordedVideo? = nil) -> CaptureRecord {
            let created = now.addingTimeInterval(-age)
            return CaptureRecord(id: id(n), createdAt: created, kind: kind, pixelSize: CGSize(width: w, height: h),
                                 directoryName: HistoryFixtures.directoryName(created, id(n)), pointScale: 2, video: video)
        }
        let records = [
            record(10, 60, .area, 4, 3),
            record(11, 3600.5, .window, 6, 4),
            record(12, 86_400 * 3, .fullscreen, 8, 5),
            record(13, 86_400 * 4, .area, 8, 5,
                   video: RecordedVideo(location: URL(fileURLWithPath: "/Users/me/Movies/Clip ü.mp4"), format: .video, duration: 12.5)),
        ]
        try! FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        for (i, r) in records.enumerated() {
            let dir = root.appendingPathComponent(r.directoryName, isDirectory: true)
            try! FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let image = Images.solid(Int(r.pixelSize.width), Int(r.pixelSize.height), RGBA(Double(i) / 4, 0.5, 1 - Double(i) / 4))
            try! Images.png(image).write(to: dir.appendingPathComponent("image.png"))
        }
        let extra = CaptureRecord(id: id(99), createdAt: now, kind: .area, pixelSize: CGSize(width: 1, height: 1), directoryName: "extra")
        try! JSONEncoder().encode(Seed(records: records + [extra])).write(to: root.appendingPathComponent("index.json"))
        let store = try! CaptureStore(root: root)
        try! store.delete(extra.id)
        let reopened = try! CaptureStore(root: root)
        return .array(reopened.list().map { .string($0.id.uuidString) })
    }

    static let readme = """
    # Migration (importing the Swift app's data)

    What the Swift app leaves on disk and what it reads back from it, for the Rust app's one-time import (ticket M1).

    - `local.emretufan.cornermark.plist`: the app's preferences file. `SettingsStore` and `EditorPreferences` write through
      `UserDefaults` (an absolute-path suite in a scratch folder, so cfprefsd writes it exactly as it writes
      `~/Library/Preferences/<bundle id>.plist`): `cornermark.settings`, `cornermark.palette.favorites`,
      `cornermark.presets.style` and `cornermark.presets.background` (JSON as Data), and `cornermark.inputMonitoringAsked`.
      `JSONEncoder` orders keys differently on every run, so the stored JSON values are rewritten with sorted keys (same
      values) to keep the file's bytes stable.
    - `History/`: a capture history as `CaptureStore` keeps it (`index.json` plus one folder per capture with `image.png`).
    - `expected.json`: `settings` and `editor` are the stored JSON values as they are; `settingsRead` is the settings the app
      reads back from them, encoded with sorted keys; `editorRead` what the editor reads back (favourite count, preset
      names); `inputMonitoringAsked` the stored flag; `history` the ids `CaptureStore.list()` returns, newest first.

    """
}
