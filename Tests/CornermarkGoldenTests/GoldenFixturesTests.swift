import XCTest
import CornermarkGolden

/// The fixtures are the Swift app's answers that the Rust port must reproduce. Expected values here come from the
/// Swift tests and harness checks that already pin the same behavior, not from the generator.
final class GoldenFixturesTests: XCTestCase {
    func json(_ files: [String: Data], _ path: String, file: StaticString = #filePath, line: UInt = #line) throws -> Any {
        let data = try XCTUnwrap(files[path], "missing \(path); have \(files.keys.sorted())", file: file, line: line)
        return try JSONSerialization.jsonObject(with: data)
    }

    func testURLActionsRecordTheSwiftParse() throws {
        let files = try Golden.generate(.urlActions)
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
        let fresh = try Golden.generateAll()
        let onDisk = try Golden.read(root)
        XCTAssertEqual(Set(onDisk.keys), Set(fresh.keys), "regenerate with `swift run GoldenFixtures`")
        for (path, data) in fresh where onDisk[path] != data {
            XCTFail("\(path) differs from a fresh run; regenerate with `swift run GoldenFixtures`")
        }
    }

    func testTwoRunsGiveTheSameBytes() throws {
        XCTAssertEqual(try Golden.generateAll(), try Golden.generateAll())
    }

    func testTranslationLookupsMatchTheSwiftRuntime() throws {
        let files = try Golden.generate(.l10n)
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
        let files = try Golden.generate(.selection)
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
}
