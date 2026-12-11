import CoreGraphics
import CornermarkCore
import Foundation

/// Rendered annotation PNGs: one document per mark kind and style, plus backgrounds, crop, rotation and scale.
/// Each case writes `<name>.document.json` (the app's Codable Document), its input pictures under `inputs/`, and
/// `<name>.png`, the output of `Renderer.render`.
enum RenderFixtures {
    static let red = RGBA(0.9, 0.1, 0.1)

    static func id(_ n: Int) -> UUID { UUID(uuidString: String(format: "00000000-0000-0000-0000-%012d", n))! }

    static func mark(_ n: Int, _ kind: AnnotationKind, color: RGBA = red, width: Double = 4) -> Annotation {
        Annotation(id: id(n), kind: kind, stroke: Stroke(color: color, width: width))
    }

    struct Case {
        var name: String
        var base: String
        var configure: (inout Document) -> Void = { _ in }
    }

    static let inputs: [String: CGImage] = [
        "detail": Images.detail(),
        "gray-100": Images.solid(100, 100, RGBA(0.5, 0.5, 0.5)),
        "red-60": Images.solid(60, 60, RGBA(1, 0, 0)),
        "wallpaper": Images.image(width: 10, height: 10) { ctx in
            ctx.setFillColor(RGBA(0, 0, 1).cgColor); ctx.fill(CGRect(x: 0, y: 0, width: 10, height: 10))
            ctx.setFillColor(RGBA(1, 1, 0).cgColor); ctx.fill(CGRect(x: 0, y: 0, width: 5, height: 5))
        },
        "sticker": Images.image(width: 40, height: 30) { ctx in
            ctx.setFillColor(RGBA(0.1, 0.7, 0.3).cgColor); ctx.fillEllipse(in: CGRect(x: 0, y: 0, width: 40, height: 30))
        },
    ]

