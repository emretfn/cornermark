import AppKit
import CornermarkL10n
@testable import CornermarkShell

/// A pinned screenshot's geometry as the Swift app computes it (`Pin.swift`): where a pin opens, how zoom, nudging and
/// an edge drag resize or move it, how opacity clamps, and what the menu bar panel and the pin's menu call things.
/// The pin windows are made but never ordered on screen.
enum PinFixtures {
    /// Visible frames (AppKit points, y up): a laptop below its menu bar and above its Dock, and a second display to the
    /// right and lower with an odd size, so centering rounds.
    static let screens: [CGRect] = [CGRect(x: 0, y: 70, width: 1440, height: 805), CGRect(x: 1440, y: -200, width: 1921, height: 1055)]
    /// Picture sizes in pixels with their capture scale: ordinary, Retina, odd, wider and taller than the screen, tiny,
    /// a sliver.
    static let pictures: [(CGSize, Double)] = [
        (CGSize(width: 400, height: 300), 1), (CGSize(width: 800, height: 600), 2), (CGSize(width: 333, height: 101), 1),
        (CGSize(width: 4000, height: 3000), 1), (CGSize(width: 5000, height: 800), 2), (CGSize(width: 900, height: 2600), 1),
        (CGSize(width: 20, height: 10), 1), (CGSize(width: 3, height: 900), 1), (CGSize(width: 801, height: 601), 2),
    ]
    static let zooms: [CGFloat] = [2, 1.25, 0.8, 100, 0.0001, 1.5, 0.5, 1.1, 0.9, 3, 0, -1, .infinity]
    /// Arrow keys (AppKit key codes) with and without Shift, then one other key.
    static let keys: [(UInt16, Bool)] = [(124, false), (123, false), (126, false), (125, false), (124, true), (126, true), (123, true),
                                         (125, true), (125, true), (0, false)]
    static let resizes: [CGSize] = [CGSize(width: 600, height: 100), CGSize(width: 400, height: 600), CGSize(width: 5, height: 5),
                                    CGSize(width: 401, height: 300), CGSize(width: 400, height: 301), CGSize(width: 1000, height: 1000),
                                    CGSize(width: 333, height: 290), CGSize(width: 47, height: 200)]
    static let opacities: [CGFloat] = [0.5, 0, 2, 0.25, 0.1, 0.09, 1, -3, 0.75]

    static func files() -> [String: Data] {
        MainActor.assumeIsolated {
            [
                "open.json": open().data,
                "pin.json": behaviour().data,
                "texts.json": texts().data,
                "README.md": Data(readme.utf8),
            ]
        }
    }

    @MainActor
    static func open() -> JSON {
        var cases: [JSON] = []
        for screen in screens {
            for (size, scale) in pictures {
                let pin = PinController(image: flat(size), pointScale: scale, in: screen)
                cases.append(["screen": Reflect.rect(screen), "picture": Reflect.json(size), "pointScale": .double(scale),
                              "frame": Reflect.rect(pin.window.frame)])
                pin.window.close()
            }
        }
        return ["minWidth": .double(Double(PinController.minWidth)), "cases": .array(cases)]
    }

