import AppKit
import AVFoundation
import CornermarkCapture
import CornermarkCore
import CornermarkDesign
import CornermarkVideoEditor
@testable import CornermarkShell

struct SoundFacts: Equatable {
    var tracks = 0
    var channels = 0
    var duration = 0.0
    var isAAC = false
}

func soundFacts(_ url: URL) async -> SoundFacts {
    let asset = AVURLAsset(url: url)
    let tracks = (try? await asset.loadTracks(withMediaType: .audio)) ?? []
    guard let track = tracks.first, let format = (try? await track.load(.formatDescriptions))?.first,
          let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee else { return SoundFacts() }
    let range = (try? await track.load(.timeRange)) ?? .zero
    return SoundFacts(tracks: tracks.count, channels: Int(asbd.mChannelsPerFrame), duration: range.duration.seconds, isAAC: asbd.mFormatID == kAudioFormatMPEG4AAC)
}

/// A world whose microphones and system sound are scripts with fixed pacing, lined up with the scripted frames, and whose access answer
/// is set by the check. `asked` counts the sources each recording built, and `requests` the access requests.
@MainActor
final class SoundWorld {
    let world: World
    var access = MicrophoneAccess.allowed
    var requests = 0
    var micsMade: [String?] = []
    var systemsMade = 0

    init(frames: Int = 120, realtime: Bool = false, mic: AudioPattern? = nil) throws {
        let (w, _) = try recordingWorld(frames: frames)
        world = w
        if realtime {
            w.env.frameSource = { target, options in
                let area: CGRect? = { if case .display(_, let a) = target { return a } else { return nil } }()
                return FixtureFrameSource(area: area, options: options, cursor: .tour, pacing: .realtime)
            }
        }
        w.env.microphones = { ScriptedAudioSource.microphones }
        w.env.microphoneAccess = { [unowned self] in access }
        w.env.requestMicrophoneAccess = { [unowned self] done in requests += 1; done(false) }
        w.env.microphoneSource = { [unowned self] id in
            micsMade.append(id)
            // A live check needs sound whatever the clock says, so it uses the voice without the tour's muted stretch.
            if realtime { return ScriptedAudioSource(pattern: mic ?? .voice(leftOnly: id == ScriptedAudioSource.microphones[1].id)) }
            return ScriptedAudioSource.microphone(id, pacing: .fixed(origin: 0, seconds: 10))
        }
        w.env.systemAudioSource = { [unowned self] _ in
            systemsMade += 1
            return ScriptedAudioSource(pattern: .systemTour, pacing: realtime ? .realtime : .fixed(origin: 0, seconds: 10))
        }
    }
}

