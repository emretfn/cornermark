import CornermarkL10n

/// Strings only the Windows build of the Rust port shows (docs/windows-deviations.md, decided
/// 2026-12-14). The macOS app never reads them: they are here so `swift run L10nCheck` keeps the
/// keys in Localization/en.json, which is generated from this code, and checks every catalog has
/// them. `wording` is never evaluated by the app.
enum WindowsWording {
    static var wording: [String] {
        [
            tr("Ctrl", context: "Windows key name"),
            tr("Alt", context: "Windows key name"),
            tr("Shift", context: "Windows key name"),
            tr("Win", context: "Windows key name"),
            tr("Enter", context: "Windows key name"),
            tr("Show in Explorer"),
            tr("Add {ctrl}, {alt}, {shift} or {win}"),
            tr("Taken by another app or Windows"),
            tr("Open Settings"),
            tr("Turn on microphone access in Settings > Privacy & security > Microphone."),
            tr("Turn on camera access in Settings > Privacy & security > Camera."),
            tr("Your voice is not recorded. Turn on microphone access in Settings > Privacy & security > Microphone, then try again."),
            tr("Recordings leave the camera out. Turn on camera access in Settings > Privacy & security > Camera."),
            tr("Turn on microphone access in Settings to record your voice"),
            tr("Records what your PC plays, with no extra software. Cornermark’s own sounds are left out."),
            tr("Records what your PC plays. Record GIF never records sound."),
            tr("Anywhere on your PC"),
            tr("Shortcuts only shows keys pressed with {ctrl} or {win}."),
            tr("Only keys pressed with {ctrl} or {win}"),
            tr("Save image… ({shortcut})"),
            tr("Copy ({shortcut})"),
            tr("Zoom out ({shortcut})"),
            tr("Zoom in ({shortcut})"),
            tr("Fit to window ({shortcut})"),
            tr("Drag the rendered image into Explorer or any app"),
            tr("Split Clip at Playhead ({shortcut})"),
            tr("Your edits are saved when you close the window. Press {shortcut} to save now."),
            tr("Left and Right move the playhead a frame. {alt} with Left or Right moves the clip's start, {both} its end. {shift} makes each step a second."),
        ]
    }
}
