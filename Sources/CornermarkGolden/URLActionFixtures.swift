import Foundation
@testable import CornermarkShell

/// `cornermark://` links and what the release build's parser makes of them. The links that name files use paths that
/// never exist, because a real path would differ between machines.
enum URLActionFixtures {
    static let urls: [String] = [
        "cornermark://all-in-one", "cornermark://capture-area", "cornermark://capture-window", "cornermark://capture-fullscreen",
        "cornermark://previous-area", "cornermark://scrolling", "cornermark://ocr", "cornermark://record-screen",
        "cornermark://timer", "cornermark://timer?seconds=7", "cornermark://timer?seconds=0", "cornermark://timer?seconds=999",
        "cornermark://timer?seconds=abc", "cornermark://restore-overlay", "cornermark://hide-overlays", "cornermark://history",
        "cornermark://settings", "cornermark://check-for-updates", "cornermark://whats-new",
        "cornermark:///capture-area", "CORNERMARK://Capture-Area", "cornermark://capture-area/", "cornermark://capture-area?x=1",
        "cornermark://open", "cornermark://open?path=", "cornermark://open?path=relative/path.png",
        "cornermark://open?path=/definitely/not/here.png", "cornermark://open?path=../etc/passwd",
        "cornermark://edit-recording", "cornermark://edit-recording?path=/definitely/not/here",
        "cornermark://record", "cornermark://record?window=42", "cornermark://record?window=42&style=video",
        "cornermark://record?window=42&style=gif", "cornermark://record?window=42&style=bogus", "cornermark://record?window=0",
        "cornermark://record?window=42&display=1", "cornermark://record?display=1", "cornermark://record?display=1&style=video",
        "cornermark://record?x=10&y=20&width=300&height=200", "cornermark://record?display=2&x=10&y=20&width=300&height=200",
        "cornermark://record?x=10&y=20&width=300", "cornermark://record?x=10&y=20&width=-1&height=5",
        "cornermark://record?x=nan&y=20&width=300&height=200",
        "cornermark://record/stop", "cornermark://record/pause", "cornermark://record/resume", "cornermark://record/restart",
        "cornermark://record/discard", "cornermark://RECORD/STOP",
        "cornermark://record/camera", "cornermark://record/camera?shape=circle", "cornermark://record/camera?shape=bogus",
        "cornermark://record/camera?size=large&corner=topLeft", "cornermark://record/camera?corner=center",
        "cornermark://record/camera?mirror=1", "cornermark://record/camera?mirror=2", "cornermark://record/camera?full-screen=on",
        "cornermark://record/camera?full-screen=off", "cornermark://record/camera?full-screen=toggle",
        "cornermark://record/test-window", "cornermark://record/test-window?editor=/definitely/not/here&scene=a",
        "cornermark://bogus", "cornermark://quit", "cornermark://", "https://example.com/capture-area",
        "cornermark-dev://capture-area",
    ]

    static func files() -> [String: Data] {
        let cases: [JSON] = urls.map { s in
            guard let url = URL(string: s) else { return ["url": .string(s), "result": "unparseable URL"] }
            let result: JSON
            switch URLCommand.parse(url, timerSeconds: 5) {
            case .success(let action): result = ["ok": Reflect.json(action)]
            case .failure(let error): result = ["error": Reflect.json(error)]
            }
            return ["url": .string(s), "result": result]
        }
        return ["parses.json": JSON.array(cases).data, "README.md": Data(readme.utf8)]
    }

    static let readme = """
    # URL action parses

    `parses.json` lists `cornermark://` links and the release build's parse, with the default timer at 5 seconds.
    `result` is `{"ok": action}` or `{"error": error}`. Actions and errors are Swift enums written as
    `{"case": name, ...}`: a labelled payload keeps its labels and a single unlabelled one is `value`.
    Links that name a file use paths that do not exist; the success path for `open` and `edit-recording`
    depends on the file system and is covered by the Rust tests themselves.

    """
}
