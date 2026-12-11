import Foundation

/// The golden fixtures: what the Swift app answers for fixed inputs, written as files the Rust port's tests read.
/// Every category is a pure function of the code, so running it twice gives the same bytes.
public enum Golden {
    public enum Category: String, CaseIterable, Sendable {
        case urlActions = "url-actions"
        case l10n
        case selection
        case render
        case capture
        case stitch
        case video
        case voice
    }

    /// Files by path relative to the fixture root, such as `url-actions/parses.json`.
    public static func generate(_ category: Category) throws -> [String: Data] {
        let files: [String: Data]
        switch category {
        case .urlActions: files = URLActionFixtures.files()
        case .l10n: files = L10nFixtures.files()
        case .selection: files = SelectionFixtures.files()
        case .render: files = RenderFixtures.files()
        case .capture: files = CaptureFixtures.files()
        case .stitch: files = StitchFixtures.files()
        case .video: files = VideoFixtures.files()
        case .voice: files = try VoiceFixtures.files()
        }
        return Dictionary(uniqueKeysWithValues: files.map { (category.rawValue + "/" + $0.key, $0.value) })
    }

    public static func generateAll() throws -> [String: Data] {
        var all: [String: Data] = [:]
        for category in Category.allCases { all.merge(try generate(category)) { a, _ in a } }
        return all
    }
}

extension Golden {
    /// `fixtures/golden` at the root of the package that holds `file`, found by walking up to `Package.swift`.
    public static func defaultRoot(packageFile file: String) -> URL {
        var dir = URL(fileURLWithPath: file).deletingLastPathComponent()
        while dir.path != "/" && !FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
            dir.deleteLastPathComponent()
        }
        return dir.appendingPathComponent("fixtures/golden", isDirectory: true)
    }

    /// Replaces everything under `root` with `files`, so a fixture the generator no longer makes does not linger.
    public static func write(_ files: [String: Data], to root: URL) throws {
        let fm = FileManager.default
        if fm.fileExists(atPath: root.path) { try fm.removeItem(at: root) }
        for (path, data) in files {
            let url = root.appendingPathComponent(path)
            try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: url)
        }
    }

    /// Every file under `root`, by path relative to it. Hidden files such as `.DS_Store` are left out.
    public static func read(_ root: URL) throws -> [String: Data] {
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path + "/"
        guard let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey], options: [.skipsHiddenFiles]) else { return [:] }
        var out: [String: Data] = [:]
        for case let url as URL in walker where (try url.resourceValues(forKeys: [.isRegularFileKey])).isRegularFile == true {
            let path = url.standardizedFileURL.resolvingSymlinksInPath().path
            out[String(path.dropFirst(base.count))] = try Data(contentsOf: url)
        }
        return out
    }
}
