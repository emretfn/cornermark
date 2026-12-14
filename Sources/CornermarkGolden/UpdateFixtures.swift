import CornermarkL10n
import Foundation
@testable import CornermarkShell

/// The update check and What's New as the Swift app reads GitHub: versions, the latest release, release notes, the release
/// history, the menu texts of each update state, and the date each version shows. Two inputs are real GitHub answers
/// (`api.github.com/repos/emretfn/cornermark/releases/latest` and `…/releases?per_page=20`, recorded 2026-12-11 and trimmed to
/// the fields the app reads); they are written next to the outputs so the Rust tests can serve them as recorded HTTP responses.
enum UpdateFixtures {
    static let recordedLatest = ###"""
    {
      "tag_name": "v0.6.0",
      "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.6.0",
      "body": "## [0.6.0](https://github.com/emretfn/cornermark/compare/v0.5.0...v0.6.0) (2026-11-30)\n\n\n### New\n\n* Voice cleanup for the microphone track ([#55](https://github.com/emretfn/cornermark/issues/55)) ([#61](https://github.com/emretfn/cornermark/issues/61)) ([91e933e](https://github.com/emretfn/cornermark/commit/91e933ee41d2e4a0b495f9794920acbb5c5630c2)), closes [#56](https://github.com/emretfn/cornermark/issues/56) [#57](https://github.com/emretfn/cornermark/issues/57) [#58](https://github.com/emretfn/cornermark/issues/58) [#59](https://github.com/emretfn/cornermark/issues/59) [#60](https://github.com/emretfn/cornermark/issues/60) [#62](https://github.com/emretfn/cornermark/issues/62)",
      "draft": false,
      "prerelease": false,
      "published_at": "2026-12-11T12:32:16Z",
      "assets": [
        {
          "name": "Cornermark.dmg",
          "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.6.0/Cornermark.dmg"
        }
      ]
    }
    """###

    static let recordedHistory = ###"""
    [
      {
        "tag_name": "v0.6.0",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.6.0",
        "body": "## [0.6.0](https://github.com/emretfn/cornermark/compare/v0.5.0...v0.6.0) (2026-11-30)\n\n\n### New\n\n* Voice cleanup for the microphone track ([#55](https://github.com/emretfn/cornermark/issues/55)) ([#61](https://github.com/emretfn/cornermark/issues/61)) ([91e933e](https://github.com/emretfn/cornermark/commit/91e933ee41d2e4a0b495f9794920acbb5c5630c2)), closes [#56](https://github.com/emretfn/cornermark/issues/56) [#57](https://github.com/emretfn/cornermark/issues/57) [#58](https://github.com/emretfn/cornermark/issues/58) [#59](https://github.com/emretfn/cornermark/issues/59) [#60](https://github.com/emretfn/cornermark/issues/60) [#62](https://github.com/emretfn/cornermark/issues/62)",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-12-11T12:32:16Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.6.0/Cornermark.dmg"
          }
        ]
      },
      {
        "tag_name": "v0.5.0",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.5.0",
        "body": "## [0.5.0](https://github.com/emretfn/cornermark/compare/v0.4.0...v0.5.0) (2026-11-09)\n\n\n### New\n\n* **l10n:** show the interface in 40 languages and switch without a restart ([#53](https://github.com/emretfn/cornermark/issues/53)) ([dcee256](https://github.com/emretfn/cornermark/commit/dcee25670152769a1f7263bc93eb1110af68f64a))",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-11-09T06:57:09Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.5.0/Cornermark.dmg"
          }
        ]
      },
      {
        "tag_name": "v0.4.0",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.4.0",
        "body": "## [0.4.0](https://github.com/emretfn/cornermark/compare/v0.3.0...v0.4.0) (2026-11-06)\n\n\n### New\n\n* record the screen and edit recordings ([#40](https://github.com/emretfn/cornermark/issues/40)) ([7e027b8](https://github.com/emretfn/cornermark/commit/7e027b81979e8310f2dadf453871a4fc0c34724a))\n\n\n### Fixed\n\n* **build:** give development builds their own identity ([#39](https://github.com/emretfn/cornermark/issues/39)) ([a456b8b](https://github.com/emretfn/cornermark/commit/a456b8bddb1f941fc2d9ad2d09ac4f93c03cc84f))",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-11-06T17:59:44Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.4.0/Cornermark.dmg"
          }
        ]
      },
      {
        "tag_name": "v0.3.0",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.3.0",
        "body": "## [0.3.0](https://github.com/emretfn/cornermark/compare/v0.2.1...v0.3.0) (2026-11-04)\n\n\n### New\n\n* **menu:** open a panel with capture tiles and recent captures from the menu bar ([#7](https://github.com/emretfn/cornermark/issues/7)) ([a935a42](https://github.com/emretfn/cornermark/commit/a935a427b531d5ba0b167dbae99b497f18b9e366))\n* update Cornermark from the menu bar and see what's new ([#6](https://github.com/emretfn/cornermark/issues/6)) ([22f4452](https://github.com/emretfn/cornermark/commit/22f4452fd263e927a37e6fc561c6901460fd3a57))",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-11-04T07:09:04Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.3.0/Cornermark.dmg"
          }
        ]
      },
      {
        "tag_name": "v0.2.1",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.2.1",
        "body": "## [0.2.1](https://github.com/emretfn/cornermark/compare/v0.2.0...v0.2.1) (2026-11-03)\n\n\n### Bug Fixes\n\n* **settings:** show refused keys and held modifiers in ShortcutRecorderView ([#4](https://github.com/emretfn/cornermark/issues/4)) ([28cff43](https://github.com/emretfn/cornermark/commit/28cff436fd27128861701118d137af89775bbcd5))",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-11-03T19:36:05Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.2.1/Cornermark.dmg"
          }
        ]
      },
      {
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/emretfn/cornermark/releases/tag/v0.2.0",
        "body": "## [0.2.0](https://github.com/emretfn/cornermark/compare/v0.1.0...v0.2.0) (2026-11-03)\n\n\n### Features\n\n* publish a styled DMG with release-please ([#1](https://github.com/emretfn/cornermark/issues/1)) ([b60d6ae](https://github.com/emretfn/cornermark/commit/b60d6aedbb1c1096f40291a1d72f25417e0ea5d3))",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-11-03T18:54:10Z",
        "assets": [
          {
            "name": "Cornermark.dmg",
            "browser_download_url": "https://github.com/emretfn/cornermark/releases/download/v0.2.0/Cornermark.dmg"
          }
        ]
      }
    ]
    """###

    static let versionInputs = [
        "0.2.1", "v0.2.1", "0.10.0", "1.0.0", "v0.6.0", "00.01.002", "", "v", "1", "1.2", "1.2.3.4", "1.2.x", "a.b.c", "1..3", "-1.2.3",
        "1.2.3-beta", "V1.2.3", "vv1.2.3", " 1.2.3", "1.2.3\n", "\u{0661}.2.3", "99999999999999999999.0.0", "+1.2.3", "1.2.+3",
    ]

    static let realBody = """
    ## [0.2.1](https://github.com/emretfn/cornermark/compare/v0.2.0...v0.2.1) (2026-11-03)


    ### Bug Fixes

    * **settings:** show refused keys and held modifiers in ShortcutRecorderView ([#4](https://github.com/emretfn/cornermark/issues/4)) ([28cff43](https://github.com/emretfn/cornermark/commit/28cff436fd27128861701118d137af89))
    """

    /// Bodies from the Swift harness (`ChecksUpdates.swift`) and edge cases around the patterns.
    static let noteInputs: [String] = [
        realBody,
        """
        ## [0.3.0](https://github.com/emretfn/cornermark/compare/v0.2.1...v0.3.0) (2026-11-10)

        ### Features

        * **editor:** add a **blur** tool ([#9](https://github.com/emretfn/cornermark/issues/9)) ([abcdef0](https://github.com/emretfn/cornermark/commit/abcdef0))
        - see [the guide](https://example.com/guide) for more

        ### Bug Fixes

        * stop the crop handle from jumping

        ### Performance Improvements

        * open History faster
        """,
        "### New\n* a\n### Fixed\n* b\n### Fixed\n* c",
        "* before any heading\n\n### Fixed\n* after",
        "### Fixed\n\n### New\n* kept",
        "## Heads up\n\nThis one rewrites the **editor**.\nIt is faster.\n\nSee [notes](https://example.com).\n",
        "",
        " \n\n\t\n",
        "## [0.1.0](https://example.com) (2026-01-01)",
        "### Features\r\n\r\n* one\r\n* two\r\n",
        "# v1.2 notes\n* item",
        "### **Bold** [heading](https://x)\n* thing",
        "####### seven\n* a",
        "#nospace\n* a",
        "### \n* untitled heading",
        "* **ui:**  two spaces after scope\n* **a:b:** colon inside scope\n* **unclosed scope\n* ** \n* ([#1](https://x)) only links",
        "* trailing ([#12](https://x/12)) ([0123abc](https://x/c))  \n* not trailing ([#12](https://x/12)) then text\n* sha too short ([abc12](https://x))\n* upper SHA ([ABCDEF0](https://x))",
        "* nested [a [b] c](https://x) link\n* [empty]() link\n* [no close](https://x\n* ßtraße first letter\n* éclair\n* 1. numbered",
        "*no space bullet\n-  two spaces\n+ plus bullet\n   * indented bullet\n\t- tab bullet",
        "Para one\nstill one\n\n\n\nPara two\n## Heading ends\nPara three",
        "### Fixed\nprose after heading\n* item",
    ]

    static let longNotes = (1...200).map { "* change number \($0)" }.joined(separator: "\n")

    static func releaseJSON(tag: String = "v0.3.0", body: String? = "Notes", page: String = "https://github.com/emretfn/cornermark/releases/tag/v0.3.0",
                            assets: [(String, String)] = [("Cornermark.dmg", "https://github.com/emretfn/cornermark/releases/download/v0.3.0/Cornermark.dmg")]) -> String {
        var object: [String: Any] = ["tag_name": tag, "html_url": page, "assets": assets.map { ["name": $0.0, "browser_download_url": $0.1] }]
        if let body { object["body"] = body }
        return String(decoding: try! JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]), as: UTF8.self)
    }

    static var releaseInputs: [String] {
        [
            recordedLatest,
            releaseJSON(),
            releaseJSON(assets: []),
            releaseJSON(assets: [("Cornermark.zip", "https://example.com/a.zip"), ("cornermark.dmg", "https://example.com/b.dmg"), ("Cornermark.dmg.sha256", "https://example.com/c")]),
            releaseJSON(assets: [("Cornermark.dmg", "http://example.com/Cornermark.dmg")]),
            releaseJSON(assets: [("Cornermark.dmg", "file:///tmp/Cornermark.dmg")]),
            releaseJSON(assets: [("Cornermark.dmg", "https:///nohost.dmg")]),
            releaseJSON(assets: [("Cornermark.zip", "https://example.com/a.zip"), ("Cornermark.dmg", "https://example.com/b.dmg"), ("Cornermark.dmg", "https://example.com/c.dmg")]),
            releaseJSON(body: nil),
            releaseJSON(body: realBody),
            releaseJSON(body: longNotes),
            releaseJSON(tag: "nightly"),
            releaseJSON(page: "http://github.com/x"),
            releaseJSON(page: "HTTPS://github.com/x"),
            releaseJSON(page: "not a url"),
            "<html>",
            "{}",
            "[]",
            #"{"tag_name": "v1.0.0", "html_url": "https://x.example/r", "assets": [{"name": "Cornermark.dmg"}, {"browser_download_url": "https://x.example/d"}]}"#,
            #"{"tag_name": "v1.0.0", "html_url": "https://x.example/r", "assets": null, "body": null}"#,
            #"{"tag_name": 1, "html_url": "https://x.example/r"}"#,
            #"{"tag_name": "v1.0.0", "html_url": "https://x.example/r", "body": 5}"#,
            #"{"tag_name": "v1.0.0", "html_url": "https://x.example/r", "assets": [{"name": 3, "browser_download_url": "https://x.example/d"}]}"#,
        ]
    }

    static func entryJSON(_ tag: String?, body: String = "### Bug Fixes\n* fix\n", published: String? = "2026-11-03T10:15:00Z", draft: Bool? = nil, prerelease: Bool? = nil) -> [String: Any] {
        var o: [String: Any] = ["body": body]
        if let tag { o["tag_name"] = tag }
        if let published { o["published_at"] = published }
        if let draft { o["draft"] = draft }
        if let prerelease { o["prerelease"] = prerelease }
        return o
    }

    static func listJSON(_ list: [[String: Any]]) -> String {
        String(decoding: try! JSONSerialization.data(withJSONObject: list, options: [.sortedKeys]), as: UTF8.self)
    }

    static var historyInputs: [String] {
        [
            recordedHistory,
            listJSON([entryJSON("v0.2.0"), entryJSON("v0.3.0", draft: true), entryJSON("v0.10.0"), entryJSON("v0.4.0-beta.1", prerelease: false),
                      entryJSON("v0.5.0", prerelease: true), entryJSON("v0.2.1", draft: false, prerelease: false), entryJSON(nil), entryJSON("nightly")]),
            listJSON([entryJSON("v1.0.0", published: nil), entryJSON("v1.0.1", published: "yesterday"), entryJSON("v1.0.2", published: "2026-11-03T10:15:00.123Z"),
                      entryJSON("v1.0.3", published: "2026-11-03T10:15:00+02:00"), entryJSON("v1.0.4", published: "2026-11-03 10:15:00Z"),
                      entryJSON("v1.0.5", published: "2026-11-03T10:15:00"), entryJSON("v1.0.6", published: "2026-02-30T10:15:00Z")]),
            #"[{"tag_name": "v1.0.0"}]"#,
            "[]",
            "<html>",
            "{}",
            "[1]",
            #"[{"tag_name": "v1.0.0", "draft": "no"}]"#,
            #"[{"tag_name": "v1.0.0", "published_at": 5}]"#,
        ]
    }

    static func version(_ v: AppVersion?) -> JSON { v.map { .string($0.description) } ?? .null }

    static func sections(_ notes: ReleaseNotes) -> JSON {
        .array(notes.sections.map { ["title": .string($0.title), "displayTitle": .string($0.displayTitle), "items": .array($0.items.map(JSON.string))] })
    }

    static func files() -> [String: Data] {
        L10n.setLanguage(.en)
        let versions: [JSON] = versionInputs.map { ["input": .string($0), "version": version(AppVersion($0))] }
        let ordered = ["0.2.1", "0.2.2", "0.9.9", "0.10.0", "1.0.0", "0.99.99", "0.6.0"].compactMap(AppVersion.init)
        var order: [JSON] = []
        for a in ordered { for b in ordered { order.append(.inline(.array([.string(a.description), .string(b.description), .string(a < b ? "<" : a == b ? "=" : ">")]))) } }

        let releases: [JSON] = releaseInputs.map { input in
            guard let r = try? AppRelease.parse(json: Data(input.utf8)) else { return ["input": .string(input), "error": "badResponse"] }
            return ["input": .string(input), "release": [
                "version": .string(r.version.description), "notes": .string(r.notes), "page": .string(r.pageURL.absoluteString),
                "dmg": r.dmgURL.map { .string($0.absoluteString) } ?? .null,
                "summary": .string(r.notesSummary()), "summary100": .string(r.notesSummary(maxCharacters: 100)),
            ]]
        }

        var bodies = noteInputs
        if let list = try? JSONSerialization.jsonObject(with: Data(recordedHistory.utf8)) as? [[String: Any]] {
            bodies += list.compactMap { $0["body"] as? String }
        }
        let notes: [JSON] = bodies.map { body in
            let n = ReleaseNotes(markdown: body)
            return ["markdown": .string(body), "sections": sections(n), "plainText": .string(n.plainText)]
        }

        let runs: [AppVersion?] = [nil, AppVersion(0, 6, 0), AppVersion(0, 5, 0), AppVersion(0, 2, 1), AppVersion(0, 1, 0), AppVersion(9, 0, 0)]
        let history: [JSON] = historyInputs.map { input in
            guard let entries = try? ReleaseEntry.parseList(json: Data(input.utf8)) else { return ["input": .string(input), "error": "badResponse"] }
            let shown: [JSON] = runs.map { running in
                let content = WhatsNewContent(history: entries, running: running)
                let versions: JSON
                switch content {
                case .loaded(let e): versions = .array(e.map { .string($0.version.description) })
                default: versions = .null
                }
                return ["running": version(running), "content": .string(content == .failed ? "failed" : "loaded"), "versions": versions]
            }
            return ["input": .string(input), "entries": .array(entries.map { e in
                ["version": .string(e.version.description), "publishedAt": e.publishedAt.map { .double($0.timeIntervalSince1970) } ?? .null, "sections": sections(e.notes)]
            }), "whatsNew": .array(shown)]
        }

        let release = AppRelease(version: AppVersion(0, 3, 0), notes: "", pageURL: URL(string: "https://github.com/emretfn/cornermark/releases/tag/v0.3.0")!, dmgURL: nil)
        let states: [(String, UpdateState)] = [("idle", .idle), ("checkingManual", .checking(manual: true)), ("checkingAutomatic", .checking(manual: false)),
                                               ("available", .available(release)), ("installing", .installing(release))]
        var stateRows: [JSON] = []
        for language in [Language.en, .de, .tr, .ar, .ja] {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            for (name, state) in states {
                stateRows.append(["language": .string(language.rawValue), "state": .string(name), "menuTitle": .string(state.menuTitle),
                                  "menuEnabled": .bool(state.menuEnabled), "statusLabel": state.statusLabel.map(JSON.string) ?? .null,
                                  "updateAvailable": .string(tr("{name}, update available", ["name": "Cornermark"]))])
            }
        }

        // What the install alert says for each failure, and its title and the install notice (M3).
        let errors: [(String, UpdateError)] = [("selfNotReleaseSigned", .selfNotReleaseSigned), ("signatureMismatch", .signatureMismatch),
                                               ("versionMismatch", .versionMismatch), ("bundleMissing", .bundleMissing), ("noDownload", .noDownload),
                                               ("cannotReplace", .cannotReplace(path: "/Applications/Cornermark.app")), ("relaunchFailed", .relaunchFailed),
                                               ("badResponse", .badResponse), ("network", .network("offline")), ("process", .process("hdiutil failed."))]
        var errorRows: [JSON] = []
        for language in [Language.en, .de, .tr, .ar, .ja] {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            errorRows.append(["language": .string(language.rawValue), "installTitle": .string(tr("Cornermark could not install the update")),
                              "downloading": .string(tr("Downloading Cornermark {version}", ["version": "0.7.0"])),
                              "messages": .object(Dictionary(uniqueKeysWithValues: errors.map { ($0.0, JSON.string($0.1.message)) }))])
        }

        // The date under each version heading, in UTC so the file does not depend on the machine's time zone.
        let instants: [Double] = [1_793_700_000, 1_765_456_336, 0, 1_772_323_200]
        var dates: [JSON] = []
        for language in Language.allCases {
            L10n.setLanguage(language, current: Locale(identifier: "en_US"))
            var style = Date.FormatStyle(date: .long, time: .omitted).locale(L10n.locale)
            style.timeZone = TimeZone(identifier: "UTC")!
            dates.append(["language": .string(language.rawValue), "locale": .string(L10n.locale.identifier),
                          "dates": .array(instants.map { ["at": .double($0), "text": .string(Date(timeIntervalSince1970: $0).formatted(style))] })])
        }
        L10n.setLanguage(.en)

        return [
            "github/releases-latest.json": Data((recordedLatest + "\n").utf8),
            "github/releases.json": Data((recordedHistory + "\n").utf8),
            "versions.json": JSON.object(["parse": .array(versions), "order": .array(order)]).data,
            "releases.json": JSON.array(releases).data,
            "notes.json": JSON.array(notes).data,
            "history.json": JSON.array(history).data,
            "states.json": JSON.array(stateRows).data,
            "dates.json": JSON.array(dates).data,
            "errors.json": JSON.array(errorRows).data,
            "README.md": Data(readme.utf8),
        ]
    }

    static let readme = """
    # Updates and What's New

    What the Swift app makes of GitHub's release feed (`Update.swift`, `WhatsNewWindow.swift`).

    - `github/releases-latest.json`, `github/releases.json`: real answers of `GET /repos/emretfn/cornermark/releases/latest`
      and `GET /repos/emretfn/cornermark/releases?per_page=20`, recorded 2026-12-11, trimmed to the fields the app reads.
      Tests serve them as recorded HTTP responses; nothing asks GitHub.
    - `versions.json`: `parse` (`AppVersion(string)`, null when not a version) and `order` (`[a, b, "<" | "=" | ">"]`).
    - `releases.json`: `AppRelease.parse` of each input, or `"error": "badResponse"`; `summary` is `notesSummary()` (600
      characters), `summary100` `notesSummary(maxCharacters: 100)`, both in English.
    - `notes.json`: `ReleaseNotes(markdown:)` sections (`title`, English `displayTitle`, `items`) and `plainText`.
    - `history.json`: `ReleaseEntry.parseList` (`publishedAt` in seconds since 1970, null when missing or unreadable), and
      the What's New content for several running versions (`running` null = unknown).
    - `states.json`: each `UpdateState`'s menu title, whether the menu item is enabled, and the menu bar label, in five
      languages; `updateAvailable` is the menu bar item's VoiceOver label while an update waits.
    - `dates.json`: the date under each version heading (`Date.FormatStyle(date: .long, time: .omitted)` in `L10n.locale`
      on a Mac running en_US), in UTC.
    - `errors.json`: what the install alert says (`UpdateError.message` for each case, with the path
      `/Applications/Cornermark.app`, network detail `offline`, process detail `hdiutil failed.`), its title and the download
      notice for 0.7.0, in five languages.

    """
}
