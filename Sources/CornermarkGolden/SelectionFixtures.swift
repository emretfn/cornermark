import CoreGraphics
import CornermarkCapture
import CornermarkCore
import Foundation

/// SelectionMachine event traces: a config, the inputs sent in order, and what the machine shows after each one.
/// Displays and windows match the capture harness (`Sources/HarnessCapture/MachineTests.swift`).
enum SelectionFixtures {
    static let d1 = DisplayGeometry(id: 1, frame: CGRect(x: 0, y: 0, width: 600, height: 400), scale: 1)
    static let d2 = DisplayGeometry(id: 2, frame: CGRect(x: 600, y: 0, width: 400, height: 300), scale: 2)
    static let winA = WindowSnapshot(id: 11, title: "Notes", appName: "Notes", frame: CGRect(x: 40, y: 60, width: 260, height: 200))
    static let winB = WindowSnapshot(id: 12, title: "Terminal", appName: "Terminal", frame: CGRect(x: 200, y: 120, width: 300, height: 200))

    struct Scenario {
        var name: String
        var config: MachineConfig
        var inputs: [Input]
    }

    static func config(_ flow: Flow, intent: Intent = .area, aspect: AspectLock = .free, timerSeconds: Int = 3, remembered: CGRect? = nil) -> MachineConfig {
        MachineConfig(flow: flow, intent: intent, aspect: aspect, timerSeconds: timerSeconds, displays: [d1, d2], windows: [winB, winA], remembered: remembered)
    }

