import AVFoundation
import CornermarkCore

/// Several sound files read as one: every track, scaled by its gain, is summed into 48 kHz stereo. A finished video carries one track,
/// because a player plays one track at a time. The tracks share the video's timeline, so the same clips cut both.
final class AudioMixReader {
    static let aacSettings: [String: Any] = [
        AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 2, AVEncoderBitRateKey: 160_000,
    ]
    private static let pcmSettings: [String: Any] = [
        AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 2, AVLinearPCMBitDepthKey: 32,
        AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: false, AVLinearPCMIsBigEndianKey: false,
    ]

    private let reader: AVAssetReader
    private let output: AVAssetReaderAudioMixOutput

    /// Nil when none of the files has sound; throws when a `required` file is missing, and leaves out any other missing one. `gain`
    /// multiplies a file's samples, 1 as recorded. `clips` are the stretches of the source kept, back to back, nil for all of it, and
    /// `duration` cuts the mix at the output's end.
    init?(files: [(url: URL, gain: Double, required: Bool)], clips: [Clip]? = nil, duration: Double) async throws {
        let composition = AVMutableComposition()
        var tracks: [AVAssetTrack] = []
        var levels: [AVMutableAudioMixInputParameters] = []
        for (file, gain, required) in files {
            // A recorded track may be missing and the mix goes on without it. A cleaned Microphone track was made for this mix, so
            // without it the video would ship without the voice.
            guard FileManager.default.fileExists(atPath: file.path) else {
                if required { throw ExportError.writer("the cleaned microphone sound is missing") }
                continue
            }
            let asset = AVURLAsset(url: file)
            guard let source = try await asset.loadTracks(withMediaType: .audio).first,
                  let track = composition.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid) else { continue }
            let whole = try await source.load(.timeRange)
            let level = AVMutableAudioMixInputParameters(track: track)
            level.setVolume(Float(gain), at: .zero)
            levels.append(level)
            guard let clips else {
                try track.insertTimeRange(whole, of: source, at: .zero)
                tracks.append(track)
                continue
            }
            var at = CMTime.zero
            for clip in clips {
                let range = CMTimeRange(start: CMTime(seconds: clip.start, preferredTimescale: 48_000), end: CMTime(seconds: clip.end, preferredTimescale: 48_000))
                let kept = range.intersection(whole)
                if !kept.isEmpty { try track.insertTimeRange(kept, of: source, at: CMTimeAdd(at, CMTimeSubtract(kept.start, range.start))) }
                at = CMTimeAdd(at, range.duration)
            }
            tracks.append(track)
        }
        guard !tracks.isEmpty else { return nil }
        reader = try AVAssetReader(asset: composition)
        reader.timeRange = CMTimeRange(start: .zero, duration: CMTime(seconds: duration, preferredTimescale: 48_000))
        output = AVAssetReaderAudioMixOutput(audioTracks: tracks, audioSettings: Self.pcmSettings)
        let mix = AVMutableAudioMix()
        mix.inputParameters = levels
        output.audioMix = mix
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return nil }
        reader.add(output)
        guard reader.startReading() else { throw ExportError.writer(reader.error?.localizedDescription ?? "the sound could not be read") }
    }

    func next() -> CMSampleBuffer? { output.copyNextSampleBuffer() }
    func cancel() { reader.cancelReading() }
    var failed: Bool { reader.status == .failed }

    /// The writer input for the mixed track, to add before the writer starts.
    static func makeInput() -> AVAssetWriterInput {
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: aacSettings)
        input.expectsMediaDataInRealTime = false
        return input
    }

    /// Feeds the whole mix into `input` on a queue of its own as the writer asks for it, and calls `done` once it is all in.
    func feed(_ input: AVAssetWriterInput, done: @escaping () -> Void) {
        let queue = DispatchQueue(label: "cornermark.audio-mix")
        var finished = false
        input.requestMediaDataWhenReady(on: queue) { [self] in
            while input.isReadyForMoreMediaData, !finished {
                guard let sample = next(), input.append(sample) else {
                    finished = true
                    input.markAsFinished()
                    done()
                    return
                }
            }
        }
    }
}

