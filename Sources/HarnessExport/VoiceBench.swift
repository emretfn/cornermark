import CornermarkCore
import CornermarkVideoEditor
import Foundation

/// Cleans the microphone file `input` with a new recording's Voice cleanup into `output` (AAC for .m4a), as the video editor's
/// cache does, and prints one line: the counterpart of the Rust `voice_bench` example (docs/perf-report.md).
func runVoice(input: URL, output: URL, noiseRemoval: Bool) throws {
    let settings = VoiceCleanup(isOn: true, noiseRemovalOn: noiseRemoval)
    let c0 = cpuSeconds(), w0 = now()
    let r = try VoiceCleanupRenderer.render(input, settings: settings, to: output)
    let wall = now() - w0, cpu = cpuSeconds() - c0
    report([("scenario", "voice"), ("noise_removal", "\(noiseRemoval)"), ("unavailable", "\(r.noiseRemovalUnavailable)"), ("wall_s", f(wall, 3)),
            ("cpu_s", f(cpu, 3)), ("peak_mb", f(peakMemoryMB(), 0)), ("out", output.path)])
}
