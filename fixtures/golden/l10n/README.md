# Plural and translation lookups

- `plural-categories.json`: language tag → count → CLDR plural category, from `Language.pluralCategory(for:)`.
- `lookups.json`: language tag → rows. The first row names the locale used for numbers (the Mac is set to
  `en_US`, so every other language uses its default locale; Arabic writes Arabic-Indic digits). Each other row
  is a `tr(key, args)` call (keys with `##` are `tr(english, context:)`), or a `trPlural(one:other:count:args)`
  call when it has `count`. `output` is the string the Swift app shows.
Catalogs are the `Localization/<code>.json` files themselves; these fixtures pin the runtime around them.
