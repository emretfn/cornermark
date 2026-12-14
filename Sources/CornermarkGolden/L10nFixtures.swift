import Foundation
@testable import CornermarkL10n

/// The localization runtime's answers: plural categories, and `tr` / `trPlural` output in every language with the Mac
/// set to US English, so each language uses its own default locale for numbers.
enum L10nFixtures {
    static let counts = Array(0...30) + [100, 101, 102, 103, 111, 1_000, 1_001, 1_000_000]
    static let pluralCounts = [0, 1, 2, 3, 5, 11, 21, 22, 100, 101, 1_000, 1_234_567]

    /// English `one` and `other` forms, as the app passes them to `trPlural`.
    static let plurals: [(one: String, other: String, args: [String: Any])] = [
        ("{active} active, {count} not working. See the Shortcuts pane.", "{active} active, {count} not working. See the Shortcuts pane.", ["active": 4]),
        ("{count} annotation", "{count} annotations", [:]),
        ("{count} capture", "{count} captures", [:]),
        ("{count} day", "{count} days", [:]),
        ("{count} recording", "{count} recordings", [:]),
        ("{count} second", "{count} seconds", [:]),
        ("{count} shortcut active", "{count} shortcuts active", [:]),
        ("After {count} second", "After {count} seconds", [:]),
        ("Copied {count} character", "Copied {count} characters", [:]),
    ]

    /// Plain lookups: context keys, placeholders filled with strings, integers and fractions, and a key no catalog has.
    static let texts: [(key: String, args: [String: Any])] = [
        ("General", [:]),
        ("Capture##button", [:]), ("Capture##item kind", [:]), ("Capture##settings pane", [:]), ("Delete##key name", [:]),
        ("Medium##quality", [:]),
        ("{action} (on)", ["action": "Copy"]),
        ("{action}, {shortcut}", ["action": "Copy", "shortcut": "⌘C"]),
        ("{angle} degrees", ["angle": 45]),
        ("{angle} degrees", ["angle": 12.5]),
        ("{angle} degrees", ["angle": 1234.567]),
        ("Not a key in any catalog {n}", ["n": 1234]),
    ]

    static func files() -> [String: Data] {
        var categories: [String: JSON] = [:]
        var lookups: [String: JSON] = [:]
        defer { L10n.setLanguage(.en) }
        for language in Language.allCases {
            categories[language.rawValue] = .object(Dictionary(uniqueKeysWithValues: counts.map { (String($0), JSON.string(language.pluralCategory(for: $0).rawValue)) }))
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            var rows: [JSON] = [["locale": .string(L10n.locale.identifier)]]
            for (key, args) in texts {
                let english = L10n.englishText(key)
                let context = key.contains(L10n.contextSeparator) ? String(key[key.range(of: L10n.contextSeparator)!.upperBound...]) : nil
                let out = context.map { tr(english, context: $0, args) } ?? tr(key, args)
                rows.append(["key": .string(key), "args": Reflect.json(args), "output": .string(out)])
            }
            for (one, other, args) in plurals {
                for n in pluralCounts {
                    rows.append(["key": .string(other), "one": .string(one), "count": .int(n), "args": Reflect.json(args),
                                 "output": .string(trPlural(one: one, other: other, count: n, args))])
                }
            }
            lookups[language.rawValue] = .array(rows)
        }
        return [
            "plural-categories.json": JSON.object(categories).data,
            "lookups.json": JSON.object(lookups).data,
            "README.md": Data(readme.utf8),
        ]
    }

    static let readme = """
    # Plural and translation lookups

    - `plural-categories.json`: language tag → count → CLDR plural category, from `Language.pluralCategory(for:)`.
    - `lookups.json`: language tag → rows. The first row names the locale used for numbers (the Mac is set to
      `en_US`, so every other language uses its default locale; Arabic writes Arabic-Indic digits). Each other row
      is a `tr(key, args)` call (keys with `##` are `tr(english, context:)`), or a `trPlural(one:other:count:args)`
      call when it has `count`. `output` is the string the Swift app shows.
    Catalogs are the `Localization/<code>.json` files themselves; these fixtures pin the runtime around them.

    """
}
