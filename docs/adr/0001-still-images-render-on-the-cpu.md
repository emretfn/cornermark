# Still images render on the CPU

Status: accepted (maintainer, 2026-12-14). Spec #64 asked for GPU rendering; this decision replaces that part.

The Rust port renders still images (the image editor's canvas, saved and copied pictures, History's edited
renders) on the CPU with tiny-skia, as the Swift app does with CoreGraphics. The video compositor and the
video export stay on the GPU.

Why: the still-image renderer must produce the same pixels as Swift's golden fixtures on every machine, including CI
runners without a GPU, and a single picture renders well inside a frame on the CPU. A GPU path would add a second
renderer to keep in step for no visible gain.

Consequences: `cornermark-render` keeps one CPU renderer for documents; the editor's live preview redraws through it.
Revisit if editing very large pictures becomes slow.
