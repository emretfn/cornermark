import AppKit
import CornermarkCore
@testable import CornermarkShell

/// The Quick Access card's geometry as the Swift app computes it: where cards stack in each corner, the card size for
/// each setting, which actions a card offers, and where the card lays out its buttons. Nothing here is drawn or shown.
enum QuickAccessFixtures {
    /// Visible frames (AppKit points, y up): a laptop below its menu bar and above its Dock, and a second display to the
    /// right and lower, so a frame's origin is never zero.
    static let bounds: [CGRect] = [CGRect(x: 0, y: 70, width: 1440, height: 805), CGRect(x: 1440, y: -200, width: 1920, height: 1055)]
    static let corners: [ScreenCorner] = [.bottomRight, .bottomLeft, .topRight, .topLeft]
    static let sizes: [OverlaySize] = [.small, .medium, .large]
    /// Card widths around the button metric steps (190 and 260 points), and the three settings.
    static let widths: [CGFloat] = [120, 160, 189, 190, 220, 259, 260, 300, 420]
    /// Picture sizes in pixels: ordinary, wide and short (the button row moves down), tall and narrow, tiny.
    static let pictures: [CGSize] = [CGSize(width: 640, height: 400), CGSize(width: 1600, height: 120), CGSize(width: 200, height: 900),
                                     CGSize(width: 3, height: 2)]
    /// Thumbnail inputs: smaller than the limit, exactly at it, landscape and portrait above it, and one that rounds.
    static let thumbnails: [CGSize] = [CGSize(width: 300, height: 200), CGSize(width: 640, height: 640), CGSize(width: 2880, height: 1800),
                                       CGSize(width: 1000, height: 3000), CGSize(width: 1001, height: 333), CGSize(width: 5000, height: 1)]

    static func files() -> [String: Data] {
        [
            "layout.json": layout().data,
            "actions.json": actions().data,
            "cards.json": MainActor.assumeIsolated { cards() }.data,
            "thumbnails.json": thumbnailSizes().data,
            "README.md": Data(readme.utf8),
        ]
    }

    static func layout() -> JSON {
        var cases: [JSON] = []
        for b in bounds {
            for corner in corners {
                for size in sizes {
                    let card = QuickAccessLayout.cardSize(width: size.cardWidth)
                    let frames = QuickAccessLayout.frames(count: 6, cardSize: card, corner: corner, in: b)
                    cases.append([
                        "bounds": Reflect.rect(b), "corner": .string(corner.rawValue), "size": .string(size.rawValue),
                        "cardWidth": .double(Double(size.cardWidth)), "cardSize": Reflect.json(card),
                        "frames": .array(frames.map(Reflect.rect)), "fits": .array(frames.map { .bool(b.contains($0)) }),
                    ])
                }
            }
        }
        return ["margin": .double(Double(QuickAccessLayout.margin)), "spacing": .double(Double(QuickAccessLayout.spacing)), "cases": .array(cases)]
    }

    static func actions() -> JSON {
        func names(_ a: [CardAction]) -> JSON { .array(a.map { .string(String(describing: $0)) }) }
        return [
            "picture": names(CardAction.offered(for: nil)),
            "video": names(CardAction.offered(for: .video)),
            "project": names(CardAction.offered(for: .project)),
            "gif": names(CardAction.offered(for: .gif)),
            "export": names(CardAction.offered(for: .video, export: true)),
            "corners": names(CardAction.allCases.filter { CardAction.corners.contains($0) }),
            "symbols": .object(Dictionary(uniqueKeysWithValues: CardAction.allCases.map { (String(describing: $0), JSON.string($0.symbol)) })),
        ]
    }

    /// The card view laid out at each width for each picture, left to right and right to left.
    @MainActor
    static func cards() -> JSON {
        var cases: [JSON] = []
        for width in widths {
            let size = QuickAccessLayout.cardSize(width: width)
            let m = CardButtonMetrics.forCard(width: width)
            for picture in pictures {
                let image = flat(picture)
                let record = CaptureRecord(id: UUID(uuidString: "00000000-0000-0000-0000-000000000001")!, createdAt: Date(timeIntervalSince1970: 0),
                                           kind: .area, pixelSize: picture, directoryName: "fixture")
                let card = QuickAccessCard(record: record, image: image, thumbnail: Thumbnailer.make(image, maxPixel: 640), remaining: 8)
                for rtl in [false, true] {
                    let view = QuickAccessCardView(card: card, size: size)
                    view.userInterfaceLayoutDirection = rtl ? .rightToLeft : .leftToRight
                    view.layout()
                    var buttons: [String: JSON] = [:]
                    for (action, button) in view.buttons {
                        buttons[String(describing: action)] = ["frame": Reflect.rect(button.frame), "glyph": button.glyphSize.map { .double(Double($0)) } ?? .null]
                    }
                    cases.append([
                        "width": .double(Double(width)), "cardSize": Reflect.json(size), "picture": Reflect.json(picture), "rightToLeft": .bool(rtl),
                        "metrics": ["corner": .double(Double(m.corner)), "cornerGlyph": .double(Double(m.cornerGlyph)),
                                    "action": .double(Double(m.action)), "actionGlyph": .double(Double(m.actionGlyph))],
                        "buttons": .object(buttons),
                    ])
                }
            }
        }
        return .array(cases)
    }

    static func thumbnailSizes() -> JSON {
        .array(thumbnails.map { s in
            let t = Thumbnailer.make(flat(s), maxPixel: 640)
            return ["input": Reflect.json(s), "maxPixel": 640, "output": ["width": .int(t.width), "height": .int(t.height)]]
        })
    }

    private static func flat(_ size: CGSize) -> CGImage {
        let ctx = CGContext(data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(srgbRed: 0.2, green: 0.5, blue: 0.7, alpha: 1))
        ctx.fill(CGRect(origin: .zero, size: size))
        return ctx.makeImage()!
    }

    static let readme = """
    # Quick Access

    The card's geometry (`QuickAccess.swift`, `QuickAccessViews.swift`). Rects are AppKit points.

    - `layout.json`: `QuickAccessLayout` — `margin`, `spacing`, and for two visible frames (`bounds`, y up), every
      corner and card size: the card size and the frames of six stacked cards (index 0 in the corner), with whether
      each fits inside the bounds (a card that does not fit is not shown).
    - `actions.json`: `CardAction.offered` for a picture, each recording format and an unsaved export, in row order;
      the corner actions; each action's symbol name.
    - `cards.json`: `QuickAccessCardView.layout()` for a picture card at each width, for pictures of several shapes,
      left to right and right to left: the button metrics and each button's frame (flipped view: y down from the
      card's top-left) and glyph size.
    - `thumbnails.json`: the pixel size `Thumbnailer.make` returns for each input size with a 640 pixel limit.

    """
}