@MainActor
func checkRecordingAudio() async throws {
    section("audio settings model")
    let d = RecordingPreferences()
    check(!d.audio.microphone && !d.audio.systemAudio && d.audio.mono && d.audio.microphoneID == nil && d.audio.voiceCleanup,
          "defaults: no microphone, no system audio, mono on, Voice cleanup on, the system's default input")
    var on = d
    on.audio.microphone = true
    on.audio.systemAudio = true
    check(on.options(for: .video).capturesSystemAudio && on.options(for: .editing).capturesSystemAudio && !on.options(for: .gif).capturesSystemAudio
          && on.audio(for: .gif).isEmpty, "a video and a project ask the stream for system sound, a GIF never records sound")
    let old = try JSONDecoder().decode(Settings.self, from: Data(#"{"recording":{"fps":30,"audio":{"systemAudio":true}}}"#.utf8))
    check(old.recording.fps == 30 && old.recording.audio.systemAudio && old.recording.audio.mono && !old.recording.audio.microphone
          && old.recording.audio.voiceCleanup, "settings with part of the audio decode and keep the rest at defaults, Voice cleanup on")
    var s = Settings()
    s.recording = on
    s.recording.audio.microphoneID = "scripted.interface"
    s.recording.audio.voiceCleanup = false
    check(try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(s)) == s, "the audio settings round-trip through JSON, Voice cleanup off too")

    section("Audio settings pane")
    let sound = try SoundWorld(realtime: true)
    let w = sound.world
    defer { w.cleanup() }
    let c = w.coordinator
    sound.access = .notAsked
    c.perform(.openSettings)
    guard let sw = c.settingsWindow, let pane = sw.panes.first(where: { $0 is AudioPane }) as? AudioPane else { return check(false, "the Audio pane exists") }
    sw.select(pane: pane)
    let page = pane.view
    let device = findView("audio.device", in: page) as? NSPopUpButton
    let status = findView("audio.access", in: page) as? NSTextField, open = findView("audio.access.open", in: page) as? Button
    check(device?.itemTitles == ["System default", "Test Microphone", "Test Interface, input 1 of 2"] && device?.indexOfSelectedItem == 0,
          "the device menu lists the system default, chosen, then each microphone")
    check(device?.isEnabled == false && (findView("audio.mono", in: page) as? NSControl)?.isEnabled == false
          && (findView("audio.voiceCleanup", in: page) as? NSButton).map { !$0.isEnabled && $0.state == .on } == true && !pane.isListening,
          "while the microphone is off its options are dimmed and nothing listens")
    check(status?.stringValue == "Not asked yet" && status?.textColor == DS.Color.textSecondary, "access reads Not asked yet, not as a problem")
    check(click("audio.microphone", in: page), "Record microphone clicked on")
    check(sound.requests == 1 && c.settings.value.recording.audio.microphone, "turning it on asks for access once, through the environment",
          detail: "\(sound.requests)")
    check(status?.stringValue == "Not asked yet" && !pane.isListening, "with no answer nothing listens")
    let request = findView("audio.access.request", in: page) as? Button
    check(request?.isHidden == false && request?.variant == .primary && open?.isHidden == true,
          "while it is not asked yet, Request Access is the main action, because System Settings lists the app only after it asked")
    request?.performClick(nil)
    check(sound.requests == 2, "and asks once more when pressed")
    sound.access = .allowed
    pane.refresh()
    check(status?.stringValue == "Allowed" && open?.isHidden == true && pane.isListening && sound.micsMade.last == .some(nil),
          "once allowed, the pane listens to the default microphone to show its level")
    _ = await waitUntil(1) { pane.meter.shown > 0.2 }
    check(pane.meter.shown > 0.2, "and the meter fills with the voice", detail: "\(pane.meter.shown)")
    device?.selectItem(at: 2)
    if let device { fire(device) }
    check(c.settings.value.recording.audio.microphoneID == "scripted.interface" && sound.micsMade.last == "scripted.interface" && pane.isListening,
          "choosing a device saves it and listens to that device instead")
    check(click("audio.mono", in: page) && !c.settings.value.recording.audio.mono, "Record in mono clicked off")
    check(click("audio.voiceCleanup", in: page) && !c.settings.value.recording.audio.voiceCleanup, "Voice cleanup clicked off, and saved")
    check(click("audio.voiceCleanup", in: page) && c.settings.value.recording.audio.voiceCleanup, "and on again")
    check(click("audio.system", in: page) && c.settings.value.recording.audio.systemAudio, "Record system audio clicked on")
    sw.select(pane: sw.panes[0])
    check(!pane.isListening && pane.meter.shown == 0, "leaving the pane stops listening and empties the meter")
    sound.access = .denied
    sw.select(pane: pane)
    check(status?.stringValue == "Not allowed" && status?.textColor == DS.Color.dangerText && open?.isHidden == false && open?.variant == .primary
          && !pane.isListening, "denied access is shown as the problem, with Open System Settings as the main action")
    open?.performClick(nil)
    check(w.opened.last == AppEnvironment.microphonePaneURL, "which opens Privacy & Security > Microphone", detail: w.opened.last?.absoluteString ?? "nil")
    check(sound.requests == 2 && request?.isHidden == true, "and nothing asked for access again, with Request Access gone")
    sound.access = .allowed
    pane.refresh()
    device?.selectItem(at: 2)
    w.settings.update { $0.recording.audio.microphoneID = "unplugged.usb.mic" }
    pane.refresh()
    check(device?.titleOfSelectedItem == "Disconnected microphone" && collectAudioText(page).contains("This microphone is not connected. Recordings use System default until it is back."),
          "a chosen microphone that is not connected stays chosen and the row says what records instead")
    sw.window?.close()

    section("microphone and system sound while recording")
    let rec = try SoundWorld()
    let rw = rec.world
    defer { rw.cleanup() }
    rw.settings.update { $0.recording.audio.microphone = true; $0.recording.audio.systemAudio = true }
    let area = "display=1&x=0&y=0&width=640&height=360"
    var record = await recordOnce(rw, area + "&style=video")
    if let file = record?.video?.file {
        let facts = await soundFacts(file)
        let video = (try? await AVURLAsset(url: file).load(.duration).seconds) ?? 0
        check(facts.tracks == 1 && facts.channels == 2 && facts.isAAC && abs(facts.duration - video) < 0.05,
              "a video has one AAC stereo track, the mix, as long as its pictures", detail: "\(facts) video \(video)")
        let left = (try? FileManager.default.contentsOfDirectory(atPath: rw.saveDir.path)) ?? []
        check(left == [file.lastPathComponent], "and the saved folder holds only the video, no hidden sound file", detail: "\(left)")
    } else { check(false, "the video with sound is listed") }
    record = await recordOnce(rw, area)
    if let folder = record?.video?.location, let project = try? RecordingProjectFile.read(from: folder) {
        // The recording's end starts cleaning the microphone before any editor opens, so its copy lands beside the tracks.
        var files: Set<String> = []
        let cleanedAtEnd = await waitUntil(30) {
            files = Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
            return files.contains { $0.hasPrefix("voice-cleanup-") } && !files.contains { $0.hasPrefix(".") }
        }
        let recorded = files.filter { !$0.hasPrefix("voice-cleanup-") }
        check(recorded == ["screen.mp4", "mic.m4a", "system.m4a", "project.json"] && project.source.microphone == "mic.m4a" && project.source.systemAudio == "system.m4a",
              "a project keeps mic.m4a and system.m4a beside screen.mp4 and names them", detail: "\(files)")
        check(cleanedAtEnd && project.edits.audio.voiceCleanup.isOn && files.count == recorded.count + 1,
              "and with Voice cleanup on, its end makes the one cleaned microphone copy without an editor", detail: "\(files)")
        let mic = await soundFacts(folder.appendingPathComponent("mic.m4a")), system = await soundFacts(folder.appendingPathComponent("system.m4a"))
        check(mic.channels == 1 && system.channels == 2 && abs(mic.duration - project.source.duration) < 0.05 && abs(system.duration - project.source.duration) < 0.05,
              "the microphone is mono by default and both tracks last as long as the video", detail: "mic \(mic) system \(system) video \(project.source.duration)")
    } else { check(false, "the project with sound is read") }
    let made = (rec.micsMade.count, rec.systemsMade)
    record = await recordOnce(rw, area + "&style=gif")
    check(record?.video?.format == .gif && rec.micsMade.count == made.0 && rec.systemsMade == made.1, "a GIF builds no sound source at all")

    rec.access = .denied
    rw.coordinator.hud.show("waiting")
    record = await recordOnce(rw, area + "&style=video")
    if let file = record?.video?.file {
        let facts = await soundFacts(file)
        check(facts.tracks == 1 && rec.micsMade.count == made.0, "without microphone access the video still has system sound and no microphone was built")
        check(rw.coordinator.hud.lastMessage == "Turn on microphone access in System Settings to record your voice", "and a notice says why",
              detail: rw.coordinator.hud.lastMessage ?? "nil")
    } else { check(false, "the video without microphone access is listed") }
    check(rec.requests == 0, "a recording never asks for access")

    rec.access = .allowed
    try await checkMP4VoiceCleanup(rec, area: area)
    try await checkMP4CrashRecovery(area: area)

    section("export keeps the sound")
    record = await recordOnce(rw, area)
    if let folder = record?.video?.location, let project = try? RecordingProjectFile.read(from: folder) {
        let out = rw.root.appendingPathComponent("exported.mp4")
        let report = try await VideoExporter.export(project: project, video: folder.appendingPathComponent(project.source.video), settings: ExportSettings(), to: out)
        let facts = await soundFacts(out)
        check(report.hasAudio && facts.tracks == 1 && facts.channels == 2 && abs(facts.duration - report.duration) < 0.05,
              "an exported project carries its microphone and system sound mixed into one track", detail: "\(facts) video \(report.duration)")
    } else { check(false, "the project to export is read") }

    section("a silent microphone while recording")
    let quiet = try SoundWorld(realtime: true, mic: .voice(silent: 0..<3.6))
    let qw = quiet.world
    defer { qw.cleanup() }
    qw.settings.update { $0.recording.audio.microphone = true }
    let q = qw.coordinator
    guard q.handle(url: URL(string: "\(URLCommand.scheme)://record?\(area)&style=video")!), await waitUntil(3, { q.recording.phase == .recording }) else {
        return check(false, "a live recording with a silent microphone starts")
    }
    let bar = q.controls.barView
    check(bar?.showsMicrophone == true && bar?.microphone.silent.isHidden == true, "the control bar shows the microphone's level, with no warning yet")
    let turnedSilent = await waitUntil(4) { q.recording.microphone?.isSilent == true }
    let at = q.recording.seconds
    check(turnedSilent && at >= 2.9 && at < 3.6, "after 3 s with no sound the microphone counts as silent", detail: "\(at)")
    let menu = MenuPanelModel.make(settings: qw.settings.value, update: .idle, overlaysHidden: false, canRestoreOverlay: false, pins: [],
                                   recording: q.recording.phase, microphoneSilent: true, recent: [])
    check("\(menu.sections)".contains("No sound from the microphone. Check that it is not muted."),
          "the menu panel, the keyboard path while recording, says what to check")
    check(bar?.microphone.silent.isHidden == false && bar?.microphone.meter.isHidden == true && bar?.microphone.silent.text == "No sound",
          "and the bar swaps the meter for a No sound warning in the same place")
    let width = bar?.frame.width
    let back = await waitUntil(3) { q.recording.microphone?.isSilent == false }
    check(back && bar?.microphone.silent.isHidden == true && bar?.frame.width == width, "sound coming back clears it without moving the buttons")
    q.recording.pause()
    _ = await waitUntil(0.2) { false }
    check(q.recording.microphone?.isSilent == false, "a pause never counts as silence")
    q.recording.resume()
    q.recording.stop()
    _ = await waitUntil(10) { q.recording.phase == .idle }
    check(q.controls.barView == nil && q.recording.microphone == nil, "the meter goes with the bar")

    section("a microphone that is slow to open")
    let slow = try SoundWorld(realtime: true)
    let slowWorld = slow.world
    defer { slowWorld.cleanup() }
    slowWorld.env.microphoneSource = { (_: String?) -> AudioSource? in SlowMicrophone(opening: 1.5, then: ScriptedAudioSource(pattern: .voice(silent: 0..<2))) }
    slowWorld.settings.update { $0.recording.audio.microphone = true }
    let sc = slowWorld.coordinator
    guard sc.handle(url: URL(string: "\(URLCommand.scheme)://record?\(area)&style=video")!), await waitUntil(5, { sc.recording.phase == .recording }) else {
        return check(false, "a recording with a slow microphone starts")
    }
    let falseAlarm = await waitUntil(3.5) { sc.recording.microphone?.isSilent == true }
    check(!falseAlarm, "a microphone that takes 1.5 s to open and then sends 2 s of quiet never counts as silent: the wait starts once it is open",
          detail: "silent at video \(sc.recording.seconds)")
    sc.recording.stop()
    _ = await waitUntil(10) { sc.recording.phase == .idle }

    section("sound of an isolated instance")
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("CornermarkHarness-\(UUID().uuidString)", isDirectory: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let env = try AppEnvironment.isolated(root: root, defaults: MemoryDefaults())
    check(env.microphoneSource(nil) is ScriptedAudioSource && env.systemAudioSource(FixtureFrameSource(pacing: .manual)) is ScriptedAudioSource
          && env.microphoneAccess() == .allowed && env.microphones() == ScriptedAudioSource.microphones,
          "a scripted instance records scripted sound and lists only scripted microphones")
    var refused: Bool?
    env.requestMicrophoneAccess { refused = !$0 }
    check(refused == true && MicrophoneAccess.requests == 0, "and refuses to ask for access")
    var options = RecordingOptions()
    options.capturesSystemAudio = true
    if let source = try? AppEnvironment.isolatedFrameSource(.display(1, area: nil), options, testWindow: env.recordingTestWindow!) {
        check(source is FixtureFrameSource, "its display recording films the synthetic display")
    }
    env.recordingTestWindow?.close()
}

func collectAudioText(_ view: NSView) -> [String] {
    ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(collectAudioText)
}

/// A microphone that takes `opening` seconds to start, as a Bluetooth headset does while it switches profile, then sends `inner`.
final class SlowMicrophone: AudioSource {
    let opening: Double
    let inner: AudioSource
    init(opening: Double, then inner: AudioSource) { self.opening = opening; self.inner = inner }

    func start(_ deliver: @escaping (AudioChunk) -> Void) throws {
        Thread.sleep(forTimeInterval: opening)
        try inner.start(deliver)
    }

    func stop() { inner.stop() }
}

/// A Voice cleanup that waits until the check lets it go, then fails, as a renderer that stops part way does. It never waits longer than
/// 30 seconds, so a check that forgets to let it go cannot hang the harness.
final class HeldCleanup: @unchecked Sendable {
    private let lock = NSLock()
    private let go = DispatchSemaphore(value: 0)
    private var handed: [(input: URL, cleaned: URL)] = []
    var runs: [(input: URL, cleaned: URL)] { lock.withLock { handed } }

    func clean(_ input: URL, _ cleaned: URL) throws -> VoiceCleanupReport {
        lock.withLock { handed.append((input, cleaned)) }
        _ = go.wait(timeout: .now() + 30)
        throw VoiceCleanupError.unreadable
    }

    func release() { go.signal() }
}

/// Record MP4 with its Voice cleanup held part way: what the screen, the menu panel and a quit do meanwhile, what a failure leaves, the
/// setting off, and the next launch after a quit that did not wait for it.
@MainActor
func checkMP4VoiceCleanup(_ rec: SoundWorld, area: String) async throws {
    section("Voice cleanup of a finished MP4")
    let rw = rec.world, c = rw.coordinator
    let held = HeldCleanup()
    c.recording.cleanVoice = { try held.clean($0, $1) }
    var phases: [RecordingController.Phase] = []
    let onChange = c.recording.onChange
    var shownAfterCleaning = false
    c.recording.onChange = {
        phases.append(c.recording.phase)
        onChange()
        if phases.contains(.cleaningVoice), c.controls.bar != nil || c.controls.dim != nil { shownAfterCleaning = true }
    }
    defer {
        c.recording.onChange = onChange
        c.recording.cleanVoice = AudioMux.cleanRecordingVoice
        held.release()
    }
    let before = Set(rw.store.list().map(\.id))
    check(c.handle(url: URL(string: "\(URLCommand.scheme)://record?\(area)&style=video")!), "an MP4 with a microphone starts")
    _ = await waitUntil { c.recording.phase == .recording }
    check(c.controls.bar != nil && c.controls.dim != nil, "and shows its bar and dimming")
    _ = c.handle(url: URL(string: "\(URLCommand.scheme)://record/stop")!)
    check(await waitUntil { c.recording.phase == .cleaningVoice }, "stopping it cleans its voice before it is mixed in", detail: "\(phases)")
    check(c.controls.bar == nil && c.controls.dim == nil && c.controls.countdown == nil,
          "the bar and the dimming close as cleaning starts, so only the menu bar says it is cleaning")
    let menu = MenuPanelModel.make(settings: rw.settings.value, update: .idle, overlaysHidden: false, canRestoreOverlay: false, pins: [],
                                   recording: c.recording.phase, recent: [])
    let tile = menu.tiles.first { $0.item == .action(.recordScreen) }
    check(tile?.isEnabled == false && !menu.focusRows.joined().contains(.action(.recordScreen)),
          "the menu panel's Stop tile is disabled and the keyboard skips it, since nothing can be stopped", detail: "\(String(describing: tile))")

    // What a quit that does not wait would leave: the silent video and its hidden sound, and a half-mixed file.
    let saved = (try? FileManager.default.contentsOfDirectory(at: rw.saveDir, includingPropertiesForKeys: nil)) ?? []
    let quit = rw.root.appendingPathComponent("quit", isDirectory: true)
    try FileManager.default.createDirectory(at: quit, withIntermediateDirectories: true)
    let listed = Set(rw.store.list().compactMap { $0.video?.file.lastPathComponent })
    let film = saved.first { $0.pathExtension == "mp4" && !$0.lastPathComponent.hasPrefix(".") && !listed.contains($0.lastPathComponent) }
    let hidden = saved.filter { $0.lastPathComponent.hasPrefix(".") }
    for file in hidden + (film.map { [$0] } ?? []) { try FileManager.default.copyItem(at: file, to: quit.appendingPathComponent(file.lastPathComponent)) }
    let quitFilm = film.map { quit.appendingPathComponent($0.lastPathComponent) }
    if let quitFilm {
        try Data("partial".utf8).write(to: quit.appendingPathComponent(".\(quitFilm.deletingPathExtension().lastPathComponent).mixing.mp4"))
    }
    check(quitFilm != nil && hidden.count == 2, "while it is cleaned the video and its two hidden sound files are on disk", detail: "\(saved.map(\.lastPathComponent))")

    var answers: [Bool] = []
    check(c.saveRecordingBeforeQuit(within: 0.2) { answers.append($0) }, "a quit while the voice is cleaned waits for the video")
    check(await waitUntil(3) { answers == [false] }, "but never longer than its limit", detail: "\(answers)")
    var listedAtQuit: Bool?
    check(c.saveRecordingBeforeQuit(within: 30) { answers.append($0); listedAtQuit = rw.store.list().count > before.count }, "a second quit waits again")
    // Its listing is held open, so a quit that went ahead before the video is listed would be seen.
    var listingHeld = true
    let makePoster = c.makePoster
    c.makePoster = { finished in
        while listingHeld { try? await Task.sleep(for: .milliseconds(10)) }
        return await makePoster(finished)
    }
    defer { c.makePoster = makePoster }
    held.release()
    check(await waitUntil(15) { c.recording.phase == .idle }, "when cleaning fails the recording still ends", detail: "\(phases)")
    try? await Task.sleep(for: .milliseconds(300))
    check(answers == [false] && rw.store.list().count == before.count,
          "while the ended recording is not yet listed the quit still waits", detail: "\(answers)")
    listingHeld = false
    check(await waitUntil(5) { rw.store.list().count > before.count }, "and the recording is listed once its listing goes on", detail: "\(phases)")
    check(await waitUntil(2) { answers == [false, true] }, "and the waiting quit goes ahead once the video is saved", detail: "\(answers)")
    check(listedAtQuit == true, "and only once the video is listed in History, so the quit never loses it",
          detail: "listed when the quit went ahead: \(String(describing: listedAtQuit))")
    check(!c.saveRecordingBeforeQuit(within: 30) { answers.append($0) }, "with nothing being saved a quit does not wait")
    check(phases.firstIndex(of: .cleaningVoice).map { phases[$0...].last == .idle } == true, "the phase leaves cleaning and ends idle", detail: "\(phases)")
    check(!shownAfterCleaning, "and the bar and the dimming never come back once cleaning starts", detail: "\(phases)")
    check(c.hud.lastMessage == "Could not clean up the voice. The video has the microphone as recorded.", "and a notice says the voice was not cleaned",
          detail: c.hud.lastMessage ?? "nil")
    check(held.runs.count == 1 && held.runs.first?.input.lastPathComponent.hasSuffix(RecordingProjectFile.microphoneName) == true,
          "the cleaner was handed the hidden microphone file, once", detail: "\(held.runs)")
    if let file = rw.store.list().first(where: { !before.contains($0.id) })?.video?.file {
        let facts = await soundFacts(file)
        check(facts.tracks == 1 && facts.channels == 2, "the MP4 has its sound, the microphone as recorded", detail: "\(facts)")
        let left = ((try? FileManager.default.contentsOfDirectory(atPath: rw.saveDir.path)) ?? []).filter { $0.hasPrefix(".") }
        check(left.isEmpty, "and no hidden file is left beside it", detail: "\(left)")
    } else { check(false, "the MP4 whose cleaning failed is listed") }

    rw.settings.update { $0.recording.audio.voiceCleanup = false }
    phases = []
    let off = await recordOnce(rw, area + "&style=video")
    var offFacts: SoundFacts?
    if let file = off?.video?.file { offFacts = await soundFacts(file) }
    check(held.runs.count == 1 && !phases.contains(.cleaningVoice) && offFacts?.tracks == 1,
          "with Voice cleanup off nothing is cleaned and the MP4 has its sound", detail: "runs \(held.runs.count) phases \(phases) \(String(describing: offFacts))")
    rw.settings.update { $0.recording.audio.voiceCleanup = true }

    section("the launch after a quit while an MP4 was saved")
    guard let quitFilm else { return check(false, "the quit left a video to recover") }
    let journal = RecordingJournal(folder: rw.root.appendingPathComponent("unfinished", isDirectory: true))
    let journaled = rw.env.recordingJournal
    rw.env.recordingJournal = journal
    defer { rw.env.recordingJournal = journaled }
    check(journal.open(location: quitFilm, format: .video, kind: .area, area: CGRect(x: 0, y: 0, width: 640, height: 360)) != nil,
          "the quit left the recording's journal entry open")
    check(await soundFacts(quitFilm).tracks == 0, "and its video silent")
    await c.recoverRecordings()
    let facts = await soundFacts(quitFilm)
    check(journal.entries().isEmpty && facts.tracks == 1 && facts.channels == 2, "the next launch mixes the hidden sound back in, as recorded",
          detail: "\(facts)")
    let left = (try? FileManager.default.contentsOfDirectory(atPath: quit.path)) ?? []
    check(left == [quitFilm.lastPathComponent], "and removes the hidden files and the half-mixed one", detail: "\(left)")
}

/// An MP4 with sound cut off by a crash while it records: the next launch finishes the video and mixes in its hidden sound as recorded,
/// and doing it again changes nothing. Sound that cannot be mixed in is kept beside the silent video, never deleted.
@MainActor
func checkMP4CrashRecovery(area: String) async throws {
    section("the launch after a crash while an MP4 with sound was recorded")
    let rec = try SoundWorld(realtime: true)
    let rw = rec.world, c = rw.coordinator
    defer { rw.cleanup() }
    rw.settings.update { $0.recording.audio.microphone = true; $0.recording.audio.systemAudio = true; $0.recording.showQuickAccess = false }
    guard c.handle(url: URL(string: "\(URLCommand.scheme)://record?\(area)&style=video")!), await waitUntil(5, { c.recording.phase == .recording }) else {
        return check(false, "an MP4 with a microphone and system sound starts")
    }
    // A crash leaves the bytes on disk as they are: the video and its two hidden sound files, each closed up to its last fragment.
    let fragment = Data("moof".utf8)
    func recorded() -> [URL] { ((try? FileManager.default.contentsOfDirectory(at: rw.saveDir, includingPropertiesForKeys: nil)) ?? []).filter { $0.pathExtension != "json" } }
    let fragmented = await waitUntil(8) {
        let files = recorded()
        return files.count == 3 && files.allSatisfy { (try? Data(contentsOf: $0))?.range(of: fragment) != nil }
    }
    let crashed = rw.root.appendingPathComponent("crashed", isDirectory: true)
    try FileManager.default.createDirectory(at: crashed, withIntermediateDirectories: true)
    for file in recorded() { try FileManager.default.copyItem(at: file, to: crashed.appendingPathComponent(file.lastPathComponent)) }
    c.recording.stop()
    _ = await waitUntil(15) { c.recording.phase == .idle && !rw.store.list().isEmpty }
    let copied = (try? FileManager.default.contentsOfDirectory(atPath: crashed.path)) ?? []
    guard fragmented, let film = copied.first(where: { !$0.hasPrefix(".") }).map({ crashed.appendingPathComponent($0) }) else {
        return check(false, "the crash leaves the video and its two hidden sound files, fragmented", detail: "\(copied)")
    }
    check(await soundFacts(film).tracks == 0 && copied.count == 3, "the crash leaves a silent video and its two hidden sound files", detail: "\(copied)")

    let journal = RecordingJournal(folder: rw.root.appendingPathComponent("unfinished", isDirectory: true))
    rw.env.recordingJournal = journal
    let listed = rw.store.list().count
    func isListed(_ file: URL) -> Int { rw.store.list().filter { $0.video?.location.standardizedFileURL.path == file.standardizedFileURL.path }.count }
    _ = journal.open(location: film, format: .video, kind: .area, area: CGRect(x: 0, y: 0, width: 640, height: 360))
    await c.recoverRecordings()
    var facts = await soundFacts(film)
    check(journal.entries().isEmpty && isListed(film) == 1 && facts.tracks == 1 && facts.channels == 2 && facts.duration > 0.9,
          "the next launch lists it with its sound mixed in, as recorded", detail: "\(facts) listed \(isListed(film))")
    var left = (try? FileManager.default.contentsOfDirectory(atPath: crashed.path)) ?? []
    check(left == [film.lastPathComponent], "and removes the hidden sound files", detail: "\(left)")

    _ = journal.open(location: film, format: .video, kind: .area, area: CGRect(x: 0, y: 0, width: 640, height: 360))
    await c.recoverRecordings()
    facts = await soundFacts(film)
    left = (try? FileManager.default.contentsOfDirectory(atPath: crashed.path)) ?? []
    check(journal.entries().isEmpty && isListed(film) == 1 && rw.store.list().count == listed + 1 && facts.tracks == 1 && facts.channels == 2
          && left == [film.lastPathComponent], "recovering it again keeps its sound and lists it once", detail: "\(facts) \(left)")

    // Sound the mix cannot read: the video is recovered silent and the sound stays beside it for whoever wants it back.
    let broken = crashed.appendingPathComponent("broken.mp4")
    try FileManager.default.copyItem(at: rw.saveDir.appendingPathComponent(recorded().first { !$0.lastPathComponent.hasPrefix(".") }!.lastPathComponent), to: broken)
    let unreadable = RecordingOutput.audioFile(.microphone, for: RecordedVideo(location: broken, format: .video, duration: 0))
    try Data("not sound".utf8).write(to: unreadable)
    _ = journal.open(location: broken, format: .video, kind: .area, area: CGRect(x: 0, y: 0, width: 640, height: 360))
    await c.recoverRecordings()
    check(journal.entries().isEmpty && isListed(broken) == 1, "a video whose sound cannot be mixed in is still recovered and listed")
    check(FileManager.default.fileExists(atPath: unreadable.path), "and its hidden sound file is kept, not deleted",
          detail: "\((try? FileManager.default.contentsOfDirectory(atPath: crashed.path)) ?? [])")
}
