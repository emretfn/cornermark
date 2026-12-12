# Swift performance baseline

The Rust port must not regress on any metric below (spec #64, Performance). Numbers are taken on the
maintainer's Mac, never in CI. Re-measure the Rust build on the same Mac with the same method.

Mac: Apple M2 Pro, 10 cores, 32 GB, macOS 26.5.2. Swift 6.3.3 (Xcode 26.6). Release 0.6.0 sources (850cc06).

| Metric | Swift baseline | How |
| --- | --- | --- |
| Export of a fixed one-minute project with zoom and motion blur | **41.0 s** wall (median of 3: 44.7, 41.0, 40.9), 71 s CPU, 1.3 GB peak, hardware H.264 (`ave.avc`), 408 MB out | `scripts/perf/baseline.sh 3` |
| Cold start | not measured | needs the release app launched with its status item and hot keys |
| Idle CPU and resident memory | not measured | same |
| Shortcut to first overlay frame | not measured | needs a real or posted global shortcut and a screen capture |
| Capture to Quick Access card | not measured | needs a real screen capture |
| CPU while recording 1080p60 | not measured | needs a real screen recording |

## The export benchmark

`scripts/perf/baseline.sh` builds `HarnessExport` in release (with `-enable-testing`, which its `@testable`
imports need), writes a synthetic 60 s, 2560 × 1440, 60 fps H.264 movie with `scripts/perf/make-movie.swift`, and
runs `HarnessExport run heavy` on it: the `heavy` project has three follow-cursor zooms (2.2×, 3×, 1.8×), a 1.4×
pointer with click presses, a gradient background with padding, shadow and corner radius, and motion blur at a
180° shutter over zooms and pointer. Output is the original 2560 × 1440 at 60 fps (3600 frames, 35 745 drawings).
Nothing touches the screen, input, microphone or camera. Run 1 overlapped other build work on the Mac.

## What is missing and why

The other five metrics need the agent to capture the display, post or tap real input, record the screen, or run
the user's installed app, which the agent permission rules in #64 forbid. They have to be measured by the
maintainer on this Mac before milestone 3 compares the overlay and capture paths, for example with Instruments'
App Launch and Activity Monitor templates on the release `Cornermark.app`.

## Rust measurements

### One-minute export (V1, 2026-12-12, same Mac)

`cargo run --release --locked -p cornermark-video --example export_bench -- <movie> <out dir>` over the same
synthetic movie (`scripts/perf/make-movie.swift`, 60 s, 2560 × 1440, 60 fps), with the `heavy` project's look:
gradient background, padding 64, shadow 50, corner radius 14. Output 2816 × 1696 at 60 fps (3600 frames), hardware
H.264 through AVFoundation, frames drawn by the wgpu compositor on Metal.

| Runs | Wall | CPU | Peak RSS |
| --- | --- | --- | --- |
| 3, idle Mac | 40.11 s, 40.15 s, 40.13 s | 24.9 s | 0.69 GB |

Median **40.1 s** against Swift's 41.0 s (Swift: 71 s CPU, 1.3 GB). Not yet the same work: the `heavy` project's three
follow-cursor zooms, its pointer and its motion blur come with V3 and V4, so each frame here is one drawing where
Swift's averages about ten (35 745 drawings for 3600 frames). In both apps the hardware encoder is the limit at this size: the Rust export spends about
30 s of its 40 waiting for the encoder to take the next frame, so the drawing V3 adds stays under it as long as it
runs on the GPU. Re-measure when V3 and V4 land. (The movie is 180 MB; the exported file 408 MB, as Swift's.)

### One-minute export with zooms and motion blur (V3, 2026-12-12, same Mac)

Same command and movie; the example now builds Swift's `heavy` project in full: three follow-cursor zooms (2.2×, 3×,
1.8×), the moving pointer with clicks, motion blur at 180° over zooms and pointer (scenario `heavy-v3`). The pointer
and click layers themselves are V4's, so the pointer only steers the zooms and the blur's sample counts here. As in
Swift every frame is blurred (the pointer never rests); frames where only the pointer moves draw the recording once,
frames where the camera moves average up to 64 placements in one GPU pass.

| Runs | Wall | CPU | Peak RSS |
| --- | --- | --- | --- |
| 5, Mac shared with other builds (load 6–47) | 40.21 s, 41.45 s, 40.61 s, 42.74 s, 47.06 s | 22–23 s | 0.69 GB |

Median **41.4 s** against Swift's 41.0 s (71 s CPU, 1.3 GB); the two runs at the lowest load, 40.2 s and 40.6 s, sit at
V1's 40.1 s, which suggests the hardware encoder is still the limit and the GPU blur hides under it. Not a clean
measurement: other agents' builds kept the load between 6 and 47 (three earlier runs at load 24–110 took 74–249 s).
**Re-measure on an idle Mac.** Before the nine-fetch filter for enlarged pictures, one 2816 × 1696 frame averaging 16
placements took 46 ms on the GPU (load ≈ 110); after it, 12 ms.

### Final numbers (M5, 2026-12-12, idle Mac)

See [perf-report.md](perf-report.md): one-minute export **39.8 s** (Rust) against **41.1 s** (Swift, same session), with
5 runs each, the load under 3, and the Rust side using 29 s against 72 s CPU and 0.69 GB against 1.39 GB of memory. The
report also covers launch, idle, GIF and Voice cleanup, and the metrics the maintainer measures.