    static func cases() -> [Case] {
        var out: [Case] = [Case(name: "base-detail", base: "detail")]
        func single(_ name: String, _ annotations: Annotation...) {
            out.append(Case(name: "annotation-" + name, base: "detail") { $0.annotations = annotations })
        }
        for style in ArrowStyle.allCases {
            single("arrow-\(style.rawValue)", mark(1, .arrow(from: CGPoint(x: 20, y: 150), to: CGPoint(x: 200, y: 40), control: style == .curved ? CGPoint(x: 60, y: 30) : nil, style: style), width: 6))
        }
        single("arrow-tiny", mark(1, .arrow(from: CGPoint(x: 50, y: 50), to: CGPoint(x: 53, y: 52), control: nil, style: .classic)))
        single("line", mark(1, .line(from: CGPoint(x: 10, y: 10), to: CGPoint(x: 250, y: 160)), width: 3))
        single("rect", mark(1, .rect(CGRect(x: 40, y: 40, width: 120, height: 80), filled: false, cornerRadius: 0)))
        single("rect-rounded", mark(1, .rect(CGRect(x: 40, y: 40, width: 120, height: 80), filled: false, cornerRadius: 24)))
        single("rect-filled", mark(1, .rect(CGRect(x: 40, y: 40, width: 120, height: 80), filled: true, cornerRadius: 8), color: RGBA(0.2, 0.4, 0.9, 0.6)))
        single("ellipse", mark(1, .ellipse(CGRect(x: 40, y: 40, width: 120, height: 80), filled: false)))
        single("ellipse-filled", mark(1, .ellipse(CGRect(x: 40, y: 40, width: 120, height: 80), filled: true)))
        for style in TextStylePreset.allCases {
            single("text-\(style.rawValue)", mark(1, .text(origin: CGPoint(x: 20, y: 20), string: "Cornermark 42 é ğ", fontSize: 22, style: style), color: RGBA(0.1, 0.3, 0.9)))
        }
        single("text-multiline", mark(1, .text(origin: CGPoint(x: 10, y: 10), string: "First line\nSecond, longer line", fontSize: 16, style: .plain)))
        single("text-arabic", mark(1, .text(origin: CGPoint(x: 20, y: 40), string: "لقطة الشاشة", fontSize: 24, style: .plain)))
        single("counter", mark(1, .counter(center: CGPoint(x: 130, y: 85), number: 3, radius: 20)),
               mark(2, .counter(center: CGPoint(x: 60, y: 60), number: 12, radius: 14), color: RGBA(0.1, 0.5, 0.2)))
        single("pencil", mark(1, .pencil(points: (0..<9).map { CGPoint(x: 20 + Double($0) * 28, y: $0 % 2 == 0 ? 40 : 120) })))
        single("highlighter", mark(1, .highlighter(points: [CGPoint(x: 20, y: 80), CGPoint(x: 240, y: 80)]), color: RGBA(1, 1, 0, 1), width: 28))
        single("blur-smooth", mark(1, .blur(CGRect(x: 10, y: 10, width: 110, height: 60), mode: .smooth)))
        single("blur-secure", mark(1, .blur(CGRect(x: 10, y: 10, width: 110, height: 60), mode: .secure)))
        single("pixelate", mark(1, .pixelate(CGRect(x: 8, y: 60, width: 120, height: 60), blockSize: 10, seed: 42)))
        single("pixelate-edge", mark(1, .pixelate(CGRect(x: 200, y: 130, width: 100, height: 100), blockSize: 7, seed: 7)))
        single("spotlight", mark(1, .spotlight(CGRect(x: 60, y: 40, width: 100, height: 70))))
        single("image", mark(1, .image(CGRect(x: 100, y: 60, width: 80, height: 60), asset: "sticker")))
        single("stacked", mark(1, .blur(CGRect(x: 0, y: 0, width: 130, height: 60), mode: .smooth)),
               mark(2, .rect(CGRect(x: 30, y: 30, width: 150, height: 90), filled: false, cornerRadius: 6)),
               mark(3, .arrow(from: CGPoint(x: 240, y: 160), to: CGPoint(x: 150, y: 90), control: nil, style: .tapered), color: RGBA(0.1, 0.6, 0.2), width: 8),
               mark(4, .counter(center: CGPoint(x: 180, y: 120), number: 1, radius: 16)))

        func bg(_ name: String, base: String = "gray-100", _ set: @escaping (inout BackgroundStyle) -> Void) {
            out.append(Case(name: "background-" + name, base: base) { doc in var s = BackgroundStyle(); set(&s); doc.background = s })
        }
        bg("default") { _ in }
        bg("solid-shadow") { $0.fill = .solid(RGBA(1, 1, 1)); $0.padding = 64; $0.shadow = true; $0.cornerRadius = 20 }
        bg("solid-no-shadow") { $0.fill = .solid(RGBA(1, 1, 1)); $0.padding = 64; $0.shadow = false; $0.cornerRadius = 20 }
        bg("none-rounded", base: "red-60") { $0.fill = .none; $0.padding = 0; $0.shadow = false; $0.cornerRadius = 20 }
        bg("gradient") { $0.fill = .gradient(RGBA(0.9, 0.2, 0.4), RGBA(0.2, 0.3, 0.9), angleDegrees: 135); $0.padding = 40 }
        bg("image", base: "red-60") { $0.fill = .image(asset: "wallpaper"); $0.padding = 30 }
        for index in 0..<20 { bg("builtin-\(index)", base: "detail") { $0.fill = .builtin(index: index); $0.padding = 32 } }
        for alignment in BackgroundAlignment.allCases {
            bg("aspect-16-9-\(alignment.rawValue)", base: "detail") { $0.fill = .solid(RGBA(0.95, 0.95, 0.9)); $0.aspectRatio = 16.0 / 9.0; $0.alignment = alignment; $0.padding = 20 }
        }
        bg("auto-balance", base: "detail") { $0.fill = .solid(RGBA(0.95, 0.95, 0.9)); $0.autoBalance = true; $0.aspectRatio = 1 }

        let marked: (inout Document) -> Void = { $0.annotations = [mark(1, .rect(CGRect(x: 20, y: 20, width: 100, height: 60), filled: false, cornerRadius: 0)),
                                                                    mark(2, .arrow(from: CGPoint(x: 240, y: 160), to: CGPoint(x: 130, y: 60), control: nil, style: .classic))] }
        out.append(Case(name: "crop", base: "detail") { marked(&$0); $0.crop = CGRect(x: 10, y: 10, width: 150, height: 100) })
        for turns in 1...3 {
            out.append(Case(name: "rotate-\(turns)", base: "detail") { marked(&$0); $0.geometry.quarterTurns = turns })
        }
        out.append(Case(name: "flip-h", base: "detail") { marked(&$0); $0.geometry.flipH = true })
        out.append(Case(name: "flip-v-crop-background", base: "detail") {
            marked(&$0); $0.geometry.flipV = true; $0.crop = CGRect(x: 30, y: 20, width: 200, height: 120); $0.background = BackgroundStyle()
        })
        out.append(Case(name: "output-scale-half", base: "detail") { marked(&$0); $0.outputScale = 0.5 })
        out.append(Case(name: "retina-point-scale", base: "detail") { marked(&$0); $0.pointScale = 2; $0.background = BackgroundStyle() })
        return out
    }

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        for (name, image) in inputs { out["inputs/\(name).png"] = Images.png(image) }
        for c in cases() {
            let store = AssetStore()
            for (name, image) in inputs { store.add(image: image, id: name) }
            let base = inputs[c.base]!
            var doc = Document(base: c.base, pixelSize: CGSize(width: base.width, height: base.height), pointScale: 1)
            c.configure(&doc)
            out[c.name + ".document.json"] = Images.encoded(doc)
            out[c.name + ".png"] = Images.png(Renderer.render(doc, assets: store))
        }
        return out
    }

    static let readme = """
    # Rendered documents

    For each case: `<name>.document.json` is the Swift `Document` as the app encodes it (CGRect is
    `[[x, y], [width, height]]`, geometry in source pixels, y down), and `<name>.png` is `Renderer.render`'s
    output. Asset ids in a document name files in `inputs/` (`inputs/<id>.png`).
    Text goes through Core Text with the Mac's system fonts, so text cases need a looser pixel tolerance than
    shapes; blur and pixelate are deterministic for a given seed.

    """
}
