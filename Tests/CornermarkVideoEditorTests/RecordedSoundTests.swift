import Accelerate
import AVFoundation
import CornermarkCore
import XCTest
@testable import CornermarkVideoEditor

/// The step that finishes a plain MP4 recording: its sound files mixed into the video, the Microphone track cleaned first when the
/// recording setting Voice cleanup is on.
final class RecordedSoundTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-recorded-sound-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    /// A silent video of `seconds`, as the recorder writes a plain MP4 before its sound is added.
    private func makeVideo(seconds: Double) async throws -> URL {
        let url = folder.appendingPathComponent("Recording.mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 160, AVVideoHeightKey: 90])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: 160, kCVPixelBufferHeightKey as String: 90,
        ])
        writer.add(input)
        XCTAssertTrue(writer.startWriting())
        writer.startSession(atSourceTime: .zero)
        for i in 0..<Int(seconds * 30) {
            while !input.isReadyForMoreMediaData { try await Task.sleep(nanoseconds: 1_000_000) }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &buffer)
            CVPixelBufferLockBaseAddress(buffer!, [])
            memset(CVPixelBufferGetBaseAddress(buffer!), Int32(i % 200), CVPixelBufferGetDataSize(buffer!))
            CVPixelBufferUnlockBaseAddress(buffer!, [])
            adaptor.append(buffer!, withPresentationTime: CMTime(value: CMTimeValue(i), timescale: 30))
        }
        input.markAsFinished()
        await writer.finishWriting()
        XCTAssertEqual(writer.status, .completed)
        return url
    }

    /// A Microphone track as a room records it: 50 Hz mains hum and steady fan noise throughout, and a short spoken sentence from
    /// 0.4 s that ends before 2.4 s.
    private func makeNoisyMicrophone(seconds: Double) throws -> URL {
        let url = folder.appendingPathComponent(".Recording.microphone.m4a")
        let noise = TestSound.noise(amplitude: 0.03)
        let voice = try TestSound.speech("Hello, testing the microphone.", in: folder).prefix(2 * 48_000)
        let start = Int(0.4 * 48_000)
        try TestSound.write(url, seconds: seconds, channels: [[(50, 0.1)]]) { c, t in
            let i = Int((t * 48_000).rounded()) - start
            return noise(c, t) + (voice.indices.contains(i) ? 0.5 * voice[i] : 0)
        }
        return url
    }

    /// How many seconds `samples` comes after `reference` between `from` and `to`, the lag within 10 ms where the two match best.
    private func lag(of samples: [Float], against reference: [Float], rate: Double, from: Double, to: Double) -> Double {
        let start = Int(from * rate), count = Int((to - from) * rate), most = Int(0.01 * rate)
        func match(_ d: Int) -> Float {
            var sum: Float = 0
            reference.withUnsafeBufferPointer { r in
                samples.withUnsafeBufferPointer { s in vDSP_dotpr(r.baseAddress! + start, 1, s.baseAddress! + start + d, 1, &sum, vDSP_Length(count)) }
            }
            return sum
        }
        return Double((-most...most).max { match($0) < match($1) } ?? 0) / rate
    }

    /// A System audio track: a steady 40 Hz tone, below Low cut, so cleaning it would take it out.
    private func makeSystemAudio(seconds: Double) throws -> URL {
        let url = folder.appendingPathComponent(".Recording.system.m4a")
        try TestSound.write(url, seconds: seconds, channels: [[(40, 0.1)], [(40, 0.1)]])
        return url
    }

    private func files() throws -> Set<String> { Set(try FileManager.default.contentsOfDirectory(atPath: folder.path)) }

    func testWithCleanupOnTheMicrophoneIsLeveledAndItsHumAndNoiseReduced() async throws {
        let video = try await makeVideo(seconds: 4)
        let mic = try makeNoisyMicrophone(seconds: 4)
        let recorded = try Data(contentsOf: mic)
        let raw = folder.appendingPathComponent("raw.mp4"), clean = folder.appendingPathComponent("clean.mp4")
        try await AudioMux.mux(video: video, audio: [mic], to: raw)

        let cleanup = try await AudioMux.mux(video: video, audio: [mic], cleaning: mic, to: clean)

        XCTAssertEqual(cleanup, .cleaned(noiseRemovalUnavailable: !TestSound.soundIsolationIsHere), "the mix says the voice was cleaned")
        let before = try TestSound.read(raw), after = try TestSound.read(clean)
        // Where nobody speaks.
        let hum = TestSound.decibels(TestSound.amplitude(of: 50, in: after.channels[0], rate: after.rate, from: 2.5, to: 3.5)
                                     / TestSound.amplitude(of: 50, in: before.channels[0], rate: before.rate, from: 2.5, to: 3.5))
        let floor = TestSound.decibels(TestSound.noiseFloor(after.channels[0], rate: after.rate, from: 2.5, to: 3.5)
                                       / TestSound.noiseFloor(before.channels[0], rate: before.rate, from: 2.5, to: 3.5))
        XCTAssertEqual(try Loudness.integrated(of: clean), -16, accuracy: 1, "Leveling brings the voice in the MP4 to -16 LUFS")
        if TestSound.soundIsolationIsHere {
            XCTAssertLessThan(hum, -12, "the hum is clearly reduced")
            XCTAssertLessThan(floor, -6, "the fan noise is clearly reduced")
        } else {
            // Leveling raises the hum and the fan noise alike, and without Noise removal the noise stays, so the hum is measured against it.
            XCTAssertLessThan(hum - floor, -12, "without Noise removal on this Mac the hum is still clearly reduced")
        }
        XCTAssertEqual(after.channels[0].count, before.channels[0].count, "the cleaned sound is as long as the video, like the raw mix")
        XCTAssertEqual(lag(of: after.channels[0], against: before.channels[0], rate: after.rate, from: 0.4, to: 2.4), 0, accuracy: 0.001,
                       "the cleaned voice stays in sync with the video, where the raw voice was")
        XCTAssertEqual(try Data(contentsOf: mic), recorded, "the microphone file itself is not changed; the recording removes it after")
        XCTAssertEqual(try files(), ["Recording.mp4", ".Recording.microphone.m4a", "raw.mp4", "clean.mp4"], "no cleaned copy is left behind")
    }

    func testWithCleanupOffTheSoundIsMixedAsBefore() async throws {
        let video = try await makeVideo(seconds: 2)
        let mic = try makeNoisyMicrophone(seconds: 2), system = try makeSystemAudio(seconds: 2)
        let today = folder.appendingPathComponent("today.mp4"), off = folder.appendingPathComponent("off.mp4")
        try await AudioMux.mux(video: video, audio: [mic, system], to: today)

        let cleanup = try await AudioMux.mux(video: video, audio: [mic, system], cleaning: nil, to: off)

        XCTAssertEqual(cleanup, .off)
        XCTAssertEqual(try TestSound.read(off).channels, try TestSound.read(today).channels, "the sound is the mix made before Voice cleanup, sample for sample")
        XCTAssertEqual(try files(), ["Recording.mp4", ".Recording.microphone.m4a", ".Recording.system.m4a", "today.mp4", "off.mp4"], "nothing is cleaned")
    }

    func testWhenCleanupFailsTheMicrophoneGoesInAsRecordedAndTheMixSaysSo() async throws {
        let video = try await makeVideo(seconds: 2)
        let mic = try makeNoisyMicrophone(seconds: 2)
        let raw = folder.appendingPathComponent("raw.mp4"), failed = folder.appendingPathComponent("failed.mp4")
        try await AudioMux.mux(video: video, audio: [mic], to: raw)

        let seen = SeenCopy()
        let cleanup = try await AudioMux.mux(video: video, audio: [mic], cleaning: mic, to: failed) { _, cleaned in
            seen.url = cleaned
            // Fails part way, with half a file written.
            try Data("partial".utf8).write(to: cleaned)
            throw VoiceCleanupError.unreadable
        }

        let copy = seen.url
        guard case .failed(let reason) = cleanup else { return XCTFail("the mix says the voice could not be cleaned, so the recording can tell the user: \(cleanup)") }
        XCTAssertTrue(reason.contains("unreadable"), "and why, so the recording can log it: \(reason)")
        XCTAssertEqual(copy?.deletingLastPathComponent().standardizedFileURL, FileManager.default.temporaryDirectory.standardizedFileURL,
                       "the cleaned copy is made in the temporary folder, never beside the recording")
        XCTAssertEqual(copy?.pathExtension, "caf", "as an uncompressed file, so the mix loses nothing")
        XCTAssertFalse(copy.map { FileManager.default.fileExists(atPath: $0.path) } ?? true, "and removed again")
        XCTAssertEqual(try TestSound.read(failed).channels, try TestSound.read(raw).channels, "the MP4 still has the microphone, as recorded")
        XCTAssertEqual(try files(), ["Recording.mp4", ".Recording.microphone.m4a", "raw.mp4", "failed.mp4"], "the half-made cleaned copy is removed")
    }

    func testSystemAudioInTheSameRecordingIsNeverCleaned() async throws {
        let video = try await makeVideo(seconds: 4)
        let mic = try makeNoisyMicrophone(seconds: 4), system = try makeSystemAudio(seconds: 4)
        let raw = folder.appendingPathComponent("raw.mp4"), clean = folder.appendingPathComponent("clean.mp4")
        try await AudioMux.mux(video: video, audio: [mic, system], to: raw)

        let cleanup = try await AudioMux.mux(video: video, audio: [mic, system], cleaning: mic, to: clean)

        XCTAssertEqual(cleanup, .cleaned(noiseRemovalUnavailable: !TestSound.soundIsolationIsHere))
        let before = try TestSound.read(raw), after = try TestSound.read(clean)
        func level(_ f: Double, _ sound: (channels: [[Float]], rate: Double)) -> Double {
            TestSound.amplitude(of: f, in: sound.channels[1], rate: sound.rate, from: 2.5, to: 3.5)
        }
        XCTAssertEqual(TestSound.decibels(level(40, after) / level(40, before)), 0, accuracy: 0.5,
                       "the System audio's 40 Hz, below Low cut, plays as recorded: neither cut nor leveled")
        XCTAssertLessThan(TestSound.decibels(level(50, after) / level(50, before)), -12, "while the microphone's hum is cleaned out")
        XCTAssertEqual(try files(), ["Recording.mp4", ".Recording.microphone.m4a", ".Recording.system.m4a", "raw.mp4", "clean.mp4"])
    }
}

/// The cleaned copy's place, as the cleaner was handed it. The cleaner runs off the test's thread, once, before the test reads it.
private final class SeenCopy: @unchecked Sendable { var url: URL? }
