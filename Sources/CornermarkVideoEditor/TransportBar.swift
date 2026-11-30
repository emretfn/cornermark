import AppKit
import CornermarkDesign
import CornermarkL10n

/// What the editor says while the cleaned Microphone track is being made: the same words in the transport bar and the Audio section.
enum CleanupNotice {
    static var text: String { tr("Cleaning up voice…") }
    /// What the preview plays meanwhile: the recorded microphone, or the sound cleaned for the settings before.
    static func tip(playsRecorded: Bool) -> String {
        playsRecorded ? tr("The preview plays the original microphone until cleanup finishes.")
            : tr("The preview plays the previous sound until cleanup finishes.")
    }
}

/// The row under the preview: the time on the left, and beside it a spinner with Cleaning up voice… while the cleaned microphone is
/// made; go to start, a round play or pause and go to end centred under the picture;
/// the clip edits at the playhead, the volume and the preview-only switch on the right.
final class TransportBar: NSView {
    enum Command { case start, toggle, end, split, delete, mute, previewOnly }

    static let height: CGFloat = 44

    var onCommand: (Command) -> Void = { _ in }
    var onVolume: (Float) -> Void = { _ in }

    let startButton = IconButton(symbol: "backward.end.fill", label: tr("Go to Start"))
    let playButton = IconButton(symbol: "play.fill", label: tr("Play (Space)"), size: .large, tone: .round)
    let pauseButton = IconButton(symbol: "pause.fill", label: tr("Pause (Space)"), size: .large, tone: .round)
    let endButton = IconButton(symbol: "forward.end.fill", label: tr("Go to End"))
    let splitButton = IconButton(symbol: "scissors", label: tr("Split Clip at Playhead (\u{2318}B)"))
    let deleteButton = IconButton(symbol: "trash", label: tr("Delete Clip (\u{232B})"))
    let muteButton = IconButton(symbol: "speaker.wave.2.fill", label: tr("Mute"))
    let unmuteButton = IconButton(symbol: "speaker.slash.fill", label: tr("Unmute"))
    let volume = Slider()
    let fullButton = IconButton(symbol: "arrow.up.left.and.arrow.down.right", label: tr("Full Screen Preview"))
    let exitFullButton = IconButton(symbol: "arrow.down.right.and.arrow.up.left", label: tr("Exit Full Screen Preview (Esc)"))
    let time = NSTextField.label(tr("{current} / {duration}", ["current": Timecode.text(0), "duration": Timecode.text(0)]), style: DS.Text.readout, color: DS.Color.textPrimary)
    /// Beside the time, whatever section is open, so the preview's sound never changes without a word.
    let cleanup = NSStackView()
    private let cleanupSpinner = NSProgressIndicator()
    private let cleanupText = NSTextField.label(CleanupNotice.text, style: DS.Text.caption, color: DS.Color.textSecondary)
    /// What the preview plays while the cleaned microphone is made, nil while the warning is off.
    private var cleanupTip: String?
    /// The widths of the spinner, and of the spinner with its words, measured when the warning turns on, not on every frame. The words
    /// are set once per bar, which is built again for a new language.
    private var spinnerWidth: CGFloat = 0
    private var cleanupWidth: CGFloat = 0
    private var motionObserver: NSObjectProtocol?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        let ids: [(IconButton, String, Command)] = [
            (startButton, "video.start", .start), (playButton, "video.play", .toggle), (pauseButton, "video.pause", .toggle),
            (endButton, "video.end", .end), (splitButton, "video.split", .split), (deleteButton, "video.deleteClip", .delete),
            (muteButton, "video.mute", .mute), (unmuteButton, "video.unmute", .mute),
            (fullButton, "video.fullscreen", .previewOnly), (exitFullButton, "video.exitFullscreen", .previewOnly),
        ]
        for (b, id, command) in ids {
            b.setAccessibilityIdentifier(id)
            b.onPress { [unowned self] in onCommand(command) }
        }
        volume.minValue = 0
        volume.maxValue = 1
        volume.doubleValue = 1
        volume.isContinuous = true
        volume.style = .field
        volume.format = { Digits.percent($0) }
        volume.setAccessibilityIdentifier("video.volume")
        volume.setAccessibilityLabel(tr("Volume"))
        volume.target = self
        volume.action = #selector(volumeChanged)
        volume.widthAnchor.constraint(equalToConstant: 80).isActive = true
        time.setAccessibilityIdentifier("video.time")
        // A time code keeps its shape in every language, so it reads left to right wherever the bar puts it.
        time.alignment = .natural
        time.baseWritingDirection = .leftToRight