public enum AudioMux {
    /// Copies the pictures of `video` as they are and adds `audio`, mixed into one AAC track as long as the video, into a new file at
    /// `output`. Nothing is re-encoded but the sound.
    public static func mux(video: URL, audio: [URL], to output: URL) async throws {
        let asset = AVURLAsset(url: video)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw ExportError.noVideo }
        let duration = try await asset.load(.duration).seconds
        guard let mix = try await AudioMixReader(files: audio.map { ($0, 1, false) }, duration: duration) else { throw ExportError.writer("there is no sound to add") }
        defer { mix.cancel() }
        let reader = try AVAssetReader(asset: asset)
        let pictures = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        reader.add(pictures)
        try? FileManager.default.removeItem(at: output)
        let writer = try AVAssetWriter(outputURL: output, fileType: .mp4)
        let formats = try await track.load(.formatDescriptions)
        let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: formats.first)
        videoInput.expectsMediaDataInRealTime = false
        let audioInput = AudioMixReader.makeInput()
        guard writer.canAdd(videoInput), writer.canAdd(audioInput) else { throw ExportError.writer("the tracks could not be added") }
        writer.add(videoInput)
        writer.add(audioInput)
        guard reader.startReading(), writer.startWriting() else {
            throw ExportError.writer(writer.error?.localizedDescription ?? reader.error?.localizedDescription ?? "the file could not be started")
        }
        writer.startSession(atSourceTime: .zero)
        await withCheckedContinuation { (all: CheckedContinuation<Void, Never>) in
            let group = DispatchGroup()
            group.enter()
            group.enter()
            var finished = false
            videoInput.requestMediaDataWhenReady(on: DispatchQueue(label: "cornermark.mux-video")) {
                while videoInput.isReadyForMoreMediaData, !finished {
                    guard let sample = pictures.copyNextSampleBuffer(), videoInput.append(sample) else {
                        finished = true
                        videoInput.markAsFinished()
                        group.leave()
                        return
                    }
                }
            }
            mix.feed(audioInput) { group.leave() }
            group.notify(queue: .global()) { all.resume() }
        }
        if reader.status == .failed || mix.failed {
            writer.cancelWriting()
            throw ExportError.writer(reader.error?.localizedDescription ?? "the sound could not be read")
        }
        await writer.finishWriting()
        guard writer.status == .completed else { throw ExportError.writer(writer.error?.localizedDescription ?? "the file could not be finished") }
    }
}

extension AudioMux {
    /// What became of Voice cleanup while a plain recording's sound was added.
    public enum Cleanup: Equatable, Sendable {
        /// Nothing was cleaned: there was no microphone to clean, or the recording setting is off.
        case off
        /// The Microphone track went in cleaned. Noise removal is the one step a Mac can lack; the others ran either way.
        case cleaned(noiseRemovalUnavailable: Bool)
        /// Cleaning failed, so the Microphone track went in as recorded. `reason` says why, for the log.
        case failed(reason: String)
    }

    /// The Voice cleanup a plain MP4 recording gets: every step on at the project defaults, with no settings of its own.
    public static let recordingCleanup = VoiceCleanup(isOn: true)

    /// `mux`, with `microphone`, one of `audio`, cleaned first by `recordingCleanup` after the recording, never live. Nil mixes the
    /// files as they are. Other files, such as the System audio track, are never cleaned. When cleaning fails the microphone goes in as
    /// recorded and the answer says so, so the recording keeps its sound; this throws only when the sound cannot be added at all.
    /// The cleaned copy is removed again; the recorded files are the caller's to remove.
    public static func mux(video: URL, audio: [URL], cleaning microphone: URL?, to output: URL) async throws -> Cleanup {
        try await mux(video: video, audio: audio, cleaning: microphone, to: output, clean: cleanRecordingVoice)
    }

    /// How a plain MP4 recording's microphone is cleaned: `recordingCleanup` from the recorded file into a new one.
    public static let cleanRecordingVoice: @Sendable (URL, URL) throws -> VoiceCleanupReport = { input, cleaned in
        try VoiceCleanupRenderer.render(input, settings: recordingCleanup, to: cleaned)
    }

    /// `mux(video:audio:cleaning:to:)` with the cleaning done by `clean`, from the recorded file into the copy it is handed, so a
    /// recording or a test can make it fail.
    public static func mux(video: URL, audio: [URL], cleaning microphone: URL?, to output: URL,
                           clean: @escaping @Sendable (URL, URL) throws -> VoiceCleanupReport) async throws -> Cleanup {
        guard let microphone, audio.contains(microphone) else {
            try await mux(video: video, audio: audio, to: output)
            return .off
        }
        // Made in the temporary folder, uncompressed, so nothing is left beside the recording and the mix loses nothing.
        let cleaned = VoiceCleanupRenderer.temporaryFile()
        defer { try? FileManager.default.removeItem(at: cleaned) }
        // The renderer works synchronously and for a while, so it runs off the caller's thread.
        let reason: String
        do {
            let report = try await Task.detached(priority: .userInitiated) { try clean(microphone, cleaned) }.value
            do {
                try await mux(video: video, audio: audio.map { $0 == microphone ? cleaned : $0 }, to: output)
                return .cleaned(noiseRemovalUnavailable: report.noiseRemovalUnavailable)
            } catch {
                // A cleaned copy the mixer cannot read must not cost the recording its sound.
                reason = "the cleaned microphone could not be mixed: \(error)"
            }
        } catch {
            reason = "the microphone could not be cleaned: \(error)"
        }
        try await mux(video: video, audio: audio, to: output)
        return .failed(reason: reason)
    }
}
