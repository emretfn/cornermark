import CoreGraphics
import Foundation

/// A JSON value written the same way on every run: keys sorted, two-space indent, numbers in Swift's shortest round-trip form.
public indirect enum JSON: Equatable {
    case null
    case bool(Bool)
    case int(Int)
    case double(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])
    /// Written on one line, for long lists of samples that are easier to diff a row at a time.
    case inline(JSON)

    public var data: Data { Data((render(indent: 0) + "\n").utf8) }

    private func render(indent: Int, inline: Bool = false) -> String {
        let pad = String(repeating: "  ", count: indent + 1)
        let close = String(repeating: "  ", count: indent)
        switch self {
        case .null: return "null"
        case .bool(let b): return b ? "true" : "false"
        case .int(let i): return String(i)
        case .double(let d):
            // JSON has no NaN or infinity, so those are written as strings the reader can recognize.
            guard d.isFinite else { return d.isNaN ? "\"nan\"" : (d > 0 ? "\"inf\"" : "\"-inf\"") }
            return d == d.rounded() && abs(d) < 1e15 ? String(Int64(d)) + ".0" : "\(d)"
        case .string(let s): return Self.quote(s)
        case .inline(let v): return v.render(indent: 0, inline: true)
        case .array(let a):
            if a.isEmpty { return "[]" }
            if inline || a.allSatisfy(\.isScalar) { return "[" + a.map { $0.render(indent: 0, inline: inline) }.joined(separator: ", ") + "]" }
            return "[\n" + a.map { pad + $0.render(indent: indent + 1) }.joined(separator: ",\n") + "\n" + close + "]"
        case .object(let o):
            if o.isEmpty { return "{}" }
            if inline { return "{" + o.keys.sorted().map { Self.quote($0) + ": " + o[$0]!.render(indent: 0, inline: true) }.joined(separator: ", ") + "}" }
            return "{\n" + o.keys.sorted().map { pad + Self.quote($0) + ": " + o[$0]!.render(indent: indent + 1) }.joined(separator: ",\n") + "\n" + close + "}"
        }
    }

    private var isScalar: Bool {
        switch self { case .array, .object, .inline: return false; default: return true }
    }

    private static func quote(_ s: String) -> String {
        var out = "\""
        for u in s.unicodeScalars {
            switch u {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            case _ where u.value < 0x20: out += String(format: "\\u%04x", u.value)
            default: out.unicodeScalars.append(u)
            }
        }
        return out + "\""
    }
}

extension JSON: ExpressibleByStringLiteral, ExpressibleByIntegerLiteral, ExpressibleByFloatLiteral, ExpressibleByBooleanLiteral,
    ExpressibleByArrayLiteral, ExpressibleByDictionaryLiteral {
    public init(stringLiteral value: String) { self = .string(value) }
    public init(integerLiteral value: Int) { self = .int(value) }
    public init(floatLiteral value: Double) { self = .double(value) }
    public init(booleanLiteral value: Bool) { self = .bool(value) }
    public init(arrayLiteral elements: JSON...) { self = .array(elements) }
    public init(dictionaryLiteral elements: (String, JSON)...) { self = .object(Dictionary(uniqueKeysWithValues: elements)) }
}

/// Turns any Swift value into JSON by reflection, so the Swift types need no Codable conformance to be recorded.
/// Enums become `{"case": name, ...payload}`: a labelled payload keeps its labels, a single unlabelled one is `value`.
public enum Reflect {
    public static func json(_ value: Any) -> JSON {
        switch value {
        case let v as JSON: return v
        case let v as Bool: return .bool(v)
        case let v as Int: return .int(v)
        case let v as Int32: return .int(Int(v))
        case let v as Int64: return .int(Int(v))
        case let v as UInt8: return .int(Int(v))
        case let v as UInt32: return .int(Int(v))
        case let v as UInt64: return .int(Int(v))
        case let v as Double: return .double(v)
        case let v as Float: return .double(Double(v))
        case let v as CGFloat: return .double(Double(v))
        case let v as String: return .string(v)
        case let v as Substring: return .string(String(v))
        case let v as URL: return .string(v.isFileURL ? v.path : v.absoluteString)
        case let v as UUID: return .string(v.uuidString)
        case let v as CGPoint: return ["x": .double(v.x), "y": .double(v.y)]
        case let v as CGSize: return ["width": .double(v.width), "height": .double(v.height)]
        case let v as CGRect: return rect(v)
        default: break
        }
        let mirror = Mirror(reflecting: value)
        switch mirror.displayStyle {
        case .optional:
            return mirror.children.first.map { json($0.value) } ?? .null
        case .collection:
            return .array(mirror.children.map { json($0.value) })
        case .set:
            // A set has no order, so its members are sorted by how they are written.
            let members = mirror.children.map { json($0.value) }
            return .array(members.sorted { String(decoding: $0.data, as: UTF8.self) < String(decoding: $1.data, as: UTF8.self) })
        case .dictionary:
            var out: [String: JSON] = [:]
            for pair in mirror.children {
                let kv = Array(Mirror(reflecting: pair.value).children)
                out[keyString(kv[0].value)] = json(kv[1].value)
            }
            return .object(out)
        case .enum:
            guard let payload = mirror.children.first else { return ["case": .string(String(describing: value))] }
            var out: [String: JSON] = ["case": .string(payload.label ?? "?")]
            let inner = Mirror(reflecting: payload.value)
            if inner.displayStyle == .tuple {
                for (i, child) in inner.children.enumerated() {
                    let label = child.label.flatMap { $0.hasPrefix(".") ? nil : $0 } ?? "value\(i)"
                    out[label] = json(child.value)
                }
            } else {
                out["value"] = json(payload.value)
            }
            return .object(out)
        case .tuple, .struct, .class:
            var out: [String: JSON] = [:]
            for (i, child) in mirror.children.enumerated() {
                out[child.label.map { $0.hasPrefix("_") ? String($0.dropFirst()) : $0 } ?? "value\(i)"] = json(child.value)
            }
            return .object(out)
        default:
            return .string(String(describing: value))
        }
    }

    public static func rect(_ r: CGRect) -> JSON {
        ["x": .double(r.origin.x), "y": .double(r.origin.y), "width": .double(r.size.width), "height": .double(r.size.height)]
    }

    private static func keyString(_ key: Any) -> String {
        if case .string(let s) = json(key) { return s }
        return String(decoding: json(key).data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
