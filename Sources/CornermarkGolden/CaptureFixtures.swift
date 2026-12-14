import CoreGraphics
import CornermarkCapture
import CornermarkCore
import Foundation

/// Area captures composed from synthetic display pictures by `AreaCompositor`, the step that turns what
/// displays show into one capture image. No screen is read.
enum CaptureFixtures {
    struct Display { var id: CGDirectDisplayID; var frame: CGRect; var scale: Double; var seed: UInt64 }

    static let displays = [
        Display(id: 1, frame: CGRect(x: 0, y: 0, width: 600, height: 400), scale: 1, seed: 1),
        Display(id: 2, frame: CGRect(x: 600, y: 0, width: 400, height: 300), scale: 2, seed: 2),
        Display(id: 3, frame: CGRect(x: -300, y: 400, width: 300, height: 200), scale: 1.5, seed: 3),
    ]

    /// A display's picture: a gradient keyed to the display, a grid every 50 points, and noise blocks, so any
    /// misplaced or resampled piece shows.
    static func picture(_ d: Display) -> CGImage {
        let w = Int(d.frame.width * d.scale), h = Int(d.frame.height * d.scale)
        let noise = Images.randomRows(width: 16, height: 16, seed: d.seed)
        return Images.image(width: w, height: h) { ctx in
            let hue = Double(d.id) / 4
            let grad = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  colors: [RGBA(hue, 0.3, 1 - hue).cgColor, RGBA(1 - hue, 0.8, hue).cgColor] as CFArray, locations: [0, 1])!
            ctx.drawLinearGradient(grad, start: .zero, end: CGPoint(x: w, y: h), options: [])
            ctx.setFillColor(RGBA(0, 0, 0, 0.6).cgColor)
            for x in stride(from: 0.0, to: d.frame.width, by: 50) { ctx.fill(CGRect(x: x * d.scale, y: 0, width: 1, height: Double(h))) }
            for y in stride(from: 0.0, to: d.frame.height, by: 50) { ctx.fill(CGRect(x: 0, y: y * d.scale, width: Double(w), height: 1)) }
            ctx.interpolationQuality = .none
            for i in 0..<4 { ctx.draw(noise, in: CGRect(x: Double(20 + i * 70) * d.scale, y: 30 * d.scale, width: 32 * d.scale, height: 32 * d.scale)) }
        }
    }

    static let areas: [(String, CGRect)] = [
        ("inside-one-display", CGRect(x: 100, y: 100, width: 200, height: 150)),
        ("inside-retina-display", CGRect(x: 650, y: 50, width: 120.5, height: 80.25)),
        ("across-displays", CGRect(x: 500, y: 100, width: 200, height: 100)),
        ("across-three-displays", CGRect(x: -100, y: 250, width: 800, height: 250)),
        ("into-the-gap", CGRect(x: 550, y: 250, width: 200, height: 120)),
        ("fractional-edges", CGRect(x: 599.5, y: 10.25, width: 50.5, height: 33.3)),
        ("whole-display", CGRect(x: 600, y: 0, width: 400, height: 300)),
        ("off-every-display", CGRect(x: 2000, y: 2000, width: 50, height: 50)),
    ]

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        var snapshots: [DisplaySnapshot] = []
        var displayRows: [JSON] = []
        for d in displays {
            let image = picture(d)
            snapshots.append(DisplaySnapshot(displayID: d.id, frame: d.frame, scale: d.scale, image: image))
            out["inputs/display-\(d.id).png"] = Images.png(image)
            displayRows.append(["id": .int(Int(d.id)), "frame": Reflect.rect(d.frame), "scale": .double(d.scale), "image": .string("inputs/display-\(d.id).png")])
        }
        var rows: [JSON] = []
        for (name, rect) in areas {
            let result = AreaCompositor.composite(rect: rect, displays: snapshots)
            if let result { out[name + ".png"] = Images.png(result.image) }
            rows.append(["name": .string(name), "rect": Reflect.rect(rect),
                         "pointScale": result.map { .double($0.pointScale) } ?? .null,
                         "image": result == nil ? .null : .string(name + ".png")])
        }
        out["displays.json"] = JSON.array(displayRows).data
        out["areas.json"] = JSON.array(rows).data
        let source = FixtureScreenSource(displays: snapshots, windows: windows)
        var windowRows: [JSON] = []
        for window in windows {
            for shadow in [false, true] {
                let name = "window-\(window.id)" + (shadow ? "-shadow" : "")
                out[name + ".png"] = Images.png(windowImage(source, window, includeShadow: shadow))
                windowRows.append(["id": .int(Int(window.id)), "appName": .string(window.appName), "frame": Reflect.rect(window.frame),
                                   "includeShadow": .bool(shadow), "image": .string(name + ".png")])
            }
        }
        out["windows.json"] = JSON.array(windowRows).data
        return out
    }

    /// Windows `FixtureScreenSource` cuts from the displays: one on the 1x display, one on the 2x display.
    static let windows = [
        WindowSnapshot(id: 11, title: "Notes", appName: "Notes", frame: CGRect(x: 40, y: 60, width: 260, height: 200)),
        WindowSnapshot(id: 12, title: "Terminal", appName: "Terminal", frame: CGRect(x: 650, y: 50, width: 120, height: 80)),
    ]

    /// `FixtureScreenSource.image(of:options:)`, waited for.
    static func windowImage(_ source: FixtureScreenSource, _ window: WindowSnapshot, includeShadow: Bool) -> CGImage {
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var image: CGImage?
        Task.detached {
            image = try? await source.image(of: window, options: WindowCaptureOptions(includeShadow: includeShadow))
            done.signal()
        }
        done.wait()
        return image!
    }

    static let readme = """
    # Area captures from synthetic displays

    `displays.json` lists the displays: frame in global points (bottom-left origin), scale, and the picture in
    `inputs/` (top row first, `frame.size * scale` pixels). `areas.json` lists each selection rect, the
    composite's `pointScale` and its PNG (`null` when the rect lies on no display). This is
    `AreaCompositor.composite(rect:displays:)`; real capture is not exercised.

    `windows.json` lists window captures of `FixtureScreenSource.image(of:options:)` over the same displays: the
    window's frame cut from the display under its centre, and with `includeShadow` that cut drawn with the fixture's
    drop shadow (24 pt margin, 0.55 black, 18 pt blur, 10 pt down, all times the display's scale).

    """
}
