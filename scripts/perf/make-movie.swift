// Writes a synthetic H.264 movie for the export benchmark: a moving sweep and blocks, nothing taken from the screen.
//   swiftc -O scripts/perf/make-movie.swift -o build/perf/make-movie && build/perf/make-movie <out.mov> [seconds] [width] [height] [fps]
import AVFoundation
import CoreVideo

let args = CommandLine.arguments
guard args.count >= 2 else { print("usage: make-movie <out.mov> [seconds] [width] [height] [fps]"); exit(64) }
let url = URL(fileURLWithPath: args[1])
let seconds = args.count > 2 ? Double(args[2])! : 60
let w = args.count > 3 ? Int(args[3])! : 2560
let h = args.count > 4 ? Int(args[4])! : 1440
let fps = args.count > 5 ? Int(args[5])! : 60

try? FileManager.default.removeItem(at: url)
let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
let input = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h])
input.expectsMediaDataInRealTime = false
let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
])
writer.add(input)
guard writer.startWriting() else { throw writer.error! }
writer.startSession(atSourceTime: .zero)
let frames = Int(seconds * Double(fps))
for i in 0..<frames {
    while !input.isReadyForMoreMediaData { usleep(1000) }
    var buffer: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &buffer)
    let pb = buffer!
    CVPixelBufferLockBaseAddress(pb, [])
    let base = CVPixelBufferGetBaseAddress(pb)!.assumingMemoryBound(to: UInt8.self)
    let row = CVPixelBufferGetBytesPerRow(pb)
    let shift = i * 4
    for y in 0..<h {
        let p = base + y * row
        for x in 0..<w {
            let o = x * 4
            p[o] = UInt8(truncatingIfNeeded: x + shift); p[o + 1] = UInt8(truncatingIfNeeded: y); p[o + 2] = UInt8(truncatingIfNeeded: (x ^ y) >> 2); p[o + 3] = 255
        }
    }
    let bx = (i * 7) % max(1, w - 200), by = (i * 3) % max(1, h - 200)
    for y in by..<(by + 200) { for x in bx..<(bx + 200) { let o = y * row + x * 4; base[o] = 255; base[o + 1] = 255; base[o + 2] = 255 } }
    CVPixelBufferUnlockBaseAddress(pb, [])
    adaptor.append(pb, withPresentationTime: CMTime(value: CMTimeValue(i), timescale: CMTimeScale(fps)))
}
input.markAsFinished()
let done = DispatchSemaphore(value: 0)
writer.finishWriting { done.signal() }
done.wait()
guard writer.status == .completed else { print("failed: \(String(describing: writer.error))"); exit(1) }
print("wrote \(url.path) frames=\(frames) size=\(w)x\(h) fps=\(fps)")
