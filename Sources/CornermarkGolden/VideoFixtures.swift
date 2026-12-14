import Accelerate
import CoreGraphics
import CornermarkCore
import CornermarkVideoEditor
import Foundation

/// The video editor's answers: per-frame state tracks (zoom follow, cursor smoothing, overlays, clip mapping),
/// export plans, and composited output frames drawn over synthetic source and camera pictures.
enum VideoFixtures {
    static func id(_ n: Int) -> UUID { UUID(uuidString: String(format: "00000000-0000-0000-0001-%012d", n))! }

    /// A hand-like path: two slow sines plus a quick jump and a rest, sampled at 120 Hz.
    static func wander(_ duration: Double, w: Double, h: Double) -> [PointerSample] {
        stride(from: 0.0, through: duration, by: 1.0 / 120).map { t in
            let rest = t > duration * 0.6 && t < duration * 0.7
            let tt = rest ? duration * 0.6 : t
            let jump = t > duration * 0.3 ? w * 0.15 : 0
            return PointerSample(t: t, x: w / 2 + w * 0.3 * sin(tt * 0.9) + jump, y: h / 2 + h * 0.25 * sin(tt * 1.3 + 1))
        }
    }

    static func source(pixels: (Int, Int), points: (Double, Double), fps: Int = 60, duration: Double) -> RecordingProject.Source {
        .init(pixelWidth: pixels.0, pixelHeight: pixels.1, pointWidth: points.0, pointHeight: points.1, fps: fps, duration: duration)
    }

    static let keys = [KeyEvent(t: 1.2, label: "⌘C", isCommand: true), KeyEvent(t: 1.5, label: "H", isCommand: false),
                       KeyEvent(t: 1.6, label: "i", isCommand: false), KeyEvent(t: 4.2, label: "⇧⌘Z", isCommand: true)]
    static let clicks = [ClickEvent(t: 0.8, x: 300, y: 200), ClickEvent(t: 2.4, x: 500, y: 260), ClickEvent(t: 2.5, x: 502, y: 262)]

