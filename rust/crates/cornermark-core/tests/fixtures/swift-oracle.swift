// Swift oracle for cornermark-core's geometry that the Swift tests and the F1 fixtures leave uncovered: crop geometry
// (CornermarkEditor, no Swift tests), annotation bounds and hit tests over random shapes, grid placement and stroke
// smoothing. It drives the Swift sources themselves; nothing in the app changes. The generator must be the module's
// `main.swift`, so regenerate from the repo root with:
//
//   mkdir -p /tmp/oracle && cp rust/crates/cornermark-core/tests/fixtures/swift-oracle.swift /tmp/oracle/main.swift
//   swiftc -O -module-name Oracle -o /tmp/oracle/gen Sources/CornermarkCore/*.swift Sources/CornermarkEditor/CropGeometry.swift /tmp/oracle/main.swift
//   /tmp/oracle/gen > rust/crates/cornermark-core/tests/fixtures/swift-oracle.json

import CoreGraphics
import Foundation

var rng = SplitMix64(state: 0xC0FFEE)
func unit() -> Double { Double(rng.next() >> 11) / Double(1 << 53) }
func uniform(_ lo: Double, _ hi: Double) -> Double { lo + (hi - lo) * unit() }
func pick<T>(_ xs: [T]) -> T { xs[Int(rng.next() % UInt64(xs.count))] }
/// Coarse values so edge cases (exact hits, ties, snapping) come up often.
func coarse(_ lo: Double, _ hi: Double) -> Double { (uniform(lo, hi) * 2).rounded() / 2 }

func n(_ d: Double) -> String { d.isFinite ? "\(d)" : (d.isNaN ? "\"nan\"" : (d > 0 ? "\"inf\"" : "\"-inf\"")) }
func pt(_ p: CGPoint) -> String { "[\(n(p.x)),\(n(p.y))]" }
func rc(_ r: CGRect) -> String { r.isNull ? "null" : "[\(n(r.origin.x)),\(n(r.origin.y)),\(n(r.size.width)),\(n(r.size.height))]" }
func opt<T>(_ v: T?, _ f: (T) -> String) -> String { v.map(f) ?? "null" }

var out: [String] = []

// MARK: Crop geometry
var crops: [String] = []
for _ in 0..<400 {
    let bounds = CGRect(x: coarse(-50, 50), y: coarse(-50, 50), width: coarse(40, 800), height: coarse(40, 600))
    let w = coarse(8, bounds.width), h = coarse(8, bounds.height)
    let r = CGRect(x: bounds.minX + coarse(0, bounds.width - w), y: bounds.minY + coarse(0, bounds.height - h), width: w, height: h)
    let x = pick([-1, 0, 1]), y = pick([-1, 0, 1])
    let to = CGPoint(x: coarse(bounds.minX - 100, bounds.maxX + 100), y: coarse(bounds.minY - 100, bounds.maxY + 100))
    let ratio: CGFloat? = pick([nil, 1, 16.0 / 9.0, 4.0 / 3.0, 0.5, 3])
    let snap = pick([0.0, 4.0, 8.0])
    let delta = CGPoint(x: coarse(-300, 300), y: coarse(-300, 300))
    let conformRatio = pick([0.0, 1, 16.0 / 9.0, 0.25])
    let resized = (x == 0 && y == 0) ? nil : CropGeometry.resized(r, x: x, y: y, to: to, ratio: ratio, in: bounds, snap: snap)
    crops.append("{\"bounds\":\(rc(bounds)),\"rect\":\(rc(r)),\"x\":\(x),\"y\":\(y),\"to\":\(pt(to)),\"ratio\":\(opt(ratio) { n($0) }),\"snap\":\(n(snap)),"
        + "\"resized\":\(opt(resized, rc)),\"delta\":\(pt(delta)),\"moved\":\(rc(CropGeometry.moved(r, by: delta, in: bounds, snap: snap))),"
        + "\"conformRatio\":\(n(conformRatio)),\"conformed\":\(rc(CropGeometry.conformed(r, to: conformRatio)))}")
}
out.append("\"crop\":[\n" + crops.joined(separator: ",\n") + "]")

