import AVFoundation
import CornermarkCore
import Foundation
@testable import CornermarkVideoEditor

/// Voice cleanup audio: synthetic Microphone tracks run through `VoiceCleanupRenderer` one step at a time and as the
/// whole chain. No microphone is opened; the renderer reads and writes files offline.
enum VoiceFixtures {
    static let rate = 48_000.0

    /// A seeded noise source, so the "room noise" is the same every run.
    struct Noise {
        var state: UInt64
        mutating func next() -> Float {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            // Split into typed steps: CI's Swift gives up type-checking the one-line form.
            let top: UInt64 = state >> 11
            let scale: Double = Double(UInt64(1) << 53)
            let unit: Double = Double(top) / scale
            return Float(unit * 2 - 1)
        }
    }

    /// Speech-like bursts: a 180 Hz voice with harmonics, switched on and off, loud then soft.
    static func voice(_ t: Double) -> Double {
        let on = (t.truncatingRemainder(dividingBy: 0.5)) < 0.3
        guard on else { return 0 }
        let level = t < 1 ? 0.5 : 0.08
        let envelope: Double = sin(.pi * t.truncatingRemainder(dividingBy: 0.5) / 0.3)
        // One typed step per term: CI's Swift gives up type-checking the one-line sum.
        let fundamental: Double = sin(2 * .pi * 180 * t)
        let second: Double = 0.5 * sin(2 * .pi * 360 * t)
        let third: Double = 0.25 * sin(2 * .pi * 540 * t)
        let harmonics: Double = fundamental + second + third
        return level * envelope * harmonics / 1.75
    }

    static func humAndTone(_ t: Double) -> Double {
        let hum: Double = 0.3 * sin(2 * .pi * 50 * t)
        let tone: Double = 0.3 * sin(2 * .pi * 1_000 * t)
        return hum + tone
    }

    static func voiceWithRoomNoise(_ t: Double, _ n: inout Noise) -> Double {
        let room: Double = 0.002 * Double(n.next())
        let mains: Double = 0.05 * sin(2 * .pi * 60 * t)
        return voice(t) + room + mains
    }

    static let inputs: [(String, Double, (Double, inout Noise) -> Double)] = [
        ("hum-and-tone", 1, { t, _ in humAndTone(t) }),
        ("voice-with-room-noise", 2, { t, n in voiceWithRoomNoise(t, &n) }),
        ("quiet-voice", 2, { t, _ in 0.1 * voice(t) }),
    ]

    static func settings(lowCut: Bool = false, noiseRemoval: Bool = false, gate: Bool = false, leveling: Bool = false) -> VoiceCleanup {
        VoiceCleanup(isOn: true, lowCutOn: lowCut, lowCutFrequency: 120, noiseRemovalOn: noiseRemoval, noiseRemovalStrength: 1,
                     noiseGateOn: gate, noiseGateThreshold: -50, levelingOn: leveling)
    }

    /// Noise removal is left out: Apple's sound isolation unit does not give the same samples twice in one process, so its
    /// output cannot be a byte-exact fixture. The Rust macOS build keeps that unit and is checked against it directly.
    static let chains: [(String, VoiceCleanup)] = [
        ("low-cut", settings(lowCut: true)),
        ("noise-gate", settings(gate: true)),
        ("leveling", settings(leveling: true)),
        ("low-cut-gate-leveling", settings(lowCut: true, gate: true, leveling: true)),
    ]

    static func files() throws -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-golden-voice-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        var rows: [JSON] = []
        for (name, seconds, signal) in inputs {
            var noise = Noise(state: 0x5EED)
            let samples = (0..<Int(seconds * rate)).map { Float(signal(Double($0) / rate, &noise)) }
            let input = scratch.appendingPathComponent("\(name).caf")
            try autoreleasepool { try writeCAF(samples, to: input) }
            out["inputs/\(name).wav"] = wav(samples)
            for (chain, settings) in chains {
                let output = scratch.appendingPathComponent("\(name)-\(chain).caf")
                // AVAudioFile finishes its file when it is freed; outside an app's run loop that waits for an autorelease pool.
                let report = try autoreleasepool { try VoiceCleanupRenderer.render(input, settings: settings, to: output) }
                let cleaned = try readFloats(output)
                out["\(name)/\(chain).wav"] = wav(cleaned)
                rows.append(.inline([
                    "input": .string("inputs/\(name).wav"), "chain": .string(chain), "output": .string("\(name)/\(chain).wav"),
                    "settings": Reflect.json(settings), "report": Reflect.json(report),
                    "inputLoudness": .double(rounded(Loudness.integrated([samples], rate: rate))),
                    "outputLoudness": .double(rounded(Loudness.integrated([cleaned], rate: rate))),
                    "peak": .double(rounded(Double(cleaned.map(abs).max() ?? 0))),
                ]))
            }
        }
        out["renders.json"] = JSON.array(rows).data
        return out
    }

    /// Loudness to 0.001 LU, so a last-bit difference in a sum does not churn the fixture.
    static func rounded(_ v: Double) -> Double { v.isFinite ? (v * 1000).rounded() / 1000 : v }

    static func writeCAF(_ samples: [Float], to url: URL) throws {
        let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1,
                                       AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: false]
        let file = try AVAudioFile(forWriting: url, settings: settings)
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(samples.count))!
        buffer.frameLength = buffer.frameCapacity
        samples.withUnsafeBufferPointer { buffer.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
        try file.write(from: buffer)
    }

    /// Every sample of a mono file. One `read` may stop short of the end, so it reads until the file is done.
    static func readFloats(_ url: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: url, commonFormat: .pcmFormatFloat32, interleaved: false)
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 16_384)!
        var out: [Float] = []
        while file.framePosition < file.length {
            try file.read(into: buffer, frameCount: min(16_384, AVAudioFrameCount(file.length - file.framePosition)))
            guard buffer.frameLength > 0 else { break }
            out.append(contentsOf: UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
        }
        return out
    }

    /// A mono 32-bit float WAV (format 3), little endian, which any reader handles without a codec.
    static func wav(_ samples: [Float]) -> Data {
        var d = Data()
        func u32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
        func u16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
        let bytes = UInt32(samples.count * 4)
        d.append(contentsOf: Array("RIFF".utf8)); u32(36 + bytes); d.append(contentsOf: Array("WAVE".utf8))
        d.append(contentsOf: Array("fmt ".utf8)); u32(16); u16(3); u16(1); u32(UInt32(rate)); u32(UInt32(rate) * 4); u16(4); u16(32)
        d.append(contentsOf: Array("data".utf8)); u32(bytes)
        // Apple silicon and Intel Macs are both little endian, so the floats go in as they lie in memory.
        samples.withUnsafeBytes { d.append(contentsOf: $0) }
        return d
    }

    static let readme = """
    # Voice cleanup audio

    Inputs are mono 48 kHz float WAV files in `inputs/`, made from seeded synthetic signals (no microphone).
    `renders.json` lists every input × chain: the `VoiceCleanup` settings (Low cut at 120 Hz, Noise gate at
    -50 dBFS, Leveling to -16 LUFS), the renderer's report, the integrated loudness
    of input and output (LUFS, rounded to 0.001), the output peak, and the output WAV `<input>/<chain>.wav`.
    The steps always run in the fixed order Low cut → Noise removal → Noise gate → Leveling.
    Low cut, Noise gate and Leveling are pure DSP and should match within a small tolerance. Noise removal has no
    fixture: Apple's sound isolation unit gives slightly different samples from run to run (and between macOS
    versions), so no byte-exact golden exists for it.

    """
}