    static func p(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: x, y: y) }
    static let start = Input.begin(cursor: CGPoint(x: 10, y: 10))

    /// An adjustable selection of (100, 80, 200, 120), the starting point for the adjusting scenarios.
    static let select: [Input] = [start, .down(p(100, 80), []), .drag(p(200, 150), []), .up(p(300, 200), [])]

    static let scenarios: [Scenario] = [
        Scenario(name: "immediate-area-drag", config: config(.immediate),
                 inputs: [start, .down(p(100, 80), []), .drag(p(200, 150), []), .up(p(300, 200), [])]),
        Scenario(name: "immediate-shift-square", config: config(.immediate),
                 inputs: [start, .down(p(100, 100), []), .drag(p(300, 160), [.shift]), .modifiers([]), .up(p(300, 160), [])]),
        Scenario(name: "immediate-option-from-center", config: config(.immediate),
                 inputs: [start, .down(p(200, 200), []), .drag(p(260, 240), [.option]), .modifiers([.option, .shift]), .up(p(280, 230), [.option])]),
        Scenario(name: "immediate-space-move", config: config(.immediate),
                 inputs: [start, .down(p(100, 100), []), .drag(p(200, 180), []), .keyDown(.space, []), .drag(p(250, 230), []),
                          .keyUp(.space), .drag(p(300, 250), []), .keyDown(.space, []), .drag(p(2000, 2000), []), .keyUp(.space), .up(p(2000, 2000), [])]),
        Scenario(name: "immediate-across-displays", config: config(.immediate),
                 inputs: [start, .down(p(500, 100), []), .drag(p(800, 250), []), .up(p(800, 250), [])]),
        Scenario(name: "immediate-fractional-snaps-to-pixels", config: config(.immediate),
                 inputs: [start, .down(p(650.3, 100.7), []), .drag(p(700.26, 151.1), []), .up(p(700.26, 151.1), [])]),
        Scenario(name: "immediate-escape", config: config(.immediate),
                 inputs: [start, .down(p(100, 100), []), .drag(p(150, 150), []), .keyDown(.escape, []), .move(p(10, 10))]),
        Scenario(name: "immediate-tiny-drag", config: config(.immediate),
                 inputs: [start, .down(p(100, 100), []), .up(p(101, 101), [])]),
        Scenario(name: "immediate-aspect-16-9", config: config(.immediate, aspect: .ratio(16, 9)),
                 inputs: [start, .down(p(100, 100), []), .drag(p(300, 300), []), .up(p(300, 300), [])]),
        Scenario(name: "adjustable-resize-handles", config: config(.adjustable),
                 inputs: select + [.down(p(300, 200), []), .drag(p(350, 260), []), .up(p(350, 260), []),
                                   .down(p(100, 140), []), .drag(p(60, 140), []), .up(p(60, 140), []),
                                   .down(p(350, 260), []), .drag(p(20, 20), []), .up(p(20, 20), [])]),
        Scenario(name: "adjustable-move-and-clamp", config: config(.adjustable),
                 inputs: select + [.down(p(200, 140), []), .drag(p(260, 170), []), .drag(p(900, 900), []), .up(p(900, 900), [])]),
        Scenario(name: "adjustable-arrow-nudges", config: config(.adjustable),
                 inputs: select + [.keyDown(.arrow(.left), []), .keyDown(.arrow(.up), [.shift]), .keyDown(.arrow(.right), [.option]),
                                   .keyDown(.arrow(.down), [.option, .shift]), .keyDown(.arrow(.right), [.command])]),
        Scenario(name: "adjustable-toolbar-aspect-and-size", config: config(.adjustable),
                 inputs: select + [.toolbar(.aspect(.ratio(16, 9))), .toolbar(.aspect(.ratio(1, 1))), .toolbar(.size(width: 640, height: nil)),
                                   .toolbar(.size(width: nil, height: 50)), .toolbar(.aspect(.free)), .toolbar(.size(width: 123.4, height: 56.7)),
                                   .toolbar(.capture)]),
        Scenario(name: "adjustable-confirm", config: config(.adjustable),
                 inputs: select + [.keyDown(.confirm, [])]),
        Scenario(name: "adjustable-click-outside-redraws", config: config(.adjustable),
                 inputs: select + [.down(p(450, 350), []), .drag(p(500, 380), []), .up(p(500, 380), [])]),
        Scenario(name: "adjustable-remembered", config: config(.adjustable, remembered: CGRect(x: 550, y: 50, width: 100, height: 100)),
                 inputs: [start, .keyDown(.confirm, [])]),
        Scenario(name: "adjustable-remembered-off-screen", config: config(.adjustable, remembered: CGRect(x: 5000, y: 5000, width: 100, height: 100)),
                 inputs: [start]),
        Scenario(name: "adjustable-mode-switches", config: config(.adjustable),
                 inputs: select + [.toolbar(.mode(.window)), .move(p(100, 100)), .move(p(250, 150)), .move(p(590, 390)),
                                   .toolbar(.mode(.area)), .toolbar(.mode(.fullscreen))]),
        Scenario(name: "window-pick", config: config(.window),
                 inputs: [.begin(cursor: p(5, 5)), .move(p(100, 100)), .move(p(250, 150)), .down(p(250, 150), [.option])]),
        Scenario(name: "window-pick-empty-space", config: config(.window),
                 inputs: [.begin(cursor: p(5, 5)), .down(p(5, 5), []), .move(p(60, 70)), .down(p(60, 70), [])]),
        Scenario(name: "timed-fullscreen", config: config(.timedFullscreen(seconds: 3)),
                 inputs: [.begin(cursor: p(700, 100)), .tick, .tick, .tick, .tick]),
        Scenario(name: "timed-fullscreen-gap", config: config(.timedFullscreen(seconds: 3)),
                 inputs: [.begin(cursor: p(700, 350))]),
        Scenario(name: "timer-intent", config: config(.adjustable, intent: .timer, timerSeconds: 2),
                 inputs: select + [.toolbar(.capture), .tick, .tick, .tick]),
        Scenario(name: "scrolling-intent", config: config(.adjustable, intent: .scrolling),
                 inputs: [start, .down(p(500, 100), []), .drag(p(800, 250), []), .up(p(800, 250), []), .toolbar(.capture),
                          .scroll(.started, lines: 0), .scroll(.appended(lines: 40), lines: 40), .scroll(.noOverlap, lines: 40),
                          .scroll(.noMovement, lines: 40), .scroll(.appended(lines: 10), lines: 50), .scroll(.scrolledBackward, lines: 50),
                          .toolbar(.done)]),
        Scenario(name: "record-intent-area", config: config(.adjustable, intent: .record),
                 inputs: [start, .down(p(500, 100), []), .drag(p(800, 250), []), .up(p(800, 250), []), .toolbar(.record(.gif))]),
        Scenario(name: "record-intent-edge-snap", config: config(.adjustable, intent: .record),
                 inputs: [start, .down(p(3, 4), []), .drag(p(597, 396), []), .up(p(597, 396), []),
                          .toolbar(.mode(.area)), .down(p(3, 4), [.command]), .up(p(200, 200), [.command]), .keyDown(.confirm, [.option])]),
        Scenario(name: "record-intent-window", config: config(.adjustable, intent: .record),
                 inputs: [start, .toolbar(.mode(.window)), .move(p(250, 150)), .down(p(250, 150), []), .down(p(60, 70), []),
                          .down(p(590, 390), []), .move(p(60, 70)), .down(p(60, 70), []), .toolbar(.record(.editing))]),
        Scenario(name: "record-intent-fullscreen", config: config(.adjustable, intent: .record),
                 inputs: select + [.toolbar(.mode(.fullscreen)), .toolbar(.mode(.record)), .keyDown(.confirm, [.shift])]),
    ]

    static func files() -> [String: Data] {
        var out: [String: Data] = ["README.md": Data(readme.utf8)]
        for scenario in scenarios {
            var machine = SelectionMachine(config: scenario.config)
            var steps: [JSON] = []
            for input in scenario.inputs {
                machine.send(input)
                steps.append([
                    "input": Reflect.json(input),
                    "state": Reflect.json(machine.state),
                    "cursor": Reflect.json(machine.cursor),
                    "liveRect": machine.liveRect.map(Reflect.rect) ?? .null,
                    "recordingMode": Reflect.json(machine.recordingMode),
                    "cursorDisplay": machine.cursorDisplay.map { .int(Int($0.id)) } ?? .null,
                ])
            }
            let config = scenario.config
            let trace: JSON = [
                "config": [
                    "flow": Reflect.json(config.flow), "intent": Reflect.json(config.intent), "aspect": Reflect.json(config.aspect),
                    "timerSeconds": .int(config.timerSeconds), "displays": Reflect.json(config.displays),
                    "windows": Reflect.json(config.windows), "remembered": config.remembered.map(Reflect.rect) ?? .null,
                ],
                "steps": .array(steps),
            ]
            out[scenario.name + ".json"] = trace.data
        }
        return out
    }

    static let readme = """
    # SelectionMachine traces

    One file per scenario. `config` is the `MachineConfig` (rects in global AppKit points, bottom-left origin).
    `steps[i]` is the input sent and, after it, the machine's `state`, `cursor`, `liveRect`, `recordingMode` and the
    id of `cursorDisplay`. Enums are written `{"case": name, ...}` with labelled payloads under their labels and
    unlabelled ones as `value`/`value0`, `value1`. A `Drag` carries its `SelectionSpace`.
    `Modifiers` is `{"rawValue": n}` with shift = 1, option = 2, command = 4.

    """
}
