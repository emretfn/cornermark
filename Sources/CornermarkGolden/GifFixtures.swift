import AVFoundation
import CoreGraphics
import CornermarkCapture
import Foundation
import ImageIO

/// The GIF a recording becomes (`GifConverter`): synthetic videos, written with AVAssetWriter from pictures the Rust tests
/// draw the same way, turned into GIFs, and what each GIF holds. Only what does not move between runs is written: the
/// sizes, the frame count and delays, the file's structure, and which known colour each frame shows at fixed points. The
/// H.264 video and the GIF's exact palette are not byte-stable inputs, so neither is stored.
enum GifFixtures {
    /// The flat colours of the `blocks` pattern, RGB.
    static let colors: [(String, [Int])] = [
        ("red", [230, 40, 40]), ("green", [40, 180, 60]), ("blue", [40, 80, 220]),
        ("yellow", [240, 200, 40]), ("purple", [150, 60, 190]), ("white", [240, 240, 240]),
    ]
    static let black = ("black", [16, 16, 16])

    struct Case {
        var name: String
        var pattern: String
        var width: Int
        var height: Int
        /// Frame times in 1/600 s.
        var times: [Int]
        /// The video's end in 1/600 s.
        var end: Int
        var fps: Int?
        var maxPixel: Int?
    }

    static func steady(_ fps: Int, seconds: Double) -> [Int] {
        (0..<Int((seconds * Double(fps)).rounded())).map { $0 * 600 / fps }
    }

    static let cases: [Case] = [
        Case(name: "blocks-30fps", pattern: "blocks", width: 640, height: 360, times: steady(30, seconds: 2), end: 1200),
        Case(name: "blocks-scaled", pattern: "blocks", width: 1000, height: 562, times: steady(30, seconds: 1), end: 600),
        Case(name: "blocks-held", pattern: "blocks", width: 320, height: 240, times: [0, 60, 300, 822, 840, 1770], end: 1800),
        Case(name: "blocks-fps50-max100", pattern: "blocks", width: 320, height: 180, times: steady(60, seconds: 1), end: 600, fps: 60, maxPixel: 100),
        Case(name: "blocks-fps1", pattern: "blocks", width: 320, height: 180, times: steady(10, seconds: 2.5), end: 1500, fps: 0),
        Case(name: "gradient", pattern: "gradient", width: 256, height: 256, times: steady(30, seconds: 1), end: 600),
    ]

    /// Frame `i` of a pattern, BGRA rows of `width * 4` bytes, top row first.
    static func picture(_ pattern: String, _ i: Int, width w: Int, height h: Int) -> [UInt8] {
        var out = [UInt8](repeating: 255, count: w * h * 4)
        func put(_ x: Int, _ y: Int, _ rgb: [Int]) {
            let o = (y * w + x) * 4
            out[o] = UInt8(rgb[2]); out[o + 1] = UInt8(rgb[1]); out[o + 2] = UInt8(rgb[0])
        }
        switch pattern {
        case "blocks":
            let background = colors[i % colors.count].1
            let q = i % 4
            let bx = (q == 1 || q == 2 ? w / 2 : 0) + w / 8, by = (q >= 2 ? h / 2 : 0) + h / 8
            for y in 0..<h {
                for x in 0..<w {
                    let inBlock = x >= bx && x < bx + w / 4 && y >= by && y < by + h / 4
                    put(x, y, inBlock ? black.1 : background)
                }
            }
        default:
            for y in 0..<h { for x in 0..<w { put(x, y, [x * 255 / (w - 1), y * 255 / (h - 1), (i * 40) % 256]) } }
        }
        return out
    }

