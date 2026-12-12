import ImageIO
import XCTest
import CornermarkGolden

/// The fixtures are the Swift app's answers that the Rust port must reproduce. Expected values here come from the
/// Swift tests and harness checks that already pin the same behavior, not from the generator.
final class GoldenFixturesTests: XCTestCase {
    /// One full run shared by the tests, because a run takes a while in a debug build.
    nonisolated(unsafe) static var cache: [String: Data]?
    static func all() throws -> [String: Data] {
        if let cache { return cache }
        let files = try Golden.generateAll()
        cache = files
        return files
    }
    static func generated(_ category: Golden.Category) throws -> [String: Data] {
        try all().filter { $0.key.hasPrefix(category.rawValue + "/") }
    }

    func json(_ files: [String: Data], _ path: String, file: StaticString = #filePath, line: UInt = #line) throws -> Any {
        let data = try XCTUnwrap(files[path], "missing \(path); have \(files.keys.sorted())", file: file, line: line)
        return try JSONSerialization.jsonObject(with: data)
    }

    func testURLActionsRecordTheSwiftParse() throws {
        let files = try Self.generated(.urlActions)
        let cases = try XCTUnwrap(try json(files, "url-actions/parses.json") as? [[String: Any]])
        func result(_ url: String) -> NSDictionary? {
            (cases.first { $0["url"] as? String == url }?["result"] as? NSDictionary)
        }
        XCTAssertEqual(result("cornermark://timer?seconds=999"),
                       ["ok": ["case": "capture", "value": ["case": "timed", "seconds": 60]]] as NSDictionary)
        XCTAssertEqual(result("CORNERMARK://Capture-Area"), ["ok": ["case": "capture", "value": ["case": "area"]]] as NSDictionary)
        XCTAssertEqual(result("cornermark://bogus"), ["error": ["case": "unknownPath", "value": "bogus"]] as NSDictionary)
        XCTAssertEqual(result("cornermark://"), ["error": ["case": "missingPath"]] as NSDictionary)
    }

