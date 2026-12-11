import AppKit
import QuartzCore
@testable import CornermarkDesign

/// The design system's tokens and look tables: every semantic colour resolved under the four appearances it answers to,
/// the spacing, size, radius, type, elevation and motion values, and which colour role each component takes in each state.
enum DesignFixtures {
    /// The appearances a dynamic colour distinguishes: light, dark, and both with Increase Contrast.
    static let appearances: [(String, NSAppearance.Name)] = [
        ("light", .aqua), ("dark", .darkAqua),
        ("lightIncreased", .accessibilityHighContrastAqua), ("darkIncreased", .accessibilityHighContrastDarkAqua),
    ]

    private typealias C = DS.Color

    /// Every public semantic colour, by its token name. `focusRing` is the system's and `bgHud` follows a live system
    /// setting (Reduce Transparency), so both are left out; the README says what they are.
    static let roles: [(String, NSColor)] = [
        ("bgWindow", C.bgWindow), ("bgSurface", C.bgSurface), ("bgRaised", C.bgRaised), ("bgSunken", C.bgSunken),
        ("bgCanvas", C.bgCanvas), ("bgControl", C.bgControl), ("bgControlHover", C.bgControlHover),
        ("bgControlActive", C.bgControlActive), ("bgControlThumb", C.bgControlThumb), ("bgInverse", C.bgInverse),
        ("bgInverseHover", C.bgInverseHover), ("onInverse", C.onInverse), ("bgScrim", C.bgScrim),
        ("textPrimary", C.textPrimary), ("textSecondary", C.textSecondary), ("textDisabled", C.textDisabled),
        ("separator", C.separator), ("borderSubtle", C.borderSubtle), ("border", C.border), ("borderStrong", C.borderStrong),
        ("imageOutline", C.imageOutline), ("selectionStroke", C.selectionStroke), ("selectionHalo", C.selectionHalo),
        ("accentSubtle", C.accentSubtle), ("accentBorder", C.accentBorder), ("accentSolid", C.accentSolid),
        ("accentSolidHover", C.accentSolidHover), ("accentText", C.accentText), ("accentMark", C.accentMark),
        ("accentWash", C.accentWash), ("onAccent", C.onAccent),
        ("dangerSubtle", C.dangerSubtle), ("dangerBorder", C.dangerBorder), ("dangerSolid", C.dangerSolid),
        ("dangerText", C.dangerText), ("onDanger", C.onDanger),
        ("warningSubtle", C.warningSubtle), ("warningBorder", C.warningBorder), ("warningSolid", C.warningSolid),
        ("warningText", C.warningText), ("onWarning", C.onWarning),
        ("successSubtle", C.successSubtle), ("successBorder", C.successBorder), ("successSolid", C.successSolid),
        ("successText", C.successText), ("onSuccess", C.onSuccess),
    ]

    static func files() -> [String: Data] {
        [
            "colors.json": colors().data,
            "tokens.json": tokens().data,
            "looks.json": looks().data,
            "README.md": Data(readme.utf8),
        ]
    }

    // MARK: Colours

    /// Runs `body` drawing in the appearance `name`. `NSAppearance(named:)` turns a high-contrast name into the plain appearance;
    /// the system makes a high-contrast one only while Increase Contrast is on. So for those names the plain appearance's
    /// `bestMatch` answers with the high-contrast name for the length of `body` (its class is swapped for a subclass made at run
    /// time and swapped back after), which is all a dynamic colour asks.
    static func drawing(in name: NSAppearance.Name, _ body: () -> Void) {
        guard name == .accessibilityHighContrastAqua || name == .accessibilityHighContrastDarkAqua else {
            return NSAppearance(named: name)!.performAsCurrentDrawingAppearance(body)
        }
        let plainName: NSAppearance.Name = name == .accessibilityHighContrastAqua ? .aqua : .darkAqua
        let plain = NSAppearance(named: plainName)!
        let base: AnyClass = object_getClass(plain)!
        let className = "CornermarkGoldenIncreasedContrast_\(NSStringFromClass(base))_\(name.rawValue)"
        var cls: AnyClass? = NSClassFromString(className)
        if cls == nil, let made = objc_allocateClassPair(base, className, 0) {
            let block: @convention(block) (AnyObject, NSArray) -> NSString? = { _, names in
                let all = names.compactMap { $0 as? String }
                return all.contains(name.rawValue) ? name.rawValue as NSString : all.contains(plainName.rawValue) ? plainName.rawValue as NSString : nil
            }
            let selector = #selector(NSAppearance.bestMatch(from:))
            class_addMethod(made, selector, imp_implementationWithBlock(block), method_getTypeEncoding(class_getInstanceMethod(base, selector)!))
            objc_registerClassPair(made)
            cls = made
        }
        object_setClass(plain, cls!)
        defer { object_setClass(plain, base) }
        plain.performAsCurrentDrawingAppearance(body)
    }

