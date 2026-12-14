# Performance report: the Rust port against the Swift baseline

This is the final measurement of the Rust port ([M5], spec [#64], "Performance"). docs/perf-baseline.md has the Swift
baseline and how it was taken. Everything below was measured on the same Mac on 2026-12-12: an Apple M2 Pro with 10
cores and 32 GB, on macOS 26.5.2, with Swift 6.3.3 and the Rust workspace at 0.6.0 (`feat/rust-port` e9e7698). The
Swift numbers in the tables below were measured again in the same session, alternating with the Rust runs, so both
sides share the same machine state.

Every run started only when the one-minute load average was below 3. Before the first run, the load was 2.97 and
falling. Each run's starting load is in the raw log.

## Summary

| Budget metric (spec #64) | Swift | Rust | Verdict |
| --- | --- | --- | --- |
| Export of the one-minute project with zoom and motion blur | **41.13 s** (baseline 41.0 s) | **39.78 s** | No regression: 3.3% faster, 60% less CPU, half the memory |
| Cold start | measured by the maintainer | 213 ms to the menu bar item (isolated dev bundle, see below) | Swift side open, see [Maintainer measures](#maintainer-measures) |
| Idle CPU and resident memory | 0.08% CPU, 65 MB RSS (installed 0.5.0, not like-for-like) | 0.004% CPU, 66 MB RSS, 20 MB footprint (isolated) | Comparable; the maintainer confirms with the release builds |
| Shortcut to first overlay frame | maintainer | maintainer | Open: needs a real shortcut press and Screen Recording |
| Capture to Quick Access card | maintainer | maintainer | Open: needs a real capture |
| CPU while recording 1080p60 | maintainer | maintainer | Open: needs a real recording |

Measured beside the budget, with no regression in time:

| Extra | Swift | Rust |
| --- | --- | --- |
| GIF, one-minute 2560 × 1440 movie at 15 fps and 960 px | 15.95 s, 24.1 s CPU, 313 MB | **7.08 s**, 22.0 s CPU, 416 MB |
| Voice cleanup of one minute of microphone, all four steps | 1.56 s, 1.55 s CPU, 51 MB | **1.43 s**, 1.38 s CPU, 158 MB |
| Voice cleanup without Noise removal | 0.65 s, 0.64 s CPU, 18 MB | **0.54 s**, 0.50 s CPU, 132 MB |

The one regression is peak memory in the GIF and Voice cleanup benchmarks. These are not budget metrics; see
[Memory notes](#memory-notes).

## One-minute export

Command: `scripts/perf/compare.sh 5`. Each run alternates Rust (`export_bench`) and Swift (`HarnessExport run heavy`)
over the same synthetic 60 s, 2560 × 1440, 60 fps movie (`scripts/perf/make-movie.swift`). The project is Swift's
`heavy`: three follow-cursor zooms at 2.2×, 3× and 1.8×, the 1.4× pointer with presses at each click, a gradient
background with padding 64, shadow 50 and corner radius 14, and motion blur at 180° over the zooms and the pointer.
Both sides blur all 3600 frames, encode with hardware H.264 and write a 408 MB file. Peak memory is
`/usr/bin/time -l`'s maximum resident set size, the same tool for both sides.

| Run | Rust wall | Rust CPU | Rust peak | Swift wall | Swift CPU | Swift peak |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 39.95 s | 28.8 s | 688 MB | 41.16 s | 72.3 s | 1406 MB |
| 2 | 39.78 s | 28.3 s | 685 MB | 41.13 s | 71.9 s | 1386 MB |
| 3 | 39.80 s | 29.1 s | 701 MB | 41.14 s | 72.2 s | 1378 MB |
| 4 | 39.66 s | 28.3 s | 684 MB | 40.68 s | 72.2 s | 1385 MB |
| 5 | 39.62 s | 29.0 s | 680 MB | 40.77 s | 72.2 s | 1399 MB |
| **Median** | **39.78 s** | **28.8 s** | **685 MB** | **41.13 s** | **72.2 s** | **1386 MB** |

On an idle Mac, Rust is 1.35 s (3.3%) faster than Swift in the same session and 1.2 s faster than the 41.0 s
baseline. It uses 2.5× less CPU (0.72 cores against 1.76) and half the memory. The spread is small on both sides
(Rust 0.33 s, Swift 0.48 s). The hardware encoder sets the pace in both apps. V1 measured the Rust export waiting
about 30 of its 40 s for the encoder to take the next frame, so the GPU blur (up to 64 placements a frame in one pass)
stays hidden under the encoder. Swift draws each blurred frame as about ten drawings on the CPU and GPU (35 745 for
3600 frames). That accounts for its extra CPU.

This replaces the loaded runs that V3 (41.4 s) and V4 (42–76 s) recorded in docs/perf-baseline.md.

## Cold start and idle (Rust, measured here)

Command: `scripts/perf/launch.sh "build/perf/Cornermark Dev.app" 7 --isolated`.

- **The app.** This is the dev bundle from `rust/scripts/bundle.sh` (release profile, signed with
  `Cornermark Dev Self-Signed`). Its binary was rebuilt with
  `cargo build --release -p cornermark --config 'profile.release.package.cornermark.debug-assertions=true'`. Debug
  assertions are needed because the app honours `CORNERMARK_ISOLATED_ROOT` only with them. They are on only in the
  `cornermark` crate; Rune, wgpu and every other dependency are built as in release. The figures are therefore a
  slight upper bound for the release app.
- **Isolation.** The app runs with `CORNERMARK_ISOLATED_ROOT` in a scratch folder. That folder is seeded with every
  global shortcut off and no update check, so the run registered no hot key, made no network request, and read or
  wrote nothing of the developer's. The run triggered no TCC activity: `log show` for `tccd` lists no Cornermark Dev
  line.
- **What is measured.** `scripts/perf/launch-probe.swift` starts the app with `open -n -g` and times two things:
  until the app's process exists, and until that process owns a window at the status-bar level (the menu bar item).
  It reads only window owners and levels, which needs no permission. Each run then stops the app.
- **Warm cache.** These are warm-cache launches. The binary is in the file cache after the first run, which was also
  the slowest.

| Runs | Process | Menu bar item |
| --- | --- | --- |
| 7 | 34–64 ms | 238, 206, 214, 208, 214, 200, 213 ms: **median 213 ms** |

Idle, from the last run, 5 s after the menu bar item appeared, sampled every second for 60 s:
**0.002 s CPU in 60 s (0.004%)**, resident size 66.1 MB, physical footprint 20.1 MB (Activity Monitor's "Memory").

For reference only, the installed Swift 0.5.0 app was already running in the developer's session (19 days up, with
its history, shortcuts and status item). It used 0.05 s of CPU in 60 s (0.08%) at 65 MB RSS; over its 19 days it
averaged 0.03%. That is not a like-for-like comparison, because the Rust run had no hot keys, an empty History and no
update service. The maintainer measures both release apps the same way below.

## GIF and Voice cleanup

Command: the same `scripts/perf/compare.sh 5` run. The two benchmarks:

- **GIF.** The one-minute movie converted at the app's standard options, 15 fps and longest side 960: Swift
  `GifConverter` (`HarnessExport run gif`) against Rust `cornermark_record::gif::convert` (`gif_bench`).
- **Voice cleanup.** A one-minute 48 kHz mono AAC microphone file, made from `say` speech with noise added at about
  -40 dBFS. It goes through a new recording's Voice cleanup (Low cut 80 Hz, Noise removal through Apple's sound
  isolation unit, Noise gate -50 dB, Leveling) into an AAC `.m4a`, as the editor's cleaned copy is written. This is
  Swift `VoiceCleanupRenderer.render` (`HarnessExport voice`) against Rust `voice::render` with
  `voice_cache::write` (`voice_bench`). The second voice row turns Noise removal off.

| Benchmark (median of 5) | Swift wall | Swift CPU | Swift peak | Rust wall | Rust CPU | Rust peak |
| --- | --- | --- | --- | --- | --- | --- |
| GIF (900 frames, 960 × 540) | 15.95 s | 24.1 s | 313 MB | **7.08 s** | 22.0 s | 416 MB |
| Voice cleanup | 1.56 s | 1.55 s | 51 MB | **1.43 s** | 1.38 s | 158 MB |
| Voice cleanup, no Noise removal | 0.65 s | 0.64 s | 18 MB | **0.54 s** | 0.50 s | 132 MB |

Every run fell within 3% of its median; the raw lines are in `build/perf/measure.log` after a run. The Rust GIF is
115.1 MB against Swift's 108.9 MB (+5.7%). R6 notes that its palette is Rust's own, because ImageIO's cannot be
reproduced. Both sides cleaned the voice with Noise removal available (`unavailable=false`).

### Memory notes

- **Voice cleanup.** Rust decodes the whole microphone track into memory and keeps the cleaned channels there too.
  That is V5's design: the preview plays the cleaned sound from memory. Swift streams from file to file in chunks.
  About 110 MB of the Rust peak is fixed, since the run without Noise removal already peaks at 132 MB. Ten minutes of
  microphone adds roughly 2 × 115 MB of f32 samples. This is not a budget metric, and the export's own peak (which
  includes the mix) is half of Swift's. It is worth keeping in mind for very long recordings.
- **GIF.** Rust scales frames on every core and shares a palette across 15-megapixel batches (R6). That is why it is
  2.25× faster and holds about 100 MB more.

## Maintainer measures

These need a real shortcut press, Screen Recording, or a real capture and recording. The agent permission rules in
[#64] forbid all three, and F1 could not measure them for Swift either, so both columns are open. Run everything on
this Mac, idle, with default settings on a 2× display. Use the Swift 0.6.0 release app and the Rust release app,
signed with the same certificate.

1. Build the Rust release app:
   `CORNERMARK_SIGN_IDENTITY="Cornermark Self-Signed" rust/scripts/bundle.sh --release` builds
   `rust/target/bundle/Cornermark.app`. Running it as the real app is the same as installing the first Rust release.
   It imports the Swift preferences once (M1) and uses the same History folder.
2. In System Settings → Privacy & Security, give Accessibility to the terminal that runs the probes, so it can post
   the shortcuts. Make sure each app has Screen Recording.
3. Quit Cornermark. Then, for each app:

   ```bash
   scripts/perf/maintainer.sh /Applications/Cornermark.app cornermark           # Swift 0.6.0
   # quit it, then:
   scripts/perf/maintainer.sh rust/target/bundle/Cornermark.app cornermark      # Rust
   ```

   `maintainer.sh` runs four measurements, each read from outside the app with the same probe for both apps:
   - **Launch to the menu bar item, and idle.** `launch.sh`, 7 launches and the median; the last launch is also
     sampled idle for 60 s.
   - **Shortcut to overlay.** ⌃⇧2 (Area), 10 times, with Escape after each. The probe times the key press until a
     window of the app covering a whole display is on screen.
   - **Capture to card.** ⌃⇧4 (full display), 10 times, 10 s apart. The probe times the key press until a window
     smaller than 900 × 900 points is on screen. The card is the first such window; check that a HUD does not come
     first.
   - **CPU while recording 1080p60.** `cornermark://record?x=0&y=0&width=960&height=540&style=video` records
     1920 × 1080 px at 60 fps on a 2× display. Before the run, play a video in that corner (QuickTime Player). The app
     is sampled for 30 s, then `cornermark://record/stop` stops the recording; delete the test recording afterwards.
     ScreenCaptureKit does part of its work in `replayd`, so look at it in Activity Monitor too.

   The probe's "on screen" is the window server's flag, a little before the first frame is composited. For the
   latencies, the comparison between the two apps is what counts.
4. Fill in this table and copy it into the umbrella PR (#110):

| Metric | Swift 0.6.0 | Rust | No regression? |
| --- | --- | --- | --- |
| Launch to menu bar item (median of 7) | | | |
| Idle CPU over 60 s | | | |
| Idle resident size / footprint | | | |
| Shortcut to overlay (median of 10) | | | |
| Capture to card (median of 10) | | | |
| CPU while recording 1080p60 (30 s) | | | |

`rust/scripts/check-real-recording.sh` also prints the CPU of its one-second self-test recording of its own window.
That figure only confirms the recording works; it is no substitute for row 6.

**Windows** performance is judged on real hardware during the acceptance pass: see docs/acceptance.md and the
Windows checklist in docs/windows-deviations.md. That covers shortcut to overlay with DXGI and with the Graphics
Capture fallback, CPU while recording 1080p60, and export time.

[#64]: https://github.com/emretfn/cornermark/issues/64
[M5]: https://github.com/emretfn/cornermark/issues/109
