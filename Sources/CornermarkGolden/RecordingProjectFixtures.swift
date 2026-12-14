import AVFoundation
import CoreGraphics
import Foundation
@testable import CornermarkCapture
import CornermarkCore
@testable import CornermarkShell

/// A Record Project package as the Swift app writes and reads it (`RecordingProject.swift`, `RecordingProjectFile`, the
/// `project.json` the recording controller writes, `RecordingJournal`, `RecordingRecovery`). Every input is fixed and stored next
/// to its output; nothing films, listens or watches anything.
enum RecordingProjectFixtures {
    static func files() throws -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        out["decoding.json"] = decoding().data
        let (rows, projects) = try newRecordings()
        out["new-recordings.json"] = rows.data
        for (name, bytes) in projects { out["new-recordings/\(name).project.json"] = bytes }
        out["pointer-tracks.json"] = pointerTracks().data
        out["pointer-script.json"] = pointerScript().data
        out["journal.json"] = try journal().data
        let (recovery, recovered) = try recoveries()
        out["recovery.json"] = recovery.data
        for (name, bytes) in recovered { out["recovery/\(name).project.json"] = bytes }
        return out
    }

    // MARK: project.json bytes

    /// The bytes `RecordingProjectFile.write` puts on disk for `project`.
    static func appBytes(_ project: RecordingProject) throws -> Data {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-golden-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        try RecordingProjectFile.write(project, to: folder)
        return try Data(contentsOf: folder.appendingPathComponent(RecordingProjectFile.projectName))
    }

    // MARK: Decoding

    /// `project.json` texts, from a hand-written file to damaged ones, and what the app makes of each: the bytes it writes back
    /// once it has read the text, or null when it refuses the file.
    static let decodingCases: [(String, String)] = [
        ("empty-object", "{}"),
        ("minimal-source", #"{"source":{"video":"screen.mp4","pixelWidth":640,"pixelHeight":360,"pointWidth":320,"pointHeight":180,"fps":30,"duration":2.5}}"#),
        ("nulls", #"{"version":null,"source":null,"events":null,"edits":null}"#),
        ("version-string", #"{"version":"1"}"#),
        ("version-two", #"{"version":2,"source":{"duration":1}}"#),
        ("top-level-array", "[]"),
        ("not-json", "{"),
        ("source-not-object", #"{"source":[]}"#),
        ("events-not-object", #"{"events":"x"}"#),
        ("edits-not-object", #"{"edits":5}"#),
        ("pixel-width-fraction", #"{"source":{"pixelWidth":640.5,"duration":1}}"#),
        ("pixel-width-integral-double", #"{"source":{"pixelWidth":640.0,"duration":1}}"#),
        ("pixel-width-exponent", #"{"source":{"pixelWidth":6.4e2,"duration":1}}"#),
        ("pixel-width-string", #"{"source":{"pixelWidth":"640","duration":1}}"#),
        ("fps-negative", #"{"source":{"fps":-5,"duration":1}}"#),
        ("duration-string", #"{"source":{"duration":"1"}}"#),
        ("video-number", #"{"source":{"video":5,"duration":1}}"#),
        ("tracks", #"{"source":{"duration":1,"microphone":"mic.m4a","systemAudio":"system.m4a","camera":"camera.mp4","origin":"file"}}"#),
        ("tracks-wrong-types", #"{"source":{"duration":1,"microphone":5,"systemAudio":true,"camera":[],"origin":"tape"}}"#),
        ("tracks-null", #"{"source":{"duration":1,"microphone":null,"camera":null,"origin":null}}"#),
        ("events-lossy", #"{"source":{"duration":4},"events":{"pointer":[{"t":2,"x":1,"y":2},{"t":"x","x":1,"y":1},null,{"t":0.5,"x":3,"y":4},{"t":1}],"clicks":[{"t":3,"x":1,"y":1},{"t":1,"x":2,"y":2},{"x":1}],"keys":[{"t":2,"label":"⌘C","isCommand":true},{"t":1,"label":"a","isCommand":0},{"t":0.5,"label":"/","isCommand":false}]}}"#),
        ("events-not-arrays", #"{"source":{"duration":1},"events":{"pointer":{},"clicks":"x","keys":5}}"#),
        ("extra-keys", #"{"future":true,"source":{"duration":1,"hdr":true},"events":{"scroll":[]},"edits":{"filters":[]}}"#),
        ("cursor-bad-scale", #"{"source":{"duration":1},"edits":{"cursor":{"scale":"big","style":"dot"}}}"#),
        ("cursor-bad-visible", #"{"source":{"duration":1},"edits":{"cursor":{"isVisible":1,"style":"dot"}}}"#),
        ("cursor-soft-fields", #"{"source":{"duration":1},"edits":{"cursor":{"isVisible":false,"scale":2.5,"style":"neon","motion":"smooth","hidesWhenIdle":"yes","hidesWhenTyping":true,"pressesOnClick":true}}}"#),
        ("cursor-not-object", #"{"source":{"duration":1},"edits":{"cursor":[]}}"#),
        ("clicks-keystrokes", #"{"source":{"duration":1},"edits":{"clicks":{"isVisible":true,"color":"pink","style":"filled","size":"large","animates":false},"keystrokes":{"isVisible":true,"keys":"all","position":"topRight","size":"huge","theme":"light"}}}"#),
        ("camera-corner", #"{"source":{"duration":1},"edits":{"camera":{"corner":"topRight","shape":"square"}}}"#),
        ("camera-position-wins", #"{"source":{"duration":1},"edits":{"camera":{"position":"center","corner":"topRight"}}}"#),
        ("camera-bad-position", #"{"source":{"duration":1},"edits":{"camera":{"position":"nowhere","corner":"bottomRight","isMirrored":"no","size":"large"}}}"#),
        ("camera-spans", #"{"source":{"duration":9},"edits":{"camera":{"fullScreen":[{"from":5,"to":6},{"from":3,"to":2},{"from":1,"to":1},{"from":0.5,"to":4}]}}}"#),
        ("camera-spans-bad-element", #"{"source":{"duration":9},"edits":{"camera":{"fullScreen":[{"from":5,"to":6},{"from":"a","to":2}]}}}"#),
        ("clips-messy", #"{"source":{"duration":10,"fps":30},"edits":{"clips":[{"start":6,"end":12},{"start":-2,"end":3},{"start":2,"end":5},{"start":4,"end":4.5},{"start":"x"},{"start":9,"end":9}]}}"#),
        ("clips-outside", #"{"source":{"duration":3},"edits":{"clips":[{"start":5,"end":8}]}}"#),
        ("clips-not-array", #"{"source":{"duration":3},"edits":{"clips":{}}}"#),
        ("zooms", #"{"source":{"duration":10},"edits":{"zooms":[{"id":"00000000-0000-0000-0000-000000000002","start":5,"end":7,"scale":9,"mode":"orbit","center":{"x":0.2}},{"id":"00000000-0000-0000-0000-00000000000a","start":1,"end":2,"scale":0.5,"mode":"manual","center":{"x":0.25,"y":0.75}},{"id":"not-a-uuid","start":1,"end":2},{"id":"00000000-0000-0000-0000-000000000003","start":3,"end":3},{"id":"00000000-0000-0000-0000-000000000004","start":3},{"id":"00000000-0000-0000-0000-000000000005","start":3,"end":4,"scale":"2"},{"id":"00000000-0000-0000-0000-000000000006","start":8,"end":9}]}}"#),
        ("zoom-animation", #"{"source":{"duration":1},"edits":{"zoomAnimation":{"duration":9,"deadZone":-1,"driftRate":"fast"}}}"#),
        ("background-gradient", #"{"source":{"duration":1},"edits":{"background":{"fill":{"gradient":{"index":3}},"padding":12.5,"shadow":0,"cornerRadius":30,"image":"backdrop.png","aspect":{"ratio":{"width":16,"height":9}}}}}"#),
        ("background-wallpaper", #"{"source":{"duration":1},"edits":{"background":{"fill":{"wallpaper":{"index":11}},"aspect":{"custom":{"width":20000,"height":3}}}}}"#),
        ("background-solid", #"{"source":{"duration":1},"edits":{"background":{"fill":{"solid":{"color":{"r":1,"g":0.5,"b":0.25,"a":1}}},"padding":"wide"}}}"#),
        ("background-image", #"{"source":{"duration":1},"edits":{"background":{"fill":{"image":{}},"image":"a.png"}}}"#),
        ("background-none", #"{"source":{"duration":1},"edits":{"background":{"fill":{"none":{}},"aspect":{"auto":{}}}}}"#),
        ("background-bad-fill", #"{"source":{"duration":1},"edits":{"background":{"fill":{"gradient":{}},"aspect":{"ratio":{"width":1}},"image":5}}}"#),
        ("background-two-cases", #"{"source":{"duration":1},"edits":{"background":{"fill":{"none":{},"image":{}},"shadow":80}}}"#),
        ("background-unknown-case", #"{"source":{"duration":1},"edits":{"background":{"fill":{"video":{}},"cornerRadius":3}}}"#),
        ("background-case-not-object", #"{"source":{"duration":1},"edits":{"background":{"fill":{"none":true},"aspect":{"auto":5}}}}"#),
        ("background-case-extra-payload", #"{"source":{"duration":1},"edits":{"background":{"fill":{"gradient":{"index":2,"angle":90}},"aspect":{"auto":{"x":1}}}}}"#),
        ("audio", #"{"source":{"duration":1,"microphone":"mic.m4a"},"edits":{"audio":{"microphone":{"isOn":false,"level":0.4},"systemAudio":{"level":"loud"},"voiceCleanup":{"isOn":true,"lowCutFrequency":10,"noiseRemovalStrength":2,"noiseGateThreshold":0,"levelingOn":false}}}}"#),
        ("voice-cleanup-high", #"{"source":{"duration":1},"edits":{"audio":{"voiceCleanup":{"lowCutFrequency":500,"noiseRemovalStrength":-1,"noiseGateThreshold":-200}}}}"#),
        ("motion-blur", #"{"source":{"duration":1},"edits":{"motionBlur":{"scope":"zooms","shutterAngle":720}}}"#),
        ("motion-blur-bad", #"{"source":{"duration":1},"edits":{"motionBlur":{"scope":"all","shutterAngle":"wide"}}}"#),
        ("strings", #"{"source":{"duration":1,"video":"a/b \"c\"\u0001é.mp4"},"events":{"keys":[{"t":0,"label":"\\","isCommand":false},{"t":0.1,"label":"⇧⌘/","isCommand":true}]}}"#),
        ("numbers", #"{"source":{"duration":0.30000000000000004,"pointWidth":1e-05,"pointHeight":12345678901234567890},"events":{"pointer":[{"t":4.2e-05,"x":-0.0,"y":1e300}]}}"#),
    ]

    static func decoding() -> JSON {
        .array(decodingCases.map { name, input in
            let decoded = try? JSONDecoder().decode(RecordingProject.self, from: Data(input.utf8))
            let output = decoded.flatMap { try? appBytes($0) }.map { JSON.string(String(decoding: $0, as: UTF8.self)) } ?? .null
            return .object(["name": .string(name), "input": .string(input), "output": output])
        })
    }

    // MARK: New recordings

    struct NewRecording {
        var name: String
        var width: Int, height: Int, fps: Int
        var duration: Double
        var area: CGRect
        var pointer: [PointerSample] = []
        var clicks: [ClickEvent] = []
        var keys: [KeyEvent] = []
        var microphone = false, system = false
        var camera: CameraBubble?
        var showCursor = true
        var clickHighlight = ClickHighlight()
        var keystrokes = KeystrokeDisplay()
    }

    static let newCases: [NewRecording] = [
        NewRecording(name: "plain", width: 640, height: 360, fps: 60, duration: 2.9833333333333334, area: CGRect(x: 0, y: 540, width: 320, height: 180),
                     pointer: [PointerSample(t: 0, x: 48, y: 36), PointerSample(t: 0.5, x: 48, y: 36), PointerSample(t: 1.25, x: 272, y: 36.5)]),
        NewRecording(name: "every-track", width: 1280, height: 720, fps: 30, duration: 4.966666666666667, area: CGRect(x: 100.5, y: 200, width: 640, height: 360),
                     pointer: [PointerSample(t: 0.016, x: 96, y: 72)], clicks: [ClickEvent(t: 0.8, x: 150, y: 100)],
                     keys: [KeyEvent(t: 1.2, label: "⌘C", isCommand: true), KeyEvent(t: 1.5, label: "/", isCommand: false)],
                     microphone: true, system: true,
                     camera: CameraBubble(shape: .rectangle, size: .large, position: .topRight, isMirrored: false,
                                          fullScreen: [CameraSpan(from: 1, to: 2.5), CameraSpan(from: 3.25, to: 4.966666666666667)]),
                     showCursor: false,
                     clickHighlight: ClickHighlight(isVisible: true, color: .orange, style: .filled, size: .large, animates: false),
                     keystrokes: KeystrokeDisplay(isVisible: true, keys: .all, position: .topCenter, size: .small, theme: .light)),
        NewRecording(name: "system-audio-only", width: 666, height: 402, fps: 24, duration: 0, area: CGRect(x: 0, y: 0, width: 333, height: 201),
                     system: true, camera: CameraBubble()),
    ]

    /// What the recording controller writes for each report (`RecordingReport.project`, then the panel's cursor, clicks and
    /// keystrokes settings), and the inputs it came from.
    static func newRecordings() throws -> (JSON, [(String, Data)]) {
        var rows: [JSON] = []
        var files: [(String, Data)] = []
        for c in newCases {
            let folder = URL(fileURLWithPath: "/Recordings/\(c.name).cornermarkvideo", isDirectory: true)
            var report = RecordingReport(url: folder.appendingPathComponent(RecordingProjectFile.videoName),
                                         format: FrameFormat(width: c.width, height: c.height, fps: c.fps),
                                         framesWritten: 0, framesDropped: 0, duration: c.duration, fileBytes: 0)
            report.area = c.area
            report.pointer = c.pointer
            report.clicks = c.clicks
            report.keys = c.keys
            if c.microphone {
                report.audio.append(AudioTrackReport(kind: .microphone, url: folder.appendingPathComponent(RecordingProjectFile.microphoneName),
                                                     rate: 48000, channels: 1, frames: 0, filled: 0))
            }
            if c.system {
                report.audio.append(AudioTrackReport(kind: .system, url: folder.appendingPathComponent(RecordingProjectFile.systemAudioName),
                                                     rate: 48000, channels: 2, frames: 0, filled: 0))
            }
            if let bubble = c.camera {
                report.camera = CameraTrackReport(file: folder.appendingPathComponent(RecordingProjectFile.cameraName), pictures: 0, filled: 0, bubble: bubble)
            }
            // `RecordingController.finish`.
            var project = report.project
            project.edits.cursor.isVisible = c.showCursor
            project.edits.clicks = c.clickHighlight
            project.edits.keystrokes = c.keystrokes
            files.append((c.name, try appBytes(project)))
            rows.append(.object([
                "name": .string(c.name), "width": .int(c.width), "height": .int(c.height), "fps": .int(c.fps), "duration": .double(c.duration),
                "area": .object(["x": .double(c.area.minX), "y": .double(c.area.minY), "width": .double(c.area.width), "height": .double(c.area.height)]),
                "pointer": .array(c.pointer.map { .inline(["t": .double($0.t), "x": .double($0.x), "y": .double($0.y)]) }),
                "clicks": .array(c.clicks.map { .inline(["t": .double($0.t), "x": .double($0.x), "y": .double($0.y)]) }),
                "keys": .array(c.keys.map { .inline(["t": .double($0.t), "label": .string($0.label), "isCommand": .bool($0.isCommand)]) }),
                "microphone": .bool(c.microphone), "system": .bool(c.system),
                "camera": c.camera.map { b in
                    .object(["shape": .string(b.shape.rawValue), "size": .string(b.size.rawValue), "position": .string(b.position.rawValue),
                             "isMirrored": .bool(b.isMirrored), "fullScreen": .array(b.fullScreen.map { .inline(["from": .double($0.from), "to": .double($0.to)]) })])
                } ?? .null,
                "showCursor": .bool(c.showCursor),
                "clicksShown": .object(["isVisible": .bool(c.clickHighlight.isVisible), "color": .string(c.clickHighlight.color.rawValue),
                                        "style": .string(c.clickHighlight.style.rawValue), "size": .string(c.clickHighlight.size.rawValue),
                                        "animates": .bool(c.clickHighlight.animates)]),
                "keystrokes": .object(["isVisible": .bool(c.keystrokes.isVisible), "keys": .string(c.keystrokes.keys.rawValue),
                                       "position": .string(c.keystrokes.position.rawValue), "size": .string(c.keystrokes.size.rawValue),
                                       "theme": .string(c.keystrokes.theme.rawValue)]),
                "file": .string("new-recordings/\(c.name).project.json"),
            ]))
        }
        return (.array(rows), files)
    }

    // MARK: Pointer

    struct TrackCase {
        var name: String
        var readings: [(Double, Double, Double)]
        var firstFrame: Double
        var duration: Double
        var pauses: [RecordingPause] = []
    }

    static let pausedReadings: [(Double, Double, Double)] = (0..<20).map { (i: Int) -> (Double, Double, Double) in
        (100 + Double(i) * 0.25, Double(i), Double(i * 2))
    }

    static let trackCases: [TrackCase] = [
        TrackCase(name: "moving", readings: [(10, 1, 1), (10.5, 2, 2), (11, 3, 3), (11.5, 4, 4)], firstFrame: 10.2, duration: 1),
        TrackCase(name: "still-runs", readings: [(1, 5, 5), (1.1, 5, 5), (1.2, 5, 5), (1.3, 6, 5), (1.4, 6, 5), (1.5, 6, 5), (1.6, 7, 5)], firstFrame: 1, duration: 0.6),
        TrackCase(name: "long-waits", readings: [(0, 1, 1), (1, 2, 2), (2, 3, 3), (5, 4, 4), (6, 5, 5), (9, 6, 6), (10, 7, 7)], firstFrame: 2.5, duration: 3),
        TrackCase(name: "all-before", readings: [(0, 1, 1), (1, 2, 2)], firstFrame: 5, duration: 1),
        TrackCase(name: "all-after", readings: [(8, 1, 1), (9, 2, 2)], firstFrame: 5, duration: 1),
        TrackCase(name: "empty", readings: [], firstFrame: 0, duration: 1),
        TrackCase(name: "pending-still-at-end", readings: [(0, 1, 1), (0.5, 2, 2), (0.6, 2, 2), (0.7, 2, 2)], firstFrame: 0, duration: 2),
        TrackCase(name: "paused", readings: pausedReadings, firstFrame: 100.1, duration: 2.5,
                  pauses: [RecordingPause(from: 0.9, to: 2.4)]),
    ]

    /// `PointerTrackBuilder` over raw readings, then the recorder's pause mapping (`Recorder.stop`).
    static func pointerTracks() -> JSON {
        .array(trackCases.map { c in
            var builder = PointerTrackBuilder()
            for r in c.readings { builder.add(time: r.0, x: r.1, y: r.2) }
            let paused = c.pauses.reduce(0) { $0 + $1.to - $1.from }
            let samples = builder.samples(firstFrameTime: c.firstFrame, lastTime: c.firstFrame + c.duration + paused)
            let onVideo = samples.compactMap { s in RecordingPause.videoTime(s.t, skipping: c.pauses).map { PointerSample(t: $0, x: s.x, y: s.y) } }
            func rows(_ s: [PointerSample]) -> JSON { .array(s.map { .inline(["t": .double($0.t), "x": .double($0.x), "y": .double($0.y)]) }) }
            return .object([
                "name": .string(c.name),
                "readings": .array(c.readings.map { .inline([.double($0.0), .double($0.1), .double($0.2)]) }),
                "firstFrameTime": .double(c.firstFrame), "duration": .double(c.duration),
                "pauses": .array(c.pauses.map { .inline(["from": .double($0.from), "to": .double($0.to)]) }),
                "samples": rows(samples), "pointer": rows(onVideo),
            ])
        })
    }

    /// The scripted pointer (`PointerScript.tour`, `ScriptedPointerSource` with fixed pacing) and `PointerTrack.position`.
    static func pointerScript() -> JSON {
        let times = stride(from: -0.5, through: 16, by: 0.137).map { $0 }
        let tour = times.map { t -> JSON in
            let p = PointerScript.tour.position(at: t)!
            return .inline([.double(t), .double(p.x), .double(p.y)])
        }
        let area = CGRect(x: 10, y: 20, width: 333, height: 201)
        var readings: [JSON] = []
        ScriptedPointerSource(rate: 120, pacing: .fixed(origin: 50, count: 300)).start(in: area) { r in
            readings.append(.inline([.double(r.time), .double(r.x), .double(r.y)]))
        }
        let samples = [PointerSample(t: 0.5, x: 10, y: 20), PointerSample(t: 1, x: 30, y: 10), PointerSample(t: 1, x: 40, y: 0), PointerSample(t: 3, x: 0, y: 0)]
        let positions = [0, 0.5, 0.75, 1, 1.5, 2.999, 3, 4].map { t -> JSON in
            let p = PointerTrack.position(samples, at: t)!
            return .inline([.double(t), .double(p.x), .double(p.y)])
        }
        return .object([
            "tour": .object(["note": "[t, x, y], x and y in fractions of the area", "positions": .array(tour)]),
            "fixed": .object(["rate": 120, "origin": 50.0, "count": 300,
                              "area": .object(["x": 10.0, "y": 20.0, "width": 333.0, "height": 201.0]), "readings": .array(readings)]),
            "position": .object(["samples": .array(samples.map { .inline(["t": .double($0.t), "x": .double($0.x), "y": .double($0.y)]) }),
                                 "at": .array(positions)]),
        ])
    }

    // MARK: Journal

    /// What `RecordingJournal` writes for an entry (its key order is a hash order, so the fixture keeps the decoded object), and
    /// what it reads back from files written the way the Rust port writes them.
    static func journal() throws -> JSON {
        let entries: [RecordingJournal.Entry] = [
            RecordingJournal.Entry(id: UUID(uuidString: "6F9619FF-8B86-D011-B42D-00C04FC964FF")!,
                                   location: URL(fileURLWithPath: "/Users/me/Desktop/Cornermark Recording 2026-12-12 at 14.30.15.cornermarkvideo", isDirectory: true),
                                   format: .project, kind: .area, pointWidth: 640, pointHeight: 360.5),
            RecordingJournal.Entry(id: UUID(uuidString: "00000000-0000-0000-0000-000000000001")!,
                                   location: URL(fileURLWithPath: "/tmp/ü #1/Cornermark Recording 2026-12-12 at 14.30.15.mp4"),
                                   format: .video, kind: .window, pointWidth: 333, pointHeight: 201),
            RecordingJournal.Entry(id: UUID(uuidString: "00000000-0000-0000-0000-000000000002")!,
                                   location: URL(fileURLWithPath: "/tmp/Cornermark Recording 2026-12-12 at 14.30.15.gif"),
                                   format: .gif, kind: .fullscreen, pointWidth: 1512, pointHeight: 982),
        ]
        let written = try entries.map { e -> JSON in
            let data = try JSONEncoder().encode(e)
            let object = try JSONSerialization.jsonObject(with: data) as! [String: Any]
            return .object(object.mapValues { v -> JSON in
                if let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() { return .double(n.doubleValue) }
                return .string(v as! String)
            })
        }
        // Texts as the Rust port writes them, and damaged ones: what `entries()` keeps.
        let texts: [(String, String)] = [
            ("6F9619FF-8B86-D011-B42D-00C04FC964FF.json",
             #"{"format":"project","id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","kind":"area","location":"file:\/\/\/Users\/me\/Desktop\/Cornermark%20Recording%202026-12-12%20at%2014.30.15.cornermarkvideo\/","pointHeight":360.5,"pointWidth":640}"#),
            ("00000000-0000-0000-0000-000000000001.json",
             #"{"format":"video","id":"00000000-0000-0000-0000-000000000001","kind":"window","location":"file:///tmp/%C3%BC%20%231/a.mp4","pointHeight":201,"pointWidth":333}"#),
            ("bad-format.json", #"{"format":"movie","id":"00000000-0000-0000-0000-000000000003","kind":"area","location":"file:///tmp/a.mp4","pointHeight":1,"pointWidth":1}"#),
            ("missing-id.json", #"{"format":"gif","kind":"area","location":"file:///tmp/a.gif","pointHeight":1,"pointWidth":1}"#),
            ("not-json.json", "{"),
            ("other.txt", #"{"format":"gif","id":"00000000-0000-0000-0000-000000000004","kind":"area","location":"file:///tmp/a.gif","pointHeight":1,"pointWidth":1}"#),
        ]
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-journal-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        for (name, text) in texts { try Data(text.utf8).write(to: folder.appendingPathComponent(name)) }
        let read = RecordingJournal(folder: folder).entries().sorted { $0.id.uuidString < $1.id.uuidString }.map { e -> JSON in
            .object(["id": .string(e.id.uuidString), "path": .string(e.location.path), "format": .string(e.format.rawValue),
                     "kind": .string(e.kind.rawValue), "pointWidth": .double(e.pointWidth), "pointHeight": .double(e.pointHeight),
                     "isDirectory": .bool(e.location.hasDirectoryPath)])
        }
        return .object([
            "written": .array(zip(entries, written).map { e, w in
                .object(["path": .string(e.location.path), "isDirectory": .bool(e.location.hasDirectoryPath), "entry": w])
            }),
            "files": .array(texts.map { .object(["name": .string($0.0), "text": .string($0.1)]) }),
            "read": .array(read),
        ])
    }

    // MARK: Recovery

    /// A project cut off after `frames` frames: `RecordingRecovery.finish` rewrites its video and writes the project file a crash
    /// left out. The video is drawn here, the way the Rust test draws it.
    static func recoveries() throws -> (JSON, [(String, Data)]) {
        struct Case { var name: String; var width: Int; var height: Int; var fps: Int; var frames: Int; var point: CGSize }
        let cases = [Case(name: "project-30fps", width: 64, height: 48, fps: 30, frames: 30, point: CGSize(width: 32, height: 24)),
                     Case(name: "project-60fps", width: 96, height: 64, fps: 60, frames: 45, point: CGSize(width: 96, height: 64))]
        var rows: [JSON] = []
        var files: [(String, Data)] = []
        for c in cases {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-recovery-\(UUID().uuidString)", isDirectory: true)
            let folder = root.appendingPathComponent("\(c.name).cornermarkvideo", isDirectory: true)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: root) }
            let times = (0..<c.frames).map { $0 * 600 / c.fps }
            try GifFixtures.writeVideo(GifFixtures.Case(name: c.name, pattern: "blocks", width: c.width, height: c.height, times: times,
                                                        end: c.frames * 600 / c.fps),
                                       to: folder.appendingPathComponent(RecordingProjectFile.videoName))
            let entry = RecordingJournal.Entry(location: folder, format: .project, kind: .area, pointWidth: c.point.width, pointHeight: c.point.height)
            let done = DispatchSemaphore(value: 0)
            nonisolated(unsafe) var result: Result<FinishedRecording, Error>?
            Task.detached {
                do { result = .success(try await RecordingRecovery.finish(entry)) } catch { result = .failure(error) }
                done.signal()
            }
            done.wait()
            let finished = try result!.get()
            files.append((c.name, try Data(contentsOf: folder.appendingPathComponent(RecordingProjectFile.projectName))))
            rows.append(.object([
                "name": .string(c.name), "pattern": "blocks", "width": .int(c.width), "height": .int(c.height), "fps": .int(c.fps),
                "frames": .int(c.frames), "pointWidth": .double(c.point.width), "pointHeight": .double(c.point.height),
                "duration": .double(finished.video.duration), "pixelWidth": .double(finished.pixelSize.width),
                "pixelHeight": .double(finished.pixelSize.height), "file": .string("recovery/\(c.name).project.json"),
            ]))
        }
        return (.array(rows), files)
    }

    static let readme = """
    # Record Project packages

    A Record Project is a folder `<name>.cornermarkvideo` holding `screen.mp4` (the screen, no pointer in it), `project.json`,
    and, when recorded, `mic.m4a`, `system.m4a` and `camera.mp4`, each on the video's timeline.

    - `decoding.json`: `project.json` texts (`input`) and the bytes the app writes back after reading each (`output`,
      `RecordingProjectFile.write`: pretty printed, sorted keys, slashes escaped, no newline at the end), or null when
      `JSONDecoder` refuses the file. Covers every tolerant rule: missing fields, wrong types, lossy arrays, clamped values,
      the camera's old `corner` key, clip clean-up. Zooms without an `id` get a random one, so none is here.
    - `new-recordings.json` and `new-recordings/<name>.project.json`: a finished recording's inputs (size, fps, duration from
      the first frame to the last, area in points, the pointer, clicks and keys on the video's timeline, which tracks were
      written, the camera's look, the panel's cursor, clicks and keystrokes settings) and the exact `project.json` the recording
      controller writes for them (`RecordingReport.project`, then `RecordingController.finish`).
    - `pointer-tracks.json`: `PointerTrackBuilder` over raw readings on the recording clock (`[time, x, y]`), its `samples` for
      the first frame and the end, and `pointer`, those samples with pauses taken out as `Recorder.stop` does.
    - `pointer-script.json`: the scripted pointer's tour (`PointerScript.tour`, fractions of the area), the readings of a
      `ScriptedPointerSource` with fixed pacing over an area, and `PointerTrack.position` between samples.
    - `journal.json`: `written`, the keys and values `RecordingJournal` writes for an entry (Foundation's `JSONEncoder`, whose
      key order is not stable, so the object is stored); `files`, journal files as the Rust port writes them plus damaged ones;
      `read`, the entries `RecordingJournal.entries()` keeps from them (paths decoded, sorted by id).
    - `recovery.json` and `recovery/<name>.project.json`: a project whose app quit before it ended (a `screen.mp4` of the
      `blocks` pattern from the `gif` fixtures, no `project.json`), the duration and size `RecordingRecovery.finish` reads,
      and the `project.json` it writes.

    """
}