    static func components(_ color: NSColor, _ appearance: NSAppearance.Name) -> JSON {
        var out: JSON = .null
        drawing(in: appearance) {
            let c = color.usingColorSpace(.sRGB)!
            out = .inline([.double(Double(c.redComponent)), .double(Double(c.greenComponent)), .double(Double(c.blueComponent)),
                           .double(Double(c.alphaComponent))])
        }
        return out
    }

    static func colors() -> JSON {
        var out: [String: JSON] = [:]
        for (name, color) in roles {
            out[name] = .object(Dictionary(uniqueKeysWithValues: appearances.map { ($0.0, components(color, $0.1)) }))
        }
        // The HUD's base before its 88% (opaque under Reduce Transparency), from the dark neutral ramp.
        out["hudBase"] = components(Palette.neutralDark[1], .aqua)
        return .object(out)
    }

    // MARK: Tokens

    static func tokens() -> JSON {
        func style(_ s: TextStyle) -> JSON {
            let design: String
            switch s.design {
            case .default: design = "default"
            case .monospaced: design = "monospaced"
            case .rounded: design = "rounded"
            }
            return ["size": .double(s.size), "lineHeight": .double(s.lineHeight), "weight": .double(Double(s.weight.rawValue)), "design": .string(design)]
        }
        func shadow(_ l: ShadowLayer) -> JSON { ["offsetY": .double(l.offsetY), "blur": .double(l.blur), "alpha": .double(l.alpha)] }
        func elevation(_ e: Elevation) -> JSON { ["contact": shadow(e.contact), "ambient": shadow(e.ambient), "highlightAlpha": .double(e.highlightAlpha)] }
        func curve(_ f: CAMediaTimingFunction) -> JSON {
            var p: [Float] = [0, 0]
            var points: [JSON] = []
            for i in 1...2 {
                p.withUnsafeMutableBufferPointer { f.getControlPoint(at: i, values: $0.baseAddress!) }
                points += [.double(Double(p[0])), .double(Double(p[1]))]
            }
            return .array(points)
        }
        return [
            "space": .array(DS.Space.all.map { .double($0) }),
            "size": ["controlSmall": .double(DS.Size.controlSmall), "control": .double(DS.Size.control),
                     "controlLarge": .double(DS.Size.controlLarge), "controlXLarge": .double(DS.Size.controlXLarge),
                     "iconSmall": .double(DS.Size.iconSmall), "icon": .double(DS.Size.icon), "iconLarge": .double(DS.Size.iconLarge),
                     "iconXLarge": .double(DS.Size.iconXLarge)],
            "radius": ["xs": .double(DS.Radius.xs), "sm": .double(DS.Radius.sm), "md": .double(DS.Radius.md), "lg": .double(DS.Radius.lg),
                       "xl": .double(DS.Radius.xl)],
            "text": ["title": style(DS.Text.title), "heading": style(DS.Text.heading), "body": style(DS.Text.body),
                     "bodyStrong": style(DS.Text.bodyStrong), "label": style(DS.Text.label), "caption": style(DS.Text.caption),
                     "captionStrong": style(DS.Text.captionStrong), "readout": style(DS.Text.readout),
                     "readoutLarge": style(DS.Text.readoutLarge), "numeral": style(DS.Text.numeral)],
            "elevation": ["raised": elevation(DS.Elevation.raised), "hud": elevation(DS.Elevation.hud), "floating": elevation(DS.Elevation.floating)],
            "motion": ["press": .double(DS.Motion.Duration.press), "fast": .double(DS.Motion.Duration.fast), "base": .double(DS.Motion.Duration.base),
                       "slow": .double(DS.Motion.Duration.slow), "easeOut": curve(DS.Motion.Curve.easeOut), "easeInOut": curve(DS.Motion.Curve.easeInOut),
                       "pressScale": .double(DS.Motion.pressScale), "enterScale": .double(DS.Motion.enterScale)],
        ]
    }

    // MARK: Look tables

    /// The token name of `color`, found by identity among the roles (and the system colours the components use).
    static func name(_ color: NSColor?) -> JSON {
        guard let color else { return .null }
        if let role = roles.first(where: { $0.1 === color }) { return .string(role.0) }
        if color === C.bgHud { return "bgHud" }
        return .string("unknown \(color)")
    }

    static func states() -> [(String, InteractionState)] { [("normal", .normal), ("hover", .hover), ("pressed", .pressed), ("disabled", .disabled)] }

    static func button(_ a: ButtonAppearance) -> JSON { ["fill": name(a.fill), "text": name(a.text), "border": name(a.border)] }