    static func projects() -> [(String, RecordingProject)] {
        var out: [(String, RecordingProject)] = []
        out.append(("zoom-follow", RecordingProject(source: source(pixels: (2000, 2000), points: (1000, 1000), duration: 10),
                                                    events: .init(pointer: wander(10, w: 1000, h: 1000)),
                                                    edits: .init(zooms: [Zoom(id: id(1), start: 1, end: 7, scale: 2)]))))
        out.append(("zoom-manual-and-adjacent", RecordingProject(
            source: source(pixels: (1920, 1080), points: (1920, 1080), fps: 30, duration: 8),
            events: .init(pointer: wander(8, w: 1920, h: 1080)),
            edits: .init(zooms: [Zoom(id: id(2), start: 0.5, end: 2, scale: 2, mode: .manual, center: ZoomPoint(x: 0.25, y: 0.25)),
                                 Zoom(id: id(3), start: 2, end: 4, scale: 1.5, mode: .followCursor),
                                 Zoom(id: id(4), start: 6, end: 6.3, scale: 3, mode: .manual, center: ZoomPoint(x: 0.95, y: 0.05))],
                         zoomAnimation: ZoomAnimation(duration: 0.4, deadZone: 0.3, driftRate: 4)))))
        for motion in CursorMotion.allCases {
            out.append(("cursor-\(motion.rawValue)", RecordingProject(
                source: source(pixels: (1600, 900), points: (800, 450), duration: 6),
                events: .init(pointer: [PointerSample(t: 0, x: 400, y: 200)] + wander(6, w: 800, h: 450).dropFirst(), clicks: clicks, keys: keys),
                edits: .init(cursor: CursorSettings(isVisible: true, scale: 1.5, style: .white, motion: motion,
                                                    hidesWhenIdle: true, hidesWhenTyping: true, pressesOnClick: true)))))
        }
        out.append(("cursor-step", RecordingProject(
            source: source(pixels: (1600, 900), points: (800, 450), duration: 6),
            events: .init(pointer: [PointerSample(t: 1, x: 0, y: 0), PointerSample(t: 1.01, x: 100, y: 0), PointerSample(t: 5, x: 100, y: 0)]),
            edits: .init(cursor: CursorSettings(motion: .smooth)))))
        out.append(("clips-trimmed", RecordingProject(
            source: source(pixels: (1280, 720), points: (640, 360), duration: 9),
            events: .init(pointer: wander(9, w: 640, h: 360), clicks: clicks),
            edits: .init(clips: [Clip(start: 0.5, end: 2), Clip(start: 3, end: 4.5), Clip(start: 6, end: 8)],
                         zooms: [Zoom(id: id(5), start: 1, end: 3.5, scale: 2)]))))
        var overlays = RecordingProject(
            source: source(pixels: (1280, 720), points: (640, 360), fps: 30, duration: 6),
            events: .init(pointer: wander(6, w: 640, h: 360), clicks: clicks, keys: keys),
            edits: .init(clicks: ClickHighlight(isVisible: true, color: .orange, style: .filled, size: .large),
                         keystrokes: KeystrokeDisplay(isVisible: true, keys: .all, position: .topRight, size: .large, theme: .light),
                         background: VideoBackground(fill: .solid(color: RGBA(0.2, 0.3, 0.4)), padding: 40, shadow: 30, cornerRadius: 16, aspect: .ratio(width: 16, height: 9)),
                         camera: CameraBubble(isVisible: true, shape: .rectangle, size: .large, position: .topLeft, isMirrored: false,
                                              fullScreen: [CameraSpan(from: 3, to: 4.5)])))
        overlays.source.camera = RecordingProjectFile.cameraName
        out.append(("overlays", overlays))
        var full = RecordingProject(
            source: source(pixels: (640, 360), points: (320, 180), duration: 3),
            events: .init(pointer: wander(3, w: 320, h: 180), clicks: clicks.map { ClickEvent(t: $0.t, x: $0.x / 2, y: $0.y / 2) }, keys: keys),
            edits: .init(clicks: ClickHighlight(isVisible: true), keystrokes: KeystrokeDisplay(isVisible: true, keys: .all),
                         zooms: [Zoom(id: id(6), start: 0.2, end: 2.5, scale: 2, mode: .followCursor)],
                         background: VideoBackground(fill: .gradient(index: 2), padding: 24, shadow: 40, cornerRadius: 10),
                         camera: CameraBubble(isVisible: true),
                         motionBlur: MotionBlur(scope: .zoomsAndCursor, shutterAngle: 360)))
        full.source.camera = RecordingProjectFile.cameraName
        out.append(("full-features", full))
        out.append(("plan-1280x720", RecordingProject(source: source(pixels: (1280, 720), points: (640, 360), duration: 2))))
        out.append(("plan-9x16-background", RecordingProject(source: source(pixels: (2880, 1800), points: (1440, 900), duration: 61.5),
                                                             edits: .init(background: VideoBackground(fill: .gradient(index: 0), aspect: .ratio(width: 9, height: 16))))))
        out.append(("plan-odd-points", RecordingProject(source: source(pixels: (0, 0), points: (1001.5, 667.25), fps: 24, duration: 0.01))))
        return out
    }

    static func track(_ project: RecordingProject, hz: Double) -> JSON {
        let duration = project.outputDuration
        let count = Int((duration * hz).rounded(.down))
        let samples: [JSON] = (0...count).map { i in
            let t = Double(i) / hz
            return .inline(["t": .double(t), "state": Reflect.json(frameState(project, outputTime: t))])
        }
        return ["outputDuration": .double(duration), "hz": .double(hz), "samples": .array(samples)]
    }

    static let settings: [(String, ExportSettings)] = {
        var out: [(String, ExportSettings)] = []
        for (rname, r) in [("original", ExportResolution.original), ("1080", .shortSide(1080)), ("720", .shortSide(720)), ("480", .shortSide(480))] {
            for q in ExportQuality.allCases { out.append(("\(rname)-\(q.title.lowercased())", ExportSettings(resolution: r, quality: q))) }
        }
        return out
    }()

