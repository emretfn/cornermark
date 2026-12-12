import CornermarkGolden
import Foundation

// swift run GoldenFixtures [category ...]
// Regenerates fixtures/golden from the Swift code. With no category it rewrites the whole folder; with categories it
// rewrites only those subfolders.
let root = Golden.defaultRoot(packageFile: #filePath)
let args = Array(CommandLine.arguments.dropFirst())
// swift run GoldenFixtures install-update <Cornermark.app>: the Swift updater against a fake release (rust/scripts/check-swift-update.sh).
if args.first == "install-update", args.count == 2 {
    exit(UpdateHarness.run(bundle: URL(fileURLWithPath: args[1])))
}
do {
    if args.isEmpty {
        let files = try Golden.generateAll()
        try Golden.write(files, to: root)
        print("wrote \(files.count) files to \(root.path)")
    } else {
        for name in args {
            guard let category = Golden.Category(rawValue: name) else {
                FileHandle.standardError.write(Data("unknown category \(name); have \(Golden.Category.allCases.map(\.rawValue))\n".utf8))
                exit(2)
            }
            let files = try Golden.generate(category).mapKeys { String($0.dropFirst(category.rawValue.count + 1)) }
            try Golden.write(files, to: root.appendingPathComponent(category.rawValue))
            print("wrote \(files.count) files to \(root.appendingPathComponent(category.rawValue).path)")
        }
    }
} catch {
    FileHandle.standardError.write(Data("GoldenFixtures failed: \(error)\n".utf8))
    exit(1)
}

extension Dictionary {
    func mapKeys(_ f: (Key) -> Key) -> [Key: Value] { Dictionary(uniqueKeysWithValues: map { (f($0.key), $0.value) }) }
}
