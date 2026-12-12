# Golden fixtures

What the Swift app answers for fixed inputs. The Rust port's tests read these files and must reproduce them
(images within a stated pixel tolerance, audio within a stated sample tolerance, everything else exactly).

Regenerate from the Swift code with `swift run GoldenFixtures` (all) or `swift run GoldenFixtures <folder> ...`.
Two runs give the same bytes, and `swift test --filter GoldenFixturesTests` fails when these files no longer
match a fresh run. Never edit them by hand. Nothing here needs a permission: no screen, input, microphone or
camera is touched; every input is synthetic and is stored next to its output.

Each folder has a README describing its format. JSON is written with sorted keys and two-space indent; Swift
enums are `{"case": name, ...}`, a labelled payload keeps its labels, a single unlabelled one is `value`
(several are `value0`, `value1`, ...). Rects are `{x, y, width, height}` except inside the app's own Codable
files (`*.document.json`, `*.project.json`), which keep the app's encoding.