    func testWritingReplacesTheFixtureFolderAndDropsStaleFiles() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("golden-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("old"), withIntermediateDirectories: true)
        try Data("stale".utf8).write(to: root.appendingPathComponent("old/gone.json"))

        try Golden.write(["a/b.json": Data("1".utf8), "c.txt": Data("2".utf8)], to: root)

        XCTAssertEqual(try Data(contentsOf: root.appendingPathComponent("a/b.json")), Data("1".utf8))
        XCTAssertEqual(try Data(contentsOf: root.appendingPathComponent("c.txt")), Data("2".utf8))
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.appendingPathComponent("old").path))
    }

    /// The checked-in fixtures are what the generator makes now, so a Swift change that moves an answer fails here
    /// until the fixtures are regenerated with `swift run GoldenFixtures`.
    func testCheckedInFixturesMatchAFreshRun() throws {
        let root = Golden.defaultRoot(packageFile: #filePath)
        let fresh = try Self.all()
        let onDisk = try Golden.read(root)
        XCTAssertEqual(Set(onDisk.keys), Set(fresh.keys), "regenerate with `swift run GoldenFixtures`")
        for (path, data) in fresh where onDisk[path] != data {
            XCTFail("\(path) differs from a fresh run; regenerate with `swift run GoldenFixtures`")
        }
    }

    func testTwoRunsGiveTheSameBytes() throws {
        let again = try Golden.generateAll()
        let first = try Self.all()
        XCTAssertEqual(Set(again.keys), Set(first.keys))
        for (path, data) in first where again[path] != data { XCTFail("\(path) changed between two runs") }
    }

    func testTranslationLookupsMatchTheSwiftRuntime() throws {
        let files = try Self.generated(.l10n)
        let categories = try XCTUnwrap(try json(files, "l10n/plural-categories.json") as? [String: [String: String]])
        XCTAssertEqual(categories["ar"]?["2"], "two")
        XCTAssertEqual(categories["ru"]?["21"], "one")
        XCTAssertEqual(categories["fr"]?["1000000"], "many")
        XCTAssertEqual(categories.count, 40)

        let lookups = try XCTUnwrap(try json(files, "l10n/lookups.json") as? [String: [[String: Any]]])
        func output(_ lang: String, _ key: String, count: Int? = nil) -> String? {
            lookups[lang]?.first { $0["key"] as? String == key && $0["count"] as? Int == count }?["output"] as? String
        }
        XCTAssertEqual(output("tr", "General"), "Genel")
        XCTAssertEqual(output("tr", "{count} days", count: 3), "3 gün")
        XCTAssertEqual(output("ar", "{count} seconds", count: 2), "ثانيتان")
        XCTAssertEqual(output("en", "{count} days", count: 1), "1 day")
    }

    func testSelectionTracesRecordEveryStateTheMachinePasses() throws {
        let files = try Self.generated(.selection)
        let trace = try XCTUnwrap(try json(files, "selection/immediate-area-drag.json") as? [String: Any])
        let steps = try XCTUnwrap(trace["steps"] as? [[String: Any]])
        XCTAssertEqual((steps.first?["state"] as? NSDictionary), ["case": "armed"] as NSDictionary)
        let last = try XCTUnwrap(steps.last?["state"] as? NSDictionary)
        XCTAssertEqual(last.value(forKeyPath: "value.case") as? String, "capture")
        XCTAssertEqual(last.value(forKeyPath: "value.value0.value.rect") as? NSDictionary,
                       ["x": 100, "y": 80, "width": 200, "height": 120] as NSDictionary)

        let shift = try XCTUnwrap(try json(files, "selection/immediate-shift-square.json") as? [String: Any])
        let shiftSteps = try XCTUnwrap(shift["steps"] as? [[String: Any]])
        XCTAssertEqual(shiftSteps[2]["liveRect"] as? NSDictionary, ["x": 100, "y": 100, "width": 200, "height": 200] as NSDictionary)
        XCTAssertEqual(shiftSteps[3]["liveRect"] as? NSDictionary, ["x": 100, "y": 100, "width": 200, "height": 60] as NSDictionary)
    }

    func testRenderedDocumentsMatchTheRendererTests() throws {
        let files = try Self.generated(.render)
        let shadow = try PNG(XCTUnwrap(files["render/background-solid-shadow.png"]))
        XCTAssertEqual(shadow.size, [228, 228])
        XCTAssertEqual(shadow[114, 114].r, 128, accuracy: 2)
        XCTAssertGreaterThan(shadow[2, 2].r, 250)
        XCTAssertLessThan(shadow[114, 172].r, shadow[114, 56].r - 15, "shadow falls below the content")
        XCTAssertNotNil(files["render/background-solid-shadow.document.json"])
        XCTAssertNotNil(files["render/inputs/gray-100.png"])
        XCTAssertTrue(files.keys.contains { $0.hasPrefix("render/annotation-pixelate") })
    }

    func testAreaCapturesComposeAcrossDisplays() throws {
        let files = try Self.generated(.capture)
        let both = try XCTUnwrap(try json(files, "capture/areas.json") as? [[String: Any]])
        let across = try XCTUnwrap(both.first { $0["name"] as? String == "across-displays" })
        XCTAssertEqual(across["pointScale"] as? Double, 2, "the sharper display sets the scale")
        let png = try PNG(XCTUnwrap(files["capture/across-displays.png"]))
        XCTAssertEqual(png.size, [400, 200])
    }
    func testScrollStitchesRecordOutcomesAndTheStitchedPage() throws {
        let files = try Self.generated(.stitch)
        let clean = try XCTUnwrap(try json(files, "stitch/overlapping-slices.json") as? [String: Any])
        let outcomes = try XCTUnwrap(clean["outcomes"] as? [NSDictionary])
        XCTAssertEqual(outcomes, [["case": "started"], ["case": "appended", "lines": 140], ["case": "appended", "lines": 160],
                                  ["case": "appended", "lines": 90], ["case": "appended", "lines": 210], ["case": "appended", "lines": 100]])
        XCTAssertEqual(clean["lineCount"] as? Int, 1000)
        XCTAssertEqual(try PNG(XCTUnwrap(files["stitch/overlapping-slices.png"])).size, [60, 1000])
        XCTAssertNotNil(files["stitch/overlapping-slices/frame-0.png"])
    }

    func testVideoTracksFollowTheProjectsZoomsAndPointer() throws {
        let files = try Self.generated(.video)
        XCTAssertNotNil(files["video/projects/zoom-follow.project.json"])
        let zoom = try XCTUnwrap(try json(files, "video/tracks/zoom-follow.json") as? [String: Any])
        let samples = try XCTUnwrap(zoom["samples"] as? [[String: Any]])
        func crop(at t: Double) -> NSDictionary? {
            samples.first { abs(($0["t"] as? Double ?? -1) - t) < 1e-9 }.flatMap { ($0["state"] as? NSDictionary)?["crop"] as? NSDictionary }
        }
        XCTAssertEqual(crop(at: 0.5), ["x": 0, "y": 0, "width": 1, "height": 1], "before the zoom the whole picture shows")
        XCTAssertEqual(crop(at: 4)?["width"] as? Double ?? 0, 0.5, accuracy: 1e-9, "a 2x zoom shows half the width")

        let natural = try XCTUnwrap(try json(files, "video/tracks/cursor-natural.json") as? [String: Any])
        let first = try XCTUnwrap((natural["samples"] as? [[String: Any]])?.first?["state"] as? NSDictionary)
        XCTAssertEqual(first.value(forKeyPath: "cursor.x") as? Double, 400, "natural motion starts on the recorded pointer")
    }

    func testExportPlansAndCompositedFrames() throws {
        let files = try Self.generated(.video)
        let plans = try XCTUnwrap(try json(files, "video/export-plans.json") as? [[String: Any]])
        let plain = try XCTUnwrap(plans.first { $0["project"] as? String == "plan-1280x720" && $0["settings"] as? String == "original-high" && $0["sourceBytes"] is NSNull })
        XCTAssertEqual(plain["width"] as? Int, 1280); XCTAssertEqual(plain["height"] as? Int, 720)
        XCTAssertEqual(plain["fps"] as? Int, 60); XCTAssertEqual(plain["frameCount"] as? Int, 120)

        let frames = try XCTUnwrap(try json(files, "video/frames.json") as? [[String: Any]])
        let frame = try XCTUnwrap(frames.first)
        let png = try PNG(XCTUnwrap(files["video/" + (frame["image"] as? String ?? "")]))
        XCTAssertEqual(png.size, [frame["width"] as? Int ?? 0, frame["height"] as? Int ?? 0])
    }

    func testVoiceCleanupRendersLevelToTheTargetLoudness() throws {
        let files = try Self.generated(.voice)
        let renders = try XCTUnwrap(try json(files, "voice/renders.json") as? [[String: Any]])
        let leveled = renders.filter { ($0["chain"] as? String)?.contains("leveling") == true }
        XCTAssertFalse(leveled.isEmpty)
        for row in leveled {
            XCTAssertEqual(row["outputLoudness"] as? Double ?? 0, -16, accuracy: 0.5, "Leveling brings \(row["input"] ?? "") to -16 LUFS")
        }
        let wav = try XCTUnwrap(files["voice/hum-and-tone/low-cut.wav"])
        XCTAssertEqual(String(decoding: wav.prefix(4), as: UTF8.self), "RIFF")
        XCTAssertEqual(wav.count, 44 + 48_000 * 4, "same length as the 1 s input")
    }

    func testMigrationPreferencesAreTheBinaryPlistTheStoresWrote() throws {
        let files = try Self.generated(.migration)
        let plist = try XCTUnwrap(files["migration/local.emretufan.cornermark.plist"])
        XCTAssertEqual(String(decoding: plist.prefix(8), as: UTF8.self), "bplist00")
        let top = try XCTUnwrap(try PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any])
        let settings = try XCTUnwrap(top["cornermark.settings"] as? Data)
        let decoded = try XCTUnwrap(try JSONSerialization.jsonObject(with: settings) as? [String: Any])
        XCTAssertEqual(decoded["timerSeconds"] as? Int, 9)
        XCTAssertEqual(decoded["language"] as? String, "tr")
        XCTAssertEqual(top["cornermark.inputMonitoringAsked"] as? Bool, true)
        let expected = try XCTUnwrap(try json(files, "migration/expected.json") as? [String: Any])
        XCTAssertEqual((expected["history"] as? [String])?.count, 4)
        XCTAssertEqual((expected["editorRead"] as? [String: Any])?["backgroundPresets"] as? [String], ["Dusk", "Plain"])
        XCTAssertNotNil(files["migration/History/index.json"])
    }
}

/// A decoded PNG with its pixels in RGBA8, top row first.
struct PNG {
    let width: Int, height: Int
    let bytes: [UInt8]
    var size: [Int] { [width, height] }

    init(_ data: Data) throws {
        let source = try XCTUnwrap(CGImageSourceCreateWithData(data as CFData, nil))
        let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil))
        width = image.width; height = image.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let ctx = try XCTUnwrap(CGContext(data: &bytes, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                          space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        self.bytes = bytes
    }

    subscript(x: Int, y: Int) -> (r: Double, g: Double, b: Double, a: Double) {
        let i = (y * width + x) * 4
        return (Double(bytes[i]), Double(bytes[i + 1]), Double(bytes[i + 2]), Double(bytes[i + 3]))
    }
}
