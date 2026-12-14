import CoreGraphics
import Foundation
@testable import CornermarkCore

/// Synthetic pictures for fixture inputs, made the same way every run, and PNG encoding for the outputs.
enum Images {
    static func png(_ image: CGImage) -> Data { AssetStore.pngData(from: image)! }

    static func image(width: Int, height: Int, draw: (CGContext) -> Void) -> CGImage {
        let ctx = Bitmap.makeContext(width: width, height: height, yDown: true)!
        draw(ctx)
        return ctx.makeImage()!
    }

    static func solid(_ w: Int, _ h: Int, _ c: RGBA) -> CGImage {
        image(width: w, height: h) { ctx in ctx.setFillColor(c.cgColor); ctx.fill(CGRect(x: 0, y: 0, width: w, height: h)) }
    }

    /// The renderer tests' detail picture: a soft gradient, 1px stripes, a checkerboard, text and shapes.
    static func detail(_ w: Int = 260, _ h: Int = 170) -> CGImage {
        image(width: w, height: h) { ctx in
            let grad = CGGradient(colorsSpace: Bitmap.sRGB, colors: [RGBA(0.86, 0.93, 1).cgColor, RGBA(1, 0.96, 0.88).cgColor] as CFArray, locations: [0, 1])!
            ctx.drawLinearGradient(grad, start: .zero, end: CGPoint(x: CGFloat(w), y: CGFloat(h)), options: [])
            ctx.setFillColor(RGBA(0.1, 0.1, 0.15).cgColor)
            for x in stride(from: 12, to: 120, by: 2) { ctx.fill(CGRect(x: x, y: 14, width: 1, height: 36)) }
            for row in 0..<6 { for col in 0..<10 where (row + col) % 2 == 0 {
                ctx.fill(CGRect(x: 140 + col * 6, y: 14 + row * 6, width: 6, height: 6))
            } }
            TextLayout(string: "Hello Cornermark 4821", fontSize: 15, style: .bold).draw(at: CGPoint(x: 12, y: 68), color: RGBA(0.05, 0.05, 0.1), in: ctx)
            TextLayout(string: "account 0042 7781 9930", fontSize: 11, style: .mono).draw(at: CGPoint(x: 12, y: 92), color: RGBA(0.2, 0.2, 0.25), in: ctx)
            ctx.setFillColor(RGBA(0.9, 0.35, 0.3).cgColor)
            ctx.fillEllipse(in: CGRect(x: 190, y: 90, width: 50, height: 50))
            ctx.setFillColor(RGBA(0.2, 0.5, 0.85).cgColor)
            ctx.fill(CGRect(x: 14, y: 120, width: 90, height: 34))
        }
    }

    /// Opaque rows of seeded noise: every row differs, so the stitcher can find any overlap.
    static func randomRows(width: Int, height: Int, seed: UInt64) -> CGImage {
        var rng = SplitMix64(state: seed)
        var bytes = [UInt8](repeating: 255, count: width * height * 4)
        for i in 0..<(width * height) {
            let v = rng.next()
            bytes[i * 4] = UInt8(truncatingIfNeeded: v)
            bytes[i * 4 + 1] = UInt8(truncatingIfNeeded: v >> 8)
            bytes[i * 4 + 2] = UInt8(truncatingIfNeeded: v >> 16)
        }
        return PixelBuffer(width: width, height: height, bytes: bytes).makeImage()!
    }

    static func rows(_ image: CGImage, _ rows: Range<Int>) -> CGImage {
        image.cropping(to: CGRect(x: 0, y: rows.lowerBound, width: image.width, height: rows.count))!
    }

    /// A Codable value as sorted, pretty JSON: the Swift app's own file format for documents and projects.
    static func encoded<T: Encodable>(_ value: T) -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .prettyPrinted, .withoutEscapingSlashes]
        return try! encoder.encode(value) + Data("\n".utf8)
    }
}