        cleanupSpinner.style = .spinning
        cleanupSpinner.controlSize = .small
        cleanupSpinner.isIndeterminate = true
        cleanupSpinner.isDisplayedWhenStopped = true
        cleanupSpinner.setAccessibilityElement(false)
        cleanupText.setAccessibilityIdentifier("video.voiceCleanup.preparing.text")
        cleanupText.lineBreakMode = .byClipping
        cleanup.setViews([cleanupSpinner, cleanupText], in: .leading)
        cleanup.spacing = DS.Space.s4
        cleanup.alignment = .centerY
        cleanup.setAccessibilityIdentifier("video.voiceCleanup.preparing")
        cleanup.isHidden = true
        // Reduce Motion turned on or off while the warning shows stops or starts its spinner.
        motionObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in MainActor.assumeIsolated { self?.animateSpinner() } }

        // Play sits under the picture it plays; the edits and the view tools are the right group, a hairline between them.
        playback.setViews([startButton, playButton, pauseButton, endButton], in: .leading)
        playback.spacing = DS.Space.s8
        playbackLeading = playback.leadingAnchor.constraint(equalTo: leadingAnchor)
        let divider = Separator(axis: .vertical)
        divider.heightAnchor.constraint(equalToConstant: DS.Space.s16).isActive = true
        let right = NSStackView(views: [splitButton, deleteButton, divider, muteButton, unmuteButton, volume, fullButton, exitFullButton])
        right.spacing = DS.Space.s4
        right.setCustomSpacing(DS.Space.s8, after: deleteButton)
        right.setCustomSpacing(DS.Space.s8, after: divider)
        right.setCustomSpacing(DS.Space.s12, after: volume)
        for v in [time, cleanup, playback, right] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: Self.height),
            time.leadingAnchor.constraint(equalTo: leadingAnchor, constant: DS.Space.s12),
            time.centerYAnchor.constraint(equalTo: centerYAnchor),
            cleanup.leadingAnchor.constraint(equalTo: time.trailingAnchor, constant: DS.Space.s12),
            cleanup.centerYAnchor.constraint(equalTo: centerYAnchor),
            playbackLeading,
            playback.centerYAnchor.constraint(equalTo: centerYAnchor),
            right.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -DS.Space.s12),
            right.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("TransportBar is created in code") }

    deinit { if let motionObserver { NSWorkspace.shared.notificationCenter.removeObserver(motionObserver) } }

    private let playback = MediaControlStack()
    private var playbackLeading: NSLayoutConstraint!

    /// Centres the playback group on a whole point, so the buttons stay sharp whatever the bar's width. Where the cleanup words would
    /// reach the playback group, only the spinner stays; its tooltip and VoiceOver still say what it is. Where even the spinner would,
    /// the warning hides; the Audio section still says it.
    override func layout() {
        let centred = ((bounds.width - playback.fittingSize.width) / 2).rounded(.down)
        if playbackLeading.constant != centred { playbackLeading.constant = centred }
        if cleanupTip != nil {
            let room = centred - DS.Space.s12 - time.fittingSize.width - DS.Space.s12 - DS.Space.s12
            let fits = cleanupWidth <= room, spinnerFits = spinnerWidth <= room
            if cleanupText.isHidden == fits {
                cleanupText.isHidden = !fits
                cleanupSpinner.setAccessibilityElement(!fits)
            }
            if cleanup.isHidden == spinnerFits { cleanup.isHidden = !spinnerFits }
        }
        super.layout()
    }

    /// Shows the cleanup warning with `tip`, what the preview plays meanwhile, or hides it when nil.
    func showCleanup(_ tip: String?) {
        let turnsOn = cleanupTip == nil && tip != nil
        cleanupTip = tip
        cleanup.isHidden = tip == nil
        for v in [cleanup, cleanupSpinner, cleanupText] as [NSView] { v.toolTip = tip }
        cleanupText.setAccessibilityHelp(tip)
        cleanupSpinner.setAccessibilityLabel(CleanupNotice.text)
        cleanupSpinner.setAccessibilityHelp(tip)
        if turnsOn {
            spinnerWidth = cleanupSpinner.fittingSize.width
            cleanupWidth = spinnerWidth + cleanup.spacing + cleanupText.fittingSize.width
            // VoiceOver users hear it too, whatever has focus, since the sound they hear is about to change.
            NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
                .announcement: CleanupNotice.text,
                .priority: NSAccessibilityPriorityLevel.high.rawValue,
            ])
        }
        animateSpinner()
        needsLayout = true
    }

    /// A still spinner with Reduce Motion: the words say it is busy.
    private func animateSpinner() {
        if cleanupTip != nil, !DS.Motion.isReduced {
            cleanupSpinner.startAnimation(nil)
        } else {
            cleanupSpinner.stopAnimation(nil)
        }
    }

    /// Everything the row shows except the time, so a playing frame that changes only the time touches only the time.
    struct Look: Equatable {
        var playing, atStart, atEnd, playable, hasAudio, muted, previewOnly, canSplit, canDelete: Bool
        var level: Float
    }

    private var shown: Look?

    func update(time current: Double, duration: Double, playing: Bool, hasAudio: Bool, muted: Bool, volume level: Float, previewOnly: Bool,
                canSplit: Bool, canDelete: Bool) {
        let now = Timecode.text(current), total = Timecode.text(duration)
        time.stringValue = tr("{current} / {duration}", ["current": now, "duration": total])
        time.setAccessibilityLabel(tr("{current} of {duration}", ["current": now, "duration": total]))
        let look = Look(playing: playing, atStart: current <= 0, atEnd: current >= duration, playable: duration > 0, hasAudio: hasAudio,
                        muted: muted, previewOnly: previewOnly, canSplit: canSplit, canDelete: canDelete, level: level)
        guard look != shown else { return }
        shown = look
        playButton.isHidden = playing
        pauseButton.isHidden = !playing
        startButton.isEnabled = !look.atStart
        endButton.isEnabled = !look.atEnd
        playButton.isEnabled = look.playable
        splitButton.isEnabled = canSplit
        deleteButton.isEnabled = canDelete
        deleteButton.toolTip = canDelete ? tr("Delete Clip (\u{232B})") : tr("A video keeps at least one clip")
        deleteButton.setAccessibilityHelp(canDelete ? nil : tr("A video keeps at least one clip"))
        muteButton.isHidden = muted
        unmuteButton.isHidden = !muted
        // A recording without sound has nothing to turn up: the speaker stays, off and saying why, and the slider steps aside
        // instead of showing a level nothing plays at.
        muteButton.isEnabled = hasAudio
        unmuteButton.isEnabled = hasAudio
        volume.isHidden = !hasAudio
        let reason = hasAudio ? nil : tr("This recording has no sound")
        muteButton.toolTip = reason ?? tr("Mute")
        unmuteButton.toolTip = reason ?? tr("Unmute")
        muteButton.setAccessibilityHelp(reason)
        volume.doubleValue = Double(muted ? 0 : level)
        fullButton.isHidden = previewOnly
        exitFullButton.isHidden = !previewOnly
    }

    @objc private func volumeChanged() { onVolume(Float(volume.doubleValue)) }
}

extension NSButton {
    func onPress(_ handler: @escaping () -> Void) {
        let target = PressTarget(handler)
        objc_setAssociatedObject(self, &PressTarget.key, target, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        self.target = target
        action = #selector(PressTarget.fire)
    }
}

private final class PressTarget: NSObject {
    static var key: UInt8 = 0
    let handler: () -> Void
    init(_ handler: @escaping () -> Void) { self.handler = handler }
    @objc func fire() { handler() }
}