// MARK: Annotation bounds and hit tests (every kind but text, whose size comes from Core Text)
func randomPoint() -> CGPoint { CGPoint(x: coarse(0, 200), y: coarse(0, 200)) }
func randomRect() -> CGRect { CGRect(x: coarse(0, 150), y: coarse(0, 150), width: coarse(-60, 120), height: coarse(-60, 120)) }
var shapes: [String] = []
for i in 0..<600 {
    let kind: AnnotationKind
    var encoded: String
    switch i % 11 {
    case 0, 1, 2:
        let from = randomPoint()
        let to = pick([randomPoint(), from + CGPoint(x: coarse(-4, 4), y: coarse(-4, 4))])
        let control: CGPoint? = pick([nil, randomPoint(), to])
        let style = pick(ArrowStyle.allCases)
        kind = .arrow(from: from, to: to, control: control, style: style)
        encoded = "{\"arrow\":{\"from\":\(pt(from)),\"to\":\(pt(to)),\"control\":\(opt(control, pt)),\"style\":\"\(style.rawValue)\"}}"
    case 3:
        let a = randomPoint(), b = pick([randomPoint(), a])
        kind = .line(from: a, to: b)
        encoded = "{\"line\":{\"from\":\(pt(a)),\"to\":\(pt(b))}}"
    case 4:
        let r = randomRect(), filled = pick([true, false])
        kind = .rect(r, filled: filled, cornerRadius: 4)
        encoded = "{\"rect\":{\"rect\":\(rc(r)),\"filled\":\(filled)}}"
    case 5:
        let r = randomRect(), filled = pick([true, false])
        kind = .ellipse(r, filled: filled)
        encoded = "{\"ellipse\":{\"rect\":\(rc(r)),\"filled\":\(filled)}}"
    case 6:
        let c = randomPoint(), radius = coarse(0, 30)
        kind = .counter(center: c, number: 1, radius: radius)
        encoded = "{\"counter\":{\"center\":\(pt(c)),\"radius\":\(n(radius))}}"
    case 7, 8:
        let pts = (0..<Int(rng.next() % 6)).map { _ in randomPoint() }
        kind = i % 11 == 7 ? .pencil(points: pts) : .highlighter(points: pts)
        encoded = "{\"\(i % 11 == 7 ? "pencil" : "highlighter")\":{\"points\":[\(pts.map(pt).joined(separator: ","))]}}"
    case 9:
        let r = randomRect()
        kind = .spotlight(r)
        encoded = "{\"spotlight\":{\"rect\":\(rc(r))}}"
    default:
        let r = randomRect()
        kind = .blur(r, mode: .smooth)
        encoded = "{\"blur\":{\"rect\":\(rc(r))}}"
    }
    let width = pick([0.5, 1, 2, 4, 6.5, 12])
    let a = Annotation(kind: kind, stroke: Stroke(color: RGBA(1, 0, 0), width: width))
    let b = a.bounds
    var hits: [String] = []
    for _ in 0..<16 {
        let p = CGPoint(x: coarse(b.minX - 10, b.maxX + 10), y: coarse(b.minY - 10, b.maxY + 10))
        let tolerance = pick([0.0, 1, 2.5, 4])
        hits.append("[\(pt(p)),\(n(tolerance)),\(a.hitTest(p, tolerance: tolerance))]")
    }
    shapes.append("{\"kind\":\(encoded),\"width\":\(n(width)),\"bounds\":\(rc(b)),\"hits\":[\(hits.joined(separator: ","))]}")
}
out.append("\"annotations\":[\n" + shapes.joined(separator: ",\n") + "]")

// MARK: Grid placement
var grid: [String] = []
for _ in 0..<60 {
    let size = CGSize(width: coarse(1, 400), height: coarse(1, 300)), area = CGSize(width: coarse(100, 2000), height: coarse(100, 1200))
    let margin = coarse(0, 40)
    let point = CGPoint(x: coarse(0, area.width), y: coarse(0, area.height))
    let placed = GridPosition.allCases.map { rc($0.place(size, in: area, margin: margin)) }
    grid.append("{\"size\":[\(n(size.width)),\(n(size.height))],\"area\":[\(n(area.width)),\(n(area.height))],\"margin\":\(n(margin)),"
        + "\"placed\":[\(placed.joined(separator: ","))],\"point\":\(pt(point)),\"corner\":\"\(GridPosition.corner(nearest: point, area: area).rawValue)\"}")
}
out.append("\"grid\":[\n" + grid.joined(separator: ",\n") + "]")

// MARK: Smoothing
var strokes: [String] = []
for _ in 0..<40 {
    let pts = (0..<Int(rng.next() % 8)).map { _ in CGPoint(x: coarse(0, 20), y: coarse(0, 20)) }
    var elements: [String] = []
    Smoothing.path(through: pts).applyWithBlock { e in
        let p = e.pointee.points
        switch e.pointee.type {
        case .moveToPoint: elements.append("[\"move\",\(pt(p[0]))]")
        case .addLineToPoint: elements.append("[\"line\",\(pt(p[0]))]")
        case .addCurveToPoint: elements.append("[\"curve\",\(pt(p[0])),\(pt(p[1])),\(pt(p[2]))]")
        default: elements.append("[\"other\"]")
        }
    }
    strokes.append("{\"points\":[\(pts.map(pt).joined(separator: ","))],\"path\":[\(elements.joined(separator: ","))]}")
}
out.append("\"smoothing\":[\n" + strokes.joined(separator: ",\n") + "]")

print("{\n" + out.joined(separator: ",\n") + "\n}")
