import CoreGraphics
import Foundation
@testable import CornermarkCore

/// The camera bubble as the Swift app lays it out and draws it into a recording (`CameraBubble.swift`): where every shape, size
/// and cell lands, how full-screen spans grow and shrink it, and `CameraBubblePainter` over a screen picture at the scale a
/// recording draws it (the recorder's `CameraCompositor`). The camera picture is a fixed image, never a real camera.
enum CameraFixtures {
    /// Recorded areas in points: landscape, portrait and odd, so rounding shows.
    static let areas: [CGSize] = [CGSize(width: 1280, height: 720), CGSize(width: 720, height: 1280), CGSize(width: 333, height: 201)]
    static let spans = [CameraSpan(from: 1, to: 3), CameraSpan(from: 3.2, to: 3.25)]
    static let times: [Double] = [0, 0.99, 1, 1.05, 1.15, 1.3, 2, 3, 3.1, 3.2, 3.22, 3.25, 3.3, 3.6, 10]

    /// One drawing: a recorded area of `area` points written as a `width` × `height` frame.
    struct Case {
        var name: String
        var area: CGSize
        var width: Int
        var height: Int
        var bubble: CameraBubble
        var t: Double
    }

    static let cases: [Case] = [
        Case(name: "circle-medium-bottom-left-mirrored", area: CGSize(width: 1280, height: 720), width: 640, height: 360, bubble: CameraBubble(), t: 0),
        Case(name: "square-large-top-right", area: CGSize(width: 1280, height: 720), width: 640, height: 360,
             bubble: CameraBubble(shape: .square, size: .large, position: .topRight, isMirrored: false), t: 0),
        Case(name: "rectangle-small-center", area: CGSize(width: 640, height: 360), width: 640, height: 360,
             bubble: CameraBubble(shape: .rectangle, size: .small, position: .center), t: 0),
        Case(name: "rectangle-medium-bottom-right-portrait", area: CGSize(width: 360, height: 640), width: 360, height: 640,
             bubble: CameraBubble(shape: .rectangle, size: .medium, position: .bottomRight, isMirrored: false), t: 0),
        Case(name: "circle-growing", area: CGSize(width: 1280, height: 720), width: 640, height: 360,
             bubble: CameraBubble(fullScreen: [CameraSpan(from: 1, to: 3)]), t: 1.15),
        Case(name: "circle-full-screen", area: CGSize(width: 1280, height: 720), width: 640, height: 360,
             bubble: CameraBubble(fullScreen: [CameraSpan(from: 1, to: 3)]), t: 2),
        Case(name: "circle-shrinking", area: CGSize(width: 1280, height: 720), width: 640, height: 360,
             bubble: CameraBubble(fullScreen: [CameraSpan(from: 1, to: 3)]), t: 3.2),
    ]

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8), "layout.json": layout().data]
        out["frames/inputs/camera.png"] = Images.png(VideoFixtures.camera)
        var rows: [JSON] = []
        var screens: Set<String> = []
        for c in cases {
            let screen = VideoFixtures.sourcePicture(c.width, c.height)
            let screenFile = "frames/inputs/screen-\(c.width)x\(c.height).png"
            if screens.insert(screenFile).inserted { out[screenFile] = Images.png(screen) }
            let file = "frames/\(c.name).png"
            out[file] = Images.png(draw(c, over: screen))
            rows.append(.object(["name": .string(c.name), "area": Reflect.json(c.area), "width": .int(c.width), "height": .int(c.height),
                                 "bubble": bubble(c.bubble), "t": .double(c.t), "image": .string(file), "screen": .string(screenFile),
                                 "camera": .string("frames/inputs/camera.png")]))
        }
        out["frames.json"] = JSON.array(rows).data
        return out
    }

    static func bubble(_ b: CameraBubble) -> JSON {
        ["isVisible": .bool(b.isVisible), "shape": .string(b.shape.rawValue), "size": .string(b.size.rawValue), "position": .string(b.position.rawValue),
         "isMirrored": .bool(b.isMirrored), "fullScreen": .array(b.fullScreen.map { ["from": .double($0.from), "to": .double($0.to)] })]
    }

    static func frame(_ f: CameraFrame?) -> JSON {
        guard let f else { return .null }
        return ["rect": Reflect.rect(f.rect), "cornerRadius": .double(f.cornerRadius), "isMirrored": .bool(f.isMirrored), "fill": .double(f.fill)]
    }

    static func layout() -> JSON {
        var rests: [JSON] = []
        for area in areas {
            for shape in CameraBubble.Shape.allCases {
                for size in CameraBubble.Size.allCases {
                    for position in GridPosition.allCases {
                        let b = CameraBubble(shape: shape, size: size, position: position)
                        let rect = CameraLayout.bubbleRect(b, area: area)
                        rests.append(.inline(["area": Reflect.json(area), "shape": .string(shape.rawValue), "size": .string(size.rawValue),
                                              "position": .string(position.rawValue), "rect": Reflect.rect(rect),
                                              "cornerRadius": .double(CameraLayout.cornerRadius(shape, rect: rect))]))
                    }
                }
            }
        }
        let moving = CameraBubble(shape: .square, size: .small, position: .topRight, isMirrored: false, fullScreen: spans)
        let timeline: [JSON] = times.map { t in
            ["t": .double(t), "amount": .double(CameraLayout.fullScreenAmount(spans, at: t)),
             "frame": frame(CameraLayout.frame(moving, area: areas[0], at: t))]
        }
        let fills: [JSON] = [(CGSize(width: 1280, height: 720), CGRect(x: 10, y: 20, width: 200, height: 200)),
                             (CGSize(width: 640, height: 480), CGRect(x: 0, y: 0, width: 300, height: 100)),
                             (CGSize(width: 360, height: 640), CGRect(x: 5.5, y: 7.25, width: 133, height: 177)),
                             (CGSize(width: 0, height: 10), CGRect(x: 1, y: 2, width: 3, height: 4))].map { image, rect in
            ["image": Reflect.json(image), "rect": Reflect.rect(rect), "fill": Reflect.rect(CameraBubblePainter.aspectFill(image, in: rect))]
        }
        return ["transition": .double(CameraLayout.transition), "rectangleAspect": .double(CameraLayout.rectangleAspect),
                "margins": .array(areas.map { ["area": Reflect.json($0), "margin": .double(CameraLayout.margin(area: $0))] }),
                "rests": .array(rests), "spans": .array(spans.map { ["from": .double($0.from), "to": .double($0.to)] }),
                "moving": bubble(moving), "timeline": .array(timeline), "hidden": frame(CameraLayout.frame(CameraBubble(isVisible: false), area: areas[0], at: 0)),
                "aspectFill": .array(fills)]
    }

    /// The recorder's `CameraCompositor.picture`: the screen picture, then the camera in points of the area scaled to the frame.
    static func draw(_ c: Case, over screen: CGImage) -> CGImage {
        let ctx = Bitmap.makeContext(width: c.width, height: c.height, yDown: false)!
        ctx.draw(screen, in: CGRect(x: 0, y: 0, width: c.width, height: c.height))
        ctx.translateBy(x: 0, y: CGFloat(c.height))
        ctx.scaleBy(x: CGFloat(c.width) / c.area.width, y: -CGFloat(c.height) / c.area.height)
        CameraBubblePainter.draw(VideoFixtures.camera, CameraLayout.frame(c.bubble, area: c.area, at: c.t)!, in: ctx)
        return ctx.makeImage()!
    }

    static let readme = """
    # Camera bubble fixtures

    - `layout.json`: `CameraLayout` for fixed inputs. `margins` per area; `rests` is `bubbleRect` and `cornerRadius` for
      every area × shape × size × grid cell (points, top-left origin, y down); `timeline` is `fullScreenAmount(spans, at: t)`
      and `frame(moving, area: 1280 × 720, at: t)` at each `t`; `hidden` is the frame of a hidden bubble (null);
      `aspectFill` is `CameraBubblePainter.aspectFill(image, in: rect)`.
    - `frames.json` and `frames/*.png`: `CameraBubblePainter.draw` as the recorder's `CameraCompositor` calls it: the
      screen picture `frames/inputs/screen-<w>x<h>.png` (the video fixtures' synthetic source), then the camera picture
      `frames/inputs/camera.png` (320 × 240, a black block in its top-left corner, so mirroring shows) in the bubble's
      frame at `t`, with the context scaled from the recorded `area` (points) to the `width` × `height` frame.
      Shadows and the scaled camera picture come from CoreGraphics' high-quality filter and blur, so compare with a
      tolerance.

    """
}