    static func writeVideo(_ c: Case, to url: URL) throws {
        try? FileManager.default.removeItem(at: url)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: c.width, AVVideoHeightKey: c.height,
            AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: c.width * c.height * 30],
        ])
        input.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: c.width,
            kCVPixelBufferHeightKey as String: c.height,
        ])
        writer.add(input)
        guard writer.startWriting() else { throw writer.error! }
        writer.startSession(atSourceTime: .zero)
        for (i, t) in c.times.enumerated() {
            while !input.isReadyForMoreMediaData { usleep(1000) }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &buffer)
            let pb = buffer!
            CVPixelBufferLockBaseAddress(pb, [])
            let base = CVPixelBufferGetBaseAddress(pb)!.assumingMemoryBound(to: UInt8.self)
            let row = CVPixelBufferGetBytesPerRow(pb)
            let pixels = picture(c.pattern, i, width: c.width, height: c.height)
            for y in 0..<c.height {
                pixels.withUnsafeBufferPointer { p in (base + y * row).update(from: p.baseAddress! + y * c.width * 4, count: c.width * 4) }
            }
            CVPixelBufferUnlockBaseAddress(pb, [])
            adaptor.append(pb, withPresentationTime: CMTime(value: CMTimeValue(t), timescale: 600))
        }
        input.markAsFinished()
        writer.endSession(atSourceTime: CMTime(value: CMTimeValue(c.end), timescale: 600))
        let done = DispatchSemaphore(value: 0)
        writer.finishWriting { done.signal() }
        done.wait()
        guard writer.status == .completed else { throw writer.error ?? GifError.encoder("video not written") }
    }

    static func convert(_ video: URL, to gif: URL, options: GifOptions) throws -> GifReport {
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: Result<GifReport, Error>?
        Task.detached {
            do { result = .success(try await GifConverter.convert(video, to: gif, options: options)) } catch { result = .failure(error) }
            done.signal()
        }
        done.wait()
        return try result!.get()
    }

    /// The blocks of a GIF file: the loop count and, per frame, what its descriptor and control extension say.
    struct Structure {
        var globalPalette: Bool
        var loops: Int?
        var frames: [[String: JSON]] = []
    }

    static func structure(_ data: Data) -> Structure {
        let b = [UInt8](data)
        var s = Structure(globalPalette: b[10] & 0x80 != 0, loops: nil)
        var i = 13 + (b[10] & 0x80 != 0 ? 3 << (Int(b[10] & 7) + 1) : 0)
        var control: [String: JSON] = [:]
        func skip(_ j: Int) -> Int { var j = j; while b[j] != 0 { j += Int(b[j]) + 1 }; return j + 1 }
        while i < b.count {
            switch b[i] {
            case 0x21:
                if b[i + 1] == 0xF9 {
                    let packed = b[i + 3]
                    control = ["delay": .int(Int(b[i + 4]) | Int(b[i + 5]) << 8), "disposal": .int(Int(packed >> 2) & 7),
                               "transparent": .bool(packed & 1 != 0)]
                } else if b[i + 1] == 0xFF, b[i + 2] == 11, String(bytes: b[(i + 3)..<(i + 14)], encoding: .ascii) == "NETSCAPE2.0" {
                    s.loops = Int(b[i + 16]) | Int(b[i + 17]) << 8
                }
                i = skip(i + 2)
            case 0x2C:
                func le(_ j: Int) -> Int { Int(b[j]) | Int(b[j + 1]) << 8 }
                let packed = b[i + 9]
                var frame = control
                frame["rect"] = .array([.int(le(i + 1)), .int(le(i + 3)), .int(le(i + 5)), .int(le(i + 7))])
                frame["localPalette"] = .bool(packed & 0x80 != 0)
                frame["paletteSize"] = .int(packed & 0x80 != 0 ? 1 << (Int(packed & 7) + 1) : 0)
                frame["interlaced"] = .bool(packed & 0x40 != 0)
                s.frames.append(frame)
                control = [:]
                i = skip(i + 10 + (packed & 0x80 != 0 ? 3 << (Int(packed & 7) + 1) : 0) + 1)
            default:
                i = b.count
            }
        }
        return s
    }

    /// The nearest known colour of the `blocks` pattern at `rgb`.
    static func label(_ rgb: [Int]) -> String {
        (colors + [black]).min { a, b in distance(a.1, rgb) < distance(b.1, rgb) }!.0
    }

    static func distance(_ a: [Int], _ b: [Int]) -> Int { zip(a, b).map { ($0 - $1) * ($0 - $1) }.reduce(0, +) }

    /// Every frame of the GIF as ImageIO composes it, RGBA.
    static func decoded(_ gif: URL) -> [(pixels: [UInt8], width: Int, height: Int)] {
        guard let source = CGImageSourceCreateWithURL(gif as CFURL, nil) else { return [] }
        return (0..<CGImageSourceGetCount(source)).compactMap { index in
            guard let image = CGImageSourceCreateImageAtIndex(source, index, nil) else { return nil }
            let w = image.width, h = image.height
            var bytes = [UInt8](repeating: 0, count: w * h * 4)
            bytes.withUnsafeMutableBytes { raw in
                let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            }
            return (bytes, w, h)
        }
    }

    /// Every frame of a video, RGBA, by its time in seconds.
    static func videoFrames(_ url: URL) throws -> [(time: Double, pixels: [UInt8])] {
        let asset = AVURLAsset(url: url)
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: asset.tracks(withMediaType: .video)[0],
                                              outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
        reader.add(output)
        reader.startReading()
        var out: [(Double, [UInt8])] = []
        while let sample = output.copyNextSampleBuffer(), let pb = CMSampleBufferGetImageBuffer(sample) {
            CVPixelBufferLockBaseAddress(pb, .readOnly)
            let w = CVPixelBufferGetWidth(pb), h = CVPixelBufferGetHeight(pb), row = CVPixelBufferGetBytesPerRow(pb)
            let base = CVPixelBufferGetBaseAddress(pb)!.assumingMemoryBound(to: UInt8.self)
            var rgba = [UInt8](repeating: 255, count: w * h * 4)
            for y in 0..<h {
                for x in 0..<w {
                    let p = base + y * row + x * 4, o = (y * w + x) * 4
                    rgba[o] = p[2]; rgba[o + 1] = p[1]; rgba[o + 2] = p[0]
                }
            }
            CVPixelBufferUnlockBaseAddress(pb, .readOnly)
            out.append((CMSampleBufferGetPresentationTimeStamp(sample).seconds, rgba))
        }
        return out
    }

    /// The mean difference per colour channel between a GIF frame and the video frame it shows, to a tenth: how much
    /// the palette loses. The GIF must be the video's size.
    static func meanError(_ gif: [UInt8], _ video: [UInt8]) -> Double {
        var sum = 0
        for i in 0..<gif.count where i % 4 != 3 { sum += abs(Int(gif[i]) - Int(video[i])) }
        return (Double(sum) / Double(gif.count / 4 * 3) * 10).rounded() / 10
    }

    static func files() throws -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("cornermark-golden-gif-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        var rows: [JSON] = []
        for c in cases {
            let video = scratch.appendingPathComponent("\(c.name).mp4"), gif = scratch.appendingPathComponent("\(c.name).gif")
            try autoreleasepool { try writeVideo(c, to: video) }
            let options = GifOptions(fps: c.fps ?? GifOptions.standard.fps, maxPixel: c.maxPixel ?? GifOptions.standard.maxPixel)
            let report = try convert(video, to: gif, options: options)
            let s = structure(try Data(contentsOf: gif))
            let frames = decoded(gif)
            var rowsOut: [JSON] = []
            let source = c.pattern == "gradient" ? try videoFrames(video) : []
            for (n, f) in s.frames.enumerated() {
                var frame = f
                if c.pattern == "gradient", n < frames.count {
                    // Every gradient frame differs, so GIF frame n is slot n: the last video frame at or before n / fps.
                    let shown = source.last { $0.time <= Double(n) / Double(options.fps) + 1e-6 } ?? source[0]
                    frame["meanError"] = .double(meanError(frames[n].pixels, shown.pixels))
                }
                if c.pattern == "blocks", n < frames.count {
                    let d = frames[n]
                    let points = [(d.width / 4, d.height / 4), (3 * d.width / 4, d.height / 4), (3 * d.width / 4, 3 * d.height / 4), (d.width / 4, 3 * d.height / 4)]
                    frame["quadrants"] = .array(points.map { x, y in
                        let o = (y * d.width + x) * 4
                        return .string(label([Int(d.pixels[o]), Int(d.pixels[o + 1]), Int(d.pixels[o + 2])]))
                    })
                }
                rowsOut.append(.inline(.object(frame)))
            }
            rows.append(.object([
                "name": .string(c.name), "pattern": .string(c.pattern), "width": .int(c.width), "height": .int(c.height),
                "times600": .array(c.times.map { .int($0) }), "end600": .int(c.end),
                "options": .inline(["fps": .int(options.fps), "maxPixel": .int(options.maxPixel)]),
                "report": .inline(["width": .int(report.width), "height": .int(report.height), "frames": .int(report.frames), "duration": .double(report.duration)]),
                "globalPalette": .bool(s.globalPalette), "loops": s.loops.map { .int($0) } ?? .null,
                "frames": .array(rowsOut),
            ]))
        }
        out["conversions.json"] = JSON.array(rows).data
        return out
    }

    static let readme = """
    # GIF output

    What `GifConverter` (Swift) makes of synthetic videos. Each case in `conversions.json` names a pattern, a size, the
    frame times and the video's end in 1/600 s, and the options (`fps` already clamped to 1…50, `maxPixel`). The video
    is H.264 written by AVAssetWriter from these pictures (BGRA, top row first):

    - `blocks`: frame `i` is filled with colour `i % 6` of red (230,40,40), green (40,180,60), blue (40,80,220),
      yellow (240,200,40), purple (150,60,190), white (240,240,240), with a black (16,16,16) block of a quarter of the
      width and height in quadrant `q = i % 4` (0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left), starting an
      eighth of the width and height into that quadrant (integer division).
    - `gradient`: red `x*255/(w-1)`, green `y*255/(h-1)`, blue `(i*40) % 256`.

    Written: the converter's report (size, frames, duration = the sum of the delays), whether the file has a global
    palette, its loop count (NETSCAPE2.0; 0 is forever), and per frame the graphic control extension (`delay` in
    hundredths, `disposal`, `transparent`), the image descriptor (`rect` x, y, w, h, `localPalette`, `paletteSize`,
    `interlaced`), and for `blocks` the nearest pattern colour at the centre of each quadrant (top-left, top-right,
    bottom-right, bottom-left) of the frame ImageIO composes. For `gradient`, `meanError` is the mean difference per
    colour channel (to a tenth) between GIF frame n and the video frame it shows (the last one at or before n / fps, as
    AVAssetReader decodes it): what the palette loses. The H.264 file and the GIF bytes are not stored: neither is the
    same on every machine. The palette size depends on the colours H.264 leaves, so a port should match it only in kind
    (a local table of at most 256 entries per frame).

    """
}