    static func looks() -> JSON {
        var out: [String: JSON] = [:]
        let variants: [(String, Button.Variant)] = [("primary", .primary), ("secondary", .secondary), ("ghost", .ghost), ("danger", .danger),
                                                     ("dangerGhost", .dangerGhost)]
        out["button"] = .object(Dictionary(uniqueKeysWithValues: variants.map { v in
            (v.0, JSON.object(Dictionary(uniqueKeysWithValues: states().map { ($0.0, button(v.1.appearance($0.1))) })))
        }))

        let tones: [(String, IconButton.Tone)] = [("plain", .plain), ("overlay", .overlay), ("round", .round)]
        let selections: [(String, IconButton.Selection)] = [("accent", .accent), ("neutral", .neutral), ("inverse", .inverse), ("tile", .tile)]
        var icon: [String: JSON] = [:]
        for tone in tones {
            for selection in selections {
                for selected in [false, true] {
                    let key = "\(tone.0)/\(selection.0)/\(selected ? "selected" : "unselected")"
                    icon[key] = .object(Dictionary(uniqueKeysWithValues: states().map {
                        ($0.0, button(IconButton.look(tone: tone.1, selected: selected, selection: selection.1, $0.1)))
                    }))
                }
            }
        }
        out["iconButton"] = .object(icon)

        out["checkbox"] = .object(Dictionary(uniqueKeysWithValues: [("off", false), ("on", true)].map { on in
            (on.0, JSON.object(Dictionary(uniqueKeysWithValues: states().map {
                let l = Checkbox.look(on: on.1, $0.1)
                return ($0.0, ["fill": name(l.fill), "border": name(l.border), "mark": name(l.mark), "text": name(l.text)] as JSON)
            })))
        }))

        out["sidebarItem"] = .object(Dictionary(uniqueKeysWithValues: [("unselected", false), ("selected", true)].map { sel in
            (sel.0, JSON.object(Dictionary(uniqueKeysWithValues: states().map {
                let l = SidebarItem.look(selected: sel.1, $0.1)
                return ($0.0, ["fill": name(l.fill), "symbol": name(l.symbol), "title": name(l.title)] as JSON)
            })))
        }))

        var segments: [String: JSON] = [:]
        for selected in [false, true] {
            for (kind, labelled, quiet) in [("symbol", false, false), ("label", true, false), ("quiet", false, true)] {
                segments["tiles/\(kind)/\(selected ? "selected" : "unselected")"] = .object(Dictionary(uniqueKeysWithValues: states().map {
                    ($0.0, button(Segments.look(selected: selected, state: $0.1, labelled: labelled, quiet: quiet)))
                }))
            }
            segments["track/\(selected ? "selected" : "unselected")"] = .object(Dictionary(uniqueKeysWithValues: states().map {
                ($0.0, button(Segments.trackLook(selected: selected, state: $0.1)))
            }))
        }
        out["segments"] = .object(segments)

        out["select"] = .object(Dictionary(uniqueKeysWithValues: states().map { ($0.0, button(Select.look($0.1))) }))

        let badgeTones: [(String, Badge.Tone)] = [("neutral", .neutral), ("accent", .accent), ("danger", .danger), ("warning", .warning),
                                                   ("success", .success)]
        out["badge"] = .object(Dictionary(uniqueKeysWithValues: badgeTones.map {
            let l = $0.1.appearance
            return ($0.0, ["fill": name(l.fill), "border": name(l.border), "text": name(l.text)] as JSON)
        }))

        let surfaces: [(String, Surface.Style)] = [("hud", .hud), ("raised", .raised), ("floating", .floating), ("panel", .panel)]
        out["surface"] = .object(Dictionary(uniqueKeysWithValues: surfaces.map {
            let l = $0.1.look
            let elevation: JSON
            switch $0.1 {
            case .hud: elevation = "hud"
            case .raised: elevation = "raised"
            case .floating: elevation = "floating"
            case .panel: elevation = .null
            }
            return ($0.0, ["fill": name(l.fill), "border": name(l.border), "radius": .double(l.radius), "elevation": elevation] as JSON)
        }))
        return .object(out)
    }

    static let readme = """
    # Design system tokens and look tables

    From `Sources/CornermarkDesign` (`DS`, `Palette`, the components' `look` tables).

    - `colors.json`: every semantic colour role → appearance → `[r, g, b, a]` in sRGB, as the colour resolves while drawing
      in that appearance: `light` (aqua), `dark` (darkAqua), and `lightIncreased` / `darkIncreased` (the high-contrast
      appearances, which is what Increase Contrast selects). `hudBase` is the HUD's colour before its 88% alpha; with
      Reduce Transparency the HUD is that colour, opaque. `focusRing` is the system's keyboard focus colour and is not
      recorded.
    - `tokens.json`: spacing, sizes, radii, text styles (`weight` is `NSFont.Weight.rawValue`: regular 0, medium 0.23,
      semibold 0.3), elevation shadow pairs, motion durations, curves (`[x1, y1, x2, y2]`) and scales.
    - `looks.json`: which role each component takes in each `InteractionState`, by token name (`null` = nothing drawn).
      Icon buttons are keyed `tone/selection/selected`; segment tiles `tiles/symbol|label|quiet/selected`.

    """
}
