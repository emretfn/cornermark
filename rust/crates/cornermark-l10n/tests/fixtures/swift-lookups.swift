import Foundation

// Dumps lookups from the Swift L10n runtime as the oracle for the Rust port (spec #64, F3):
// swift-lookups.json. Not part of the Swift package. From the repository root:
//   swiftc -O -module-name Gen -o /tmp/gen Sources/CornermarkL10n/*.swift Sources/CornermarkL10n/Catalogs/*.swift \
//     rust/crates/cornermark-l10n/tests/fixtures/swift-lookups.swift
//   /tmp/gen . rust/crates/cornermark-l10n/tests/fixtures/swift-lookups.json
let root = URL(fileURLWithPath: CommandLine.arguments[1])
let en = try! JSONSerialization.jsonObject(with: Data(contentsOf: root.appendingPathComponent("Localization/en.json"))) as! [String: Any]
let keys = en.keys.sorted()
let ph = try! NSRegularExpression(pattern: #"\{([A-Za-z][A-Za-z0-9_]*)\}"#)
func names(_ s: String) -> [String] {
    Array(Set(ph.matches(in: s, range: NSRange(location: 0, length: (s as NSString).length)).map { (s as NSString).substring(with: $0.range(at: 1)) })).sorted()
}
let counts = [0, 1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 14, 19, 20, 21, 22, 25, 100, 101, 102, 103, 111, 1000, 1200, 12345, 1000000, 2000000, -1, -3]
let ints = [0, 7, -42, 999, 1000, 1200, 12345, 123456, 1234567, 1000000]
let doubles = [0.0, 0.5, 2.0, 3.14159, 1234.5, 1234567.891, -0.25, 99.999]
let notSupported = Locale(identifier: "kl")
var out: [String: Any] = ["counts": counts, "ints": ints, "doubles": doubles]
var cats: [String: [String]] = [:], req: [String: [String]] = [:]
var text: [String: [String: String]] = [:], plural: [String: [String: [String]]] = [:]
var nums: [String: [String: [String]]] = [:]
for lang in Language.allCases {
    cats[lang.rawValue] = counts.map { lang.pluralCategory(for: $0).rawValue }
    req[lang.rawValue] = lang.requiredPluralCategories.map(\.rawValue).sorted()
    L10n.setLanguage(lang, current: notSupported)
    var t: [String: String] = [:], p: [String: [String]] = [:]
    for k in keys {
        var args: [String: Any] = [:]
        for n in names(k) where n != "count" { args[n] = "<\(n)>" }
        if let forms = en[k] as? [String: String] {
            p[k] = counts.map { trPlural(one: forms["one"]!, other: k, count: $0, args) }
        } else if !args.isEmpty || k.contains("##") {
            t[k] = tr(k, args)
        }
    }
    text[lang.rawValue] = t; plural[lang.rawValue] = p
    nums[lang.rawValue] = ["ints": ints.map { tr("{value}", ["value": $0]) }, "doubles": doubles.map { tr("{value}", ["value": $0]) }]
}
L10n.setPseudoLanguage(.ar) { "‹\($0)›" }
var pseudo: [String: String] = [:]
for k in keys {
    var args: [String: Any] = [:]
    for n in names(k) where n != "count" { args[n] = "<\(n)>" }
    if let forms = en[k] as? [String: String] {
        for c in [1, 3] { pseudo["\(k) #\(c)"] = trPlural(one: forms["one"]!, other: k, count: c, args) }
    } else { pseudo[k] = tr(k, args) }
}
L10n.setLanguage(.en)
out["plural_categories"] = cats; out["required_categories"] = req; out["text"] = text; out["plural"] = plural; out["numbers"] = nums; out["pseudo_ar"] = pseudo
var data = try! JSONSerialization.data(withJSONObject: out, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
data.append(0x0A)
FileManager.default.createFile(atPath: CommandLine.arguments[2], contents: data)
