import Foundation
@testable import CornermarkShell

/// The settings value as the Swift app stores it (`cornermark.settings` in its defaults): what a fresh install writes, and
/// what stored values of every shape read back as. The Rust port keeps the same JSON, so the migration can copy it as is.
enum SettingsFixtures {
    /// Stored values to read. Each is decoded the way `SettingsStore` decodes the defaults value, then written again.
    static let inputs: [String] = [
        #"{}"#,
        #"{"timerSeconds": 9, "unknownFutureKey": 1}"#,
        #"{"timerSeconds": "soon", "overlayCorner": "middle"}"#,
        #"{"timerSeconds": 0, "retentionDays": 99999, "autoCloseSeconds": 0.2}"#,
        #"{"timerSeconds": 61, "retentionDays": 0, "autoCloseSeconds": 900}"#,
        #"{"autoCloseSeconds": 0}"#,
        #"{"autoCloseSeconds": -3}"#,
        #"{"autoCloseSeconds": 15}"#,
        #"{"afterCapture": 12, "saveFolder": "~/Pictures/Shots", "imageFormat": "jpeg", "playSound": false, "launchAtLogin": true}"#,
        #"{"afterCapture": "copy"}"#,
        #"{"customShortcuts": {"area": {"keyCode": 40, "modifiers": 6144}}, "disabledShortcuts": ["ocr"]}"#,
        #"{"customShortcuts": {"area": {"keyCode": 40}}}"#,
        #"{"overlayCorner": "topLeft", "overlaySize": "large", "windowShadow": false, "checkForUpdatesAutomatically": false}"#,
        #"{"lastRunVersion": "0.6.0", "language": "tr"}"#,
        #"{"language": "pt-BR"}"#,
        #"{"language": "klingon"}"#,
        #"{"recording": {"fps": 45, "countdown": 4}}"#,
        #"{"recording": {"fps": 24, "countdown": 8}}"#,
        #"{"recording": {"fps": 120, "countdown": 99}}"#,
        #"{"recording": {"quality": "low", "density": "standard", "limit": "fullHD", "showCursor": false, "showQuickAccess": false, "dimOutside": false, "hideDesktopIcons": true, "hideNotifications": false}}"#,
        #"{"recording": {"quality": "ultra", "limit": "8k"}}"#,
        #"{"recording": {"clicks": {"isVisible": true, "color": "red", "style": "filled", "size": "large", "animates": false}}}"#,
        #"{"recording": {"clicks": {"color": "purple"}}}"#,
        #"{"recording": {"keystrokes": {"isVisible": true, "keys": "all", "position": "topCenter", "size": "small", "theme": "light"}}}"#,
        #"{"recording": {"keystrokes": {"position": "center"}}}"#,
        #"{"recording": {"camera": {"isVisible": true, "shape": "square", "size": "large", "position": "topRight", "isMirrored": false}}}"#,
        #"{"recording": {"camera": {"corner": "topLeft", "fullScreen": [{"from": 1, "to": 2}]}}}"#,
        #"{"recording": {"camera": "on"}}"#,
        #"{"recording": {"audio": {"microphone": true, "microphoneID": "BuiltInMicrophoneDevice", "mono": false, "voiceCleanup": false, "systemAudio": true}}}"#,
        #"{"recording": {"audio": {"microphone": "yes"}}}"#,
        #"{"recording": 5}"#,
    ]

    static func files() -> [String: Data] {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        func stored(_ s: Settings) -> String { String(decoding: try! encoder.encode(s), as: UTF8.self) }
        let reads: [JSON] = inputs.map { input in
            let settings = (try? JSONDecoder().decode(Settings.self, from: Data(input.utf8))) ?? Settings()
            return ["input": .string(input), "stored": .string(stored(settings))]
        }
        return [
            "defaults.json": JSON.object(["stored": .string(stored(Settings()))]).data,
            "reads.json": JSON.array(reads).data,
            "README.md": Data(readme.utf8),
        ]
    }

    static let readme = """
    # Settings

    The Swift app keeps every setting in one JSON value, `cornermark.settings` in its defaults (`SettingsStore`).
    `stored` strings are the exact bytes its `JSONEncoder` writes, with sorted keys: Rust must write the same
    JSON (compared as values, numbers by value), so the migration can copy the stored value across unchanged.

    - `defaults.json`: what a fresh install stores.
    - `reads.json`: stored values (`input`) and what the app makes of them, written again (`stored`). Decoding is
      per key: a missing or wrongly typed key takes its default, unknown keys are dropped, and the result is
      normalized (timer 1–60 s, history 1–3650 days, auto-close 0 or 1–600 s, frame rate and countdown snapped to
      the offered choices, the camera's full-screen spans dropped).

    """
}
