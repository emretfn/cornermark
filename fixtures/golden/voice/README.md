# Voice cleanup audio

Inputs are mono 48 kHz float WAV files in `inputs/`, made from seeded synthetic signals (no microphone).
`renders.json` lists every input × chain: the `VoiceCleanup` settings (Low cut at 120 Hz, Noise gate at
-50 dBFS, Leveling to -16 LUFS), the renderer's report, the integrated loudness
of input and output (LUFS, rounded to 0.001), the output peak, and the output WAV `<input>/<chain>.wav`.
The steps always run in the fixed order Low cut → Noise removal → Noise gate → Leveling.
Low cut, Noise gate and Leveling are pure DSP and should match within a small tolerance. Noise removal has no
fixture: Apple's sound isolation unit gives slightly different samples from run to run (and between macOS
versions), so no byte-exact golden exists for it.