    /// One 400 × 300 pin on the first screen: zooms in turn, then Actual Size, nudges, edge drags from its opening
    /// size, and opacities.
    @MainActor
    static func behaviour() -> JSON {
        let pin = PinController(image: flat(CGSize(width: 400, height: 300)), pointScale: 1, in: screens[0])
        let window = pin.window
        let opening = window.frame
        var zooms: [JSON] = []
        for factor in zooms0() {
            pin.zoom(by: factor)
            zooms.append(["factor": factor.isFinite ? .double(Double(factor)) : .string("infinity"), "frame": Reflect.rect(window.frame)])
        }
        pin.resetSize()
        let reset = window.frame
        var nudges: [JSON] = []
        for (code, shift) in keys {
            let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: shift ? .shift : [], timestamp: 0, windowNumber: 0,
                                         context: nil, characters: code == 0 ? "a" : "", charactersIgnoringModifiers: code == 0 ? "a" : "",
                                         isARepeat: false, keyCode: code)!
            let handled = pin.handleKey(event)
            nudges.append(["keyCode": .int(Int(code)), "shift": .bool(shift), "handled": .bool(handled), "origin": Reflect.json(window.frame.origin)])
        }
        var resizes: [JSON] = []
        for proposed in Self.resizes {
            resizes.append(["proposed": Reflect.json(proposed), "size": Reflect.json(pin.windowWillResize(window, to: proposed))])
        }
        var opacities: [JSON] = []
        for value in Self.opacities {
            pin.opacity = value
            opacities.append(["set": .double(Double(value)), "alpha": .double(Double(window.alphaValue))])
        }
        window.close()
        return ["picture": Reflect.json(CGSize(width: 400, height: 300)), "screen": Reflect.rect(screens[0]), "opening": Reflect.rect(opening),
                "zooms": .array(zooms), "actualSize": Reflect.rect(reset), "nudges": .array(nudges), "resizes": .array(resizes),
                "opacities": .array(opacities)]
    }

    private static func zooms0() -> [CGFloat] { zooms }

    /// The panel's rows for three pins of different sizes, the window title, and the pin's menu with its submenus.
    @MainActor
    static func texts() -> JSON {
        let pins = [CGSize(width: 400, height: 300), CGSize(width: 1280, height: 800), CGSize(width: 12345, height: 7)].map {
            PinController(image: flat($0), pointScale: 1, in: screens[0])
        }
        let titles: [JSON] = pins.enumerated().map { i, p in
            .string(tr("Pin {number} \u{2013} {size}", ["number": i + 1, "size": p.sizeText]))
        }
        pins[0].opacity = 0.5
        let menu = pins[0].makeMenu()
        func items(_ m: NSMenu) -> JSON {
            .array(m.items.map { item in
                var o: [String: JSON] = ["title": .string(item.title), "separator": .bool(item.isSeparatorItem), "checked": .bool(item.state == .on)]
                if let sub = item.submenu { o["submenu"] = items(sub) }
                return .object(o)
            })
        }
        // The opacity items in every language, the Mac set to US English (each language's own locale for numbers).
        var percents: [String: JSON] = [:]
        for language in Language.allCases {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            let submenu = pins[0].makeMenu().items[1].submenu!
            percents[language.rawValue] = .array(submenu.items.map { .string($0.title) })
        }
        L10n.setLanguage(.en)
        let result: JSON = ["windowTitle": .string(pins[0].window.title), "panelTitles": .array(titles), "menuAtHalfOpacity": items(menu),
                            "opacityTitles": .object(percents)]
        pins.forEach { $0.window.close() }
        return result
    }

    private static func flat(_ size: CGSize) -> CGImage {
        let ctx = CGContext(data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(srgbRed: 0.3, green: 0.6, blue: 0.9, alpha: 1))
        ctx.fill(CGRect(origin: .zero, size: size))
        return ctx.makeImage()!
    }

    static let readme = """
    # Pins

    A pinned screenshot (`Pin.swift`, `PinController`). Rects are AppKit points, y up. No window is shown.

    - `open.json`: `minWidth`, and for two visible frames (`screen`) and several pictures (pixels and capture scale),
      the frame the pin opens at: the picture's point size, scaled to fit 80% of the screen, centered.
    - `pin.json`: one 400 × 300 pin on the first screen. `zooms`: the frame after each `zoom(by:)` in turn (about the
      center, between `minWidth` and 4× the opening width); `actualSize`: after `resetSize()`; `nudges`: the origin
      after each key (arrows move 1 pt, with Shift 10 pt; other keys are not handled); `resizes`: the size
      `windowWillResize` turns each proposed size into (aspect kept); `opacities`: the alpha after each set (0.1–1).
    - `texts.json`: the window title, the menu bar panel's row title for three pins, and the pin's right-click menu at
      50% opacity (titles, separators, checked state, submenus); `opacityTitles`: the opacity items in every language
      (language tag → titles), with the Mac set to US English so each language formats with its own locale.

    """
}
