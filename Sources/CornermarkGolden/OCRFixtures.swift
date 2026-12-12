import AppKit
import CoreImage
import CoreImage.CIFilterBuiltins
import CornermarkCore
@testable import CornermarkShell

/// Text and QR recognition (`OCR.swift`) as the Swift app runs it: pictures drawn here (text rendered with the
/// system font, QR codes from CoreImage, the same way the shell harness draws them), each recognized with the app's
/// `recognizeSync` (on-device Vision; no screen, no permission), and `readingOrder` on fixed boxes.
enum OCRFixtures {
    static let textLines = ["Hello Cornermark OCR", "Second line 12345", "Third line done"]
    static let qrPayload = "https://example.com/cornermark?ref=qr-42"

    static func pictures() -> [(String, CGImage)] {
        [
            ("text-lines", textImage(textLines)),
            ("qr", qrImage(qrPayload)),
            ("text-and-qr", stacked(textImage(["Order 4711"]), qrImage("cornermark-ticket-9"))),
            ("blank", blank(300, 200)),
            ("turkish", textImage(["Çalışma ışığı güneş"])),
            ("two-columns", columns()),
        ]
    }

    static func files() throws -> [String: Data] {
        var files: [String: Data] = ["README.md": Data(readme.utf8), "reading-order.json": readingOrderCases().data]
        for (name, image) in pictures() {
            files["\(name).png"] = Images.png(image)
            files["\(name).json"] = try recognized(image).data
        }
        return files
    }

    static func recognized(_ image: CGImage) throws -> JSON {
        let result = try recognizeSync(image)
        return [
            "lines": .array(result.lines.map { ["text": .string($0.text), "box": box($0.box)] }),
            "qrPayloads": .array(result.qrPayloads.map(JSON.string)),
            "text": .string(result.text),
            "clipboardText": .string(result.clipboardText),
            "isEmpty": .bool(result.isEmpty),
        ]
    }

    /// Vision's normalized box (origin bottom-left), to four places so the file does not carry float noise.
    static func box(_ r: CGRect) -> JSON {
        func q(_ v: CGFloat) -> JSON { .double((Double(v) * 10_000).rounded() / 10_000) }
        return ["x": q(r.origin.x), "y": q(r.origin.y), "width": q(r.size.width), "height": q(r.size.height)]
    }

    static func readingOrderCases() -> JSON {
        func line(_ text: String, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> OCRLine {
            OCRLine(text: text, box: CGRect(x: x, y: y, width: w, height: h))
        }
        let cases: [(String, [OCRLine])] = [
            ("rows and a shared row", [line("bottom", 0.1, 0.1, 0.3, 0.1), line("right", 0.6, 0.81, 0.3, 0.1), line("left", 0.1, 0.8, 0.3, 0.1)]),
            ("just under half a line apart share a row", [line("b", 0.5, 0.5, 0.2, 0.1), line("a", 0.1, 0.451, 0.2, 0.1)]),
            ("exactly half a line apart start a new row", [line("b", 0.5, 0.5, 0.2, 0.1), line("a", 0.1, 0.45, 0.2, 0.1)]),
            ("the smaller height decides", [line("tall", 0.1, 0.4, 0.2, 0.4), line("short", 0.7, 0.62, 0.2, 0.04)]),
            ("a row compares with its first box", [line("c", 0.05, 0.42, 0.1, 0.1), line("b", 0.4, 0.46, 0.1, 0.1), line("a", 0.1, 0.5, 0.1, 0.1)]),
            ("equal heights keep their order", [line("first", 0.1, 0.5, 0.2, 0.1), line("second", 0.1, 0.5, 0.2, 0.1)]),
            ("empty", []),
        ]
        return .array(cases.map { name, lines in
            [
                "name": .string(name),
                "input": .array(lines.map { ["text": .string($0.text), "box": Reflect.rect($0.box)] }),
                "output": .array(readingOrder(lines).map { .string($0.text) }),
            ]
        })
    }

    // MARK: Pictures (as `HarnessShell/Support.swift` draws them)

    static let space = CGColorSpace(name: CGColorSpace.sRGB)!

    static func context(_ w: Int, _ h: Int) -> CGContext {
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        return ctx
    }

    static func draw(_ ctx: CGContext, _ text: String, at p: CGPoint, size: CGFloat) {
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        (text as NSString).draw(at: p, withAttributes: [.font: NSFont.systemFont(ofSize: size, weight: .medium), .foregroundColor: NSColor.black])
        NSGraphicsContext.restoreGraphicsState()
    }

    static func textImage(_ lines: [String], size: CGFloat = 44, width: Int = 700) -> CGImage {
        let lineHeight = size * 1.5
        let h = Int(lineHeight * CGFloat(lines.count) + 40)
        let ctx = context(width, h)
        for (i, line) in lines.enumerated() {
            draw(ctx, line, at: CGPoint(x: 24, y: CGFloat(h) - 20 - lineHeight * CGFloat(i + 1) + 8), size: size)
        }
        return ctx.makeImage()!
    }

    static func qrImage(_ payload: String, module: Int = 8, quiet: Int = 4) -> CGImage {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(payload.utf8)
        f.correctionLevel = "M"
        let raw = f.outputImage!
        let n = Int(raw.extent.width)
        let side = (n + 2 * quiet) * module
        let ctx = context(side, side)
        let cg = CIContext().createCGImage(raw, from: raw.extent)!
        ctx.interpolationQuality = .none
        ctx.draw(cg, in: CGRect(x: quiet * module, y: quiet * module, width: n * module, height: n * module))
        return ctx.makeImage()!
    }

    static func stacked(_ top: CGImage, _ bottom: CGImage) -> CGImage {
        let w = max(top.width, bottom.width), h = top.height + bottom.height
        let ctx = context(w, h)
        ctx.draw(bottom, in: CGRect(x: 0, y: 0, width: bottom.width, height: bottom.height))
        ctx.draw(top, in: CGRect(x: 0, y: bottom.height, width: top.width, height: top.height))
        return ctx.makeImage()!
    }

    static func blank(_ w: Int, _ h: Int) -> CGImage { context(w, h).makeImage()! }

    /// Two boxes side by side on one row, and a line below both: reading order across columns.
    static func columns() -> CGImage {
        let ctx = context(1000, 260)
        draw(ctx, "Left side", at: CGPoint(x: 24, y: 160), size: 44)
        draw(ctx, "Right side", at: CGPoint(x: 600, y: 160), size: 44)
        draw(ctx, "Below both", at: CGPoint(x: 24, y: 40), size: 44)
        return ctx.makeImage()!
    }

    static let readme = """
    # OCR

    Text and QR recognition (`OCR.swift`): the pictures are inputs, the JSON beside each is what the Swift app's
    `recognizeSync` (Vision: accurate text with language correction, tr-TR and en-US when supported, and QR codes)
    answers for it on the machine that generated the fixtures.

    - `<name>.png`: the picture (8-bit sRGB). Text is the system font, medium, 44 pt, black on white; QR codes are
      CoreImage's generator at correction level M, 8 px modules, a 4-module quiet zone.
    - `<name>.json`: `lines` in reading order (`text`, Vision's normalized `box`, origin bottom-left, to four places),
      `qrPayloads` (top to bottom), `text` (lines joined by newlines), `clipboardText` (the text, then each payload,
      one per line) and `isEmpty`.
    - `reading-order.json`: `readingOrder` on fixed boxes: each case's `input` lines and the `output` texts in order.

    """
}
