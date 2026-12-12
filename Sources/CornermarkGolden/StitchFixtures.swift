import CoreGraphics
import Foundation
@testable import CornermarkCore

/// Scroll stitches: frames cut from a seeded page, fed to `ScrollStitcher` in order, with each frame's outcome and
/// the stitched page.
enum StitchFixtures {
    struct Scenario {
        var name: String
        var options = ScrollStitcher.Options()
        var frames: [PixelBuffer]
    }

    static let page = PixelBuffer(image: Images.randomRows(width: 60, height: 1000, seed: 11))!
    static let header = PixelBuffer(image: Images.randomRows(width: 60, height: 40, seed: 100))!
    static let footer = PixelBuffer(image: Images.randomRows(width: 60, height: 30, seed: 200))!

    static func slice(_ p: PixelBuffer, _ rows: Range<Int>) -> PixelBuffer {
        PixelBuffer(width: p.width, height: rows.count, bytes: Array(p.bytes[(rows.lowerBound * p.width * 4)..<(rows.upperBound * p.width * 4)]))
    }

    static func stack(_ parts: PixelBuffer...) -> PixelBuffer {
        PixelBuffer(width: parts[0].width, height: parts.map(\.height).reduce(0, +), bytes: parts.flatMap(\.bytes))
    }

    static func transposed(_ p: PixelBuffer) -> PixelBuffer {
        var t = [UInt8](repeating: 0, count: p.bytes.count)
        for y in 0..<p.height { for x in 0..<p.width { for c in 0..<4 { t[(x * p.height + y) * 4 + c] = p.bytes[(y * p.width + x) * 4 + c] } } }
        return PixelBuffer(width: p.height, height: p.width, bytes: t)
    }

    static func scenarios() -> [Scenario] {
        let padding = PixelBuffer(width: 60, height: 12, bytes: [UInt8](repeating: 255, count: 60 * 12 * 4))
        var blink = slice(page, 140..<440)
        for x in 0..<2 { for c in 0..<3 { blink.bytes[(150 * 60 + x) * 4 + c] ^= 0xFF } }
        var manual = ScrollStitcher.Options(); manual.stickyStart = 40; manual.stickyEnd = 0
        var horizontal = ScrollStitcher.Options(); horizontal.axis = .horizontal
        let solid = PixelBuffer(width: 60, height: 300, bytes: [UInt8](repeating: 200, count: 60 * 300 * 4))
        return [
            Scenario(name: "overlapping-slices", frames: [0, 140, 300, 390, 600, 700].map { slice(page, $0..<($0 + 300)) }),
            Scenario(name: "sticky-header-footer", frames: [0, 150, 300, 450, 520].map { stack(header, slice(page, $0..<($0 + 230)), footer) }),
            Scenario(name: "header-ending-in-padding", frames: [0, 120, 240, 400].map { stack(slice(header, 0..<30), padding, slice(page, $0..<($0 + 258))) }),
            Scenario(name: "manual-sticky-header", options: manual, frames: [0, 100, 200, 300].map { stack(header, slice(page, $0..<($0 + 220))) }),
            Scenario(name: "no-movement-backward-and-jump", frames: [
                slice(page, 0..<300), slice(page, 100..<400), slice(page, 100..<400), slice(page, 50..<350),
                slice(page, 690..<990), slice(page, 200..<500),
            ]),
            Scenario(name: "size-mismatch", frames: [slice(page, 0..<300), slice(page, 100..<350), slice(page, 100..<400)]),
            Scenario(name: "tolerates-a-blink", frames: [slice(page, 0..<300), blink, slice(page, 300..<600)]),
            Scenario(name: "solid-frames", frames: [solid, solid, slice(page, 0..<300)]),
            Scenario(name: "horizontal", options: horizontal, frames: [0, 140, 300, 390].map { transposed(slice(page, $0..<($0 + 300))) }),
        ]
    }

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        for scenario in scenarios() {
            var stitcher = ScrollStitcher(options: scenario.options)
            var outcomes: [JSON] = []
            var lineCounts: [JSON] = []
            for (i, frame) in scenario.frames.enumerated() {
                let image = frame.makeImage()!
                out["\(scenario.name)/frame-\(i).png"] = Images.png(image)
                outcomes.append(Reflect.json(stitcher.add(image)))
                lineCounts.append(.int(stitcher.lineCount))
            }
            let o = scenario.options
            out[scenario.name + ".json"] = JSON.object([
                "options": [
                    "axis": .string(o.axis == .vertical ? "vertical" : "horizontal"),
                    "stickyStart": o.stickyStart.map { .int($0) } ?? .null, "stickyEnd": o.stickyEnd.map { .int($0) } ?? .null,
                    "maxStickyFraction": .double(o.maxStickyFraction), "minOverlap": .int(o.minOverlap), "mismatchTolerance": .double(o.mismatchTolerance),
                ],
                "frames": .array(scenario.frames.indices.map { .string("\(scenario.name)/frame-\($0).png") }),
                "outcomes": .array(outcomes),
                "lineCountAfterEachFrame": .array(lineCounts),
                "lineCount": .int(stitcher.lineCount),
                "image": stitcher.image == nil ? .null : .string(scenario.name + ".png"),
            ]).data
            if let image = stitcher.image { out[scenario.name + ".png"] = Images.png(image) }
        }
        return out
    }

    static let readme = """
    # Scroll stitches

    Each `<name>.json` names its frames (`<name>/frame-<i>.png`, fed to `ScrollStitcher.add` in order), the
    stitcher options, each frame's `Outcome` (`{"case": ...}`, `appended` carries `lines`), the line count after
    each frame, and the stitched page `<name>.png`. Stitching is exact, so the page should match byte for byte.

    """
}