    /// Flat colours and hard edges, which show any misplaced pixel and keep the PNG small.
    static func sourcePicture(_ w: Int, _ h: Int) -> CGImage {
        Images.image(width: w, height: h) { ctx in
            ctx.setFillColor(RGBA(0.93, 0.94, 0.97).cgColor); ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
            let blocks: [(RGBA, CGRect)] = [
                (RGBA(0.2, 0.45, 0.85), CGRect(x: 0.05, y: 0.08, width: 0.3, height: 0.12)),
                (RGBA(0.95, 0.75, 0.2), CGRect(x: 0.6, y: 0.1, width: 0.32, height: 0.35)),
                (RGBA(0.3, 0.7, 0.4), CGRect(x: 0.1, y: 0.6, width: 0.25, height: 0.3)),
            ]
            for (color, r) in blocks {
                ctx.setFillColor(color.cgColor)
                ctx.fill(CGRect(x: r.minX * Double(w), y: r.minY * Double(h), width: r.width * Double(w), height: r.height * Double(h)))
            }
            ctx.setFillColor(RGBA(0.1, 0.1, 0.2).cgColor)
            for x in stride(from: 0, to: w, by: 40) { ctx.fill(CGRect(x: x, y: 0, width: 2, height: h)) }
            for y in stride(from: 0, to: h, by: 40) { ctx.fill(CGRect(x: 0, y: y, width: w, height: 2)) }
            ctx.setFillColor(RGBA(0.9, 0.3, 0.2).cgColor)
            ctx.fillEllipse(in: CGRect(x: w / 3, y: h / 3, width: w / 4, height: h / 4))
        }
    }

    static let camera = Images.image(width: 320, height: 240) { ctx in
        ctx.setFillColor(RGBA(0.2, 0.6, 0.3).cgColor); ctx.fill(CGRect(x: 0, y: 0, width: 320, height: 240))
        ctx.setFillColor(RGBA(1, 0.85, 0.7).cgColor); ctx.fillEllipse(in: CGRect(x: 100, y: 50, width: 120, height: 150))
        ctx.setFillColor(RGBA(0.1, 0.1, 0.1).cgColor); ctx.fill(CGRect(x: 0, y: 0, width: 60, height: 20))
    }

    static let frameTimes: [String: [Double]] = [
        "full-features": [0, 0.3, 1.0, 1.5, 2.6, 2.9],
        "overlays": [0.5, 0.85, 1.6, 2.45, 3.2, 3.75, 5],
        "clips-trimmed": [0, 1.2, 3.1],
        "cursor-smooth": [1.0, 2.5],
    ]

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        let all = projects()
        var planRows: [JSON] = []
        var frameRows: [JSON] = []
        out["frames/inputs/camera.png"] = Images.png(camera)
        for (name, project) in all {
            out["projects/\(name).project.json"] = Images.encoded(project)
            if !name.hasPrefix("plan-") { out["tracks/\(name).json"] = track(project, hz: 30).data }
            for (sname, s) in settings {
                for bytes in [nil, Int64(5_000_000)] as [Int64?] {
                    let plan = ExportPlan(project: project, settings: s, sourceBytes: bytes)
                    planRows.append(.inline([
                        "project": .string(name), "settings": .string(sname), "sourceBytes": bytes.map { .int(Int($0)) } ?? .null,
                        "width": .int(plan.width), "height": .int(plan.height), "fps": .int(plan.fps), "frameCount": .int(plan.frameCount),
                        "bitRate": .int(plan.bitRate), "estimatedBytes": .int(Int(plan.estimatedBytes)), "duration": .double(plan.duration),
                    ]))
                }
            }
            guard let times = frameTimes[name] else { continue }
            // Frames are drawn at a 360-pixel short side, as an export at that size would be, to keep the PNGs small.
            let plan = ExportPlan(project: project, settings: ExportSettings(resolution: .shortSide(360)))
            let renderer = ExportFrameRenderer(plan: plan, project: project, folder: nil)
            let picture = sourcePicture(project.source.pixelWidth, project.source.pixelHeight)
            out["frames/inputs/\(name)-source.png"] = Images.png(picture)
            let cam = project.source.camera == nil ? nil : camera
            for t in times {
                let stamp = String(format: "%.3f", t)
                let sharp = renderer.image(frameState(project, outputTime: t), source: picture, camera: cam)!
                let file = "frames/\(name)-t\(stamp).png"
                out[file] = Images.png(sharp)
                var row: [String: JSON] = ["project": .string(name), "t": .double(t), "image": .string(file),
                                           "width": .int(sharp.width), "height": .int(sharp.height), "source": .string("frames/inputs/\(name)-source.png"),
                                           "camera": cam == nil ? .null : .string("frames/inputs/camera.png")]
                let samples = frameSamples(project, outputTime: t, fps: plan.fps, pixelsAcross: renderer.frameRect.width)
                row["blurSamples"] = .int(samples.count)
                if samples.count > 1 {
                    // The GPU averages zoom-only blurs, which is not bit-exact; the separate drawings are averaged here instead.
                    let blurred = average(samples.map { renderer.image($0, source: picture, camera: cam)! })
                    let blurFile = "frames/\(name)-t\(stamp)-blurred.png"
                    out[blurFile] = Images.png(blurred)
                    row["blurred"] = .string(blurFile)
                }
                frameRows.append(.object(row))
            }
        }
        out["export-plans.json"] = JSON.array(planRows).data
        out["frames.json"] = JSON.array(frameRows).data
        return out
    }

    /// The plain average of equally sized drawings, rounded per byte, which the export's accumulator matches within 1.
    static func average(_ images: [CGImage]) -> CGImage {
        let w = images[0].width, h = images[0].height, n = w * h * 4
        var sum = [Float](repeating: 0, count: n)
        var bytes = [UInt8](repeating: 0, count: n)
        var floats = [Float](repeating: 0, count: n)
        for image in images {
            bytes.withUnsafeMutableBytes { raw in
                let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            }
            vDSP_vfltu8(bytes, 1, &floats, 1, vDSP_Length(n))
            vDSP_vadd(sum, 1, floats, 1, &sum, 1, vDSP_Length(n))
        }
        var scale = 1 / Float(images.count)
        vDSP_vsmul(sum, 1, &scale, &sum, 1, vDSP_Length(n))
        vDSP_vfixru8(sum, 1, &bytes, 1, vDSP_Length(n))
        return bytes.withUnsafeMutableBytes { raw in
            CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!.makeImage()!
        }
    }

    static let readme = """
    # Video editor fixtures

    - `projects/<name>.project.json`: the `RecordingProject` as the app encodes it.
    - `tracks/<name>.json`: `frameState(project, outputTime: t)` sampled at `hz` from 0 to `outputDuration`. Each
      state has `sourceTime`, `cursor` (points, top-left origin; null when hidden), `crop` (the zoom, 0...1 of the
      source), `camera` and `input` (click rings and keystroke badge). These are the zoom-follow and
      cursor-smoothing tracks.
    - `export-plans.json`: `ExportPlan(project:settings:sourceBytes:)` for every project, resolution
      (original, short side 1080/720/480) and quality, with and without a 5 MB source size.
    - `frames.json` and `frames/*.png`: `ExportFrameRenderer.image` over the synthetic source picture
      `frames/inputs/<project>-source.png` (and `frames/inputs/camera.png` when the project has a camera), at the
      export size for a 360-pixel short side (`ExportResolution.shortSide(360)`). When `frameSamples` gives more
      than one state (`blurSamples`), `-blurred.png` is the motion-blurred frame: the rounded per-byte average of
      those drawings. The app's GPU accumulator matches it within 1 per channel on
      CPU-averaged frames and only to PSNR > 40 dB on zoom-only frames, so compare blurred frames with a tolerance.

    """
}
