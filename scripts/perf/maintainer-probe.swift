// The latency and CPU probes only the maintainer may run (docs/perf-report.md, "Maintainer measures"): they press real
// global shortcuts and the app captures and records the real screen. Agents never run this (spec #64, permission rules).
//   swiftc -O scripts/perf/maintainer-probe.swift -o build/perf/maintainer-probe
//   build/perf/maintainer-probe overlay <App.app> <key code> <modifiers>   shortcut press -> capture overlay on screen
//   build/perf/maintainer-probe card <App.app> <key code> <modifiers>      shortcut press -> Quick Access card on screen
//   build/perf/maintainer-probe cpu <App.app> <seconds>                    the running app's CPU and memory over <seconds>
// <modifiers> is a list of ctrl, shift, option, command joined by "+", for example ctrl+shift.
//
// The app must already run. The probe posts the shortcut as key events (the terminal running it needs Accessibility in
// System Settings > Privacy & Security), then watches the window list's metadata (owner, level, bounds, on-screen; no
// pixels) for the app's first new window on screen:
//   overlay: a window that covers a whole display (the selection overlay); Escape is posted afterwards to cancel it.
//   card:    a window smaller than 900 x 900 points (the card); use the full-display capture shortcut, so the capture
//            needs no selection, and let the card time out.
// "On screen" is when the window server shows the window, a little before its first frame is composited; the same
// probe runs against both apps, so the comparison holds. Prints one line with the milliseconds.
import AppKit
import CoreGraphics
import Darwin

func fail(_ s: String) -> Never { print(s); exit(64) }
let args = Array(CommandLine.arguments.dropFirst())
guard args.count >= 3 else { fail("usage: maintainer-probe overlay|card <App.app> <key code> <mods> | cpu <App.app> <seconds>") }
let app = URL(fileURLWithPath: args[1]).standardizedFileURL.resolvingSymlinksInPath()
guard let executable = Bundle(url: app)?.executableURL?.resolvingSymlinksInPath().path else { fail("not an app: \(app.path)") }

func now() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1e9 }

func pid(running path: String) -> pid_t? {
    let count = proc_listallpids(nil, 0)
    var all = [pid_t](repeating: 0, count: Int(count) + 64)
    let n = proc_listallpids(&all, Int32(all.count * MemoryLayout<pid_t>.size))
    var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
    return all.prefix(Int(max(n, 0))).first { p in
        p > 0 && proc_pidpath(p, &buffer, UInt32(buffer.count)) > 0 && String(cString: buffer) == path
    }
}
guard let target = pid(running: executable) else { fail("\(executable) is not running: start the app first") }

struct Window { var number: Int; var bounds: CGRect }
func onScreenWindows(of pid: pid_t) -> [Window] {
    guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] else { return [] }
    return list.compactMap { w in
        guard (w[kCGWindowOwnerPID as String] as? Int) == Int(pid), let n = w[kCGWindowNumber as String] as? Int,
              let b = w[kCGWindowBounds as String] as? [String: CGFloat] else { return nil }
        return Window(number: n, bounds: CGRect(x: b["X"] ?? 0, y: b["Y"] ?? 0, width: b["Width"] ?? 0, height: b["Height"] ?? 0))
    }
}

func press(_ code: CGKeyCode, _ flags: CGEventFlags) {
    let source = CGEventSource(stateID: .hidSystemState)
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        e?.flags = flags
        e?.post(tap: .cghidEventTap)
    }
}

func flags(_ text: String) -> CGEventFlags {
    var f: CGEventFlags = []
    for part in text.lowercased().split(separator: "+") {
        switch part {
        case "ctrl", "control": f.insert(.maskControl)
        case "shift": f.insert(.maskShift)
        case "option", "alt": f.insert(.maskAlternate)
        case "command", "cmd": f.insert(.maskCommand)
        default: fail("unknown modifier \(part)")
        }
    }
    return f
}

switch args[0] {
case "overlay", "card":
    guard args.count >= 4, let code = UInt16(args[2]) else { fail("usage: maintainer-probe \(args[0]) <App.app> <key code> <mods>") }
    let displays = NSScreen.screens.map { s -> CGSize in s.frame.size }
    let before = Set(onScreenWindows(of: target).map(\.number))
    let t0 = now()
    press(CGKeyCode(code), flags(args[3]))
    var found: Double?
    while now() - t0 < 10 {
        let fresh = onScreenWindows(of: target).filter { !before.contains($0.number) }
        let hit = fresh.contains { w in
            args[0] == "overlay" ? displays.contains { abs($0.width - w.bounds.width) < 1 && abs($0.height - w.bounds.height) < 1 }
                : w.bounds.width < 900 && w.bounds.height < 900 && w.bounds.width > 40
        }
        if hit { found = now(); break }
        usleep(500)
    }
    if args[0] == "overlay" { usleep(500_000); press(53, []) }  // Escape cancels the overlay.
    if let found { print("\(args[0])_ms=\(String(format: "%.1f", (found - t0) * 1000)) pid=\(target)") } else { print("\(args[0])_ms=none pid=\(target)"); exit(1) }
case "cpu":
    guard let seconds = Double(args[2]) else { fail("usage: maintainer-probe cpu <App.app> <seconds>") }
    func sample() -> (cpu: Double, footprint: Double)? {
        var info = rusage_info_v4()
        let ok = withUnsafeMutablePointer(to: &info) { p in
            p.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(target, RUSAGE_INFO_V4, $0) }
        }
        guard ok == 0 else { return nil }
        var tb = mach_timebase_info_data_t(); mach_timebase_info(&tb)
        return (Double(info.ri_user_time + info.ri_system_time) * Double(tb.numer) / Double(tb.denom) / 1e9, Double(info.ri_phys_footprint) / 1_048_576)
    }
    guard let a = sample() else { fail("cannot read pid \(target)") }
    let t0 = now()
    var peak = a.footprint
    while now() - t0 < seconds { Thread.sleep(forTimeInterval: 1); if let s = sample() { peak = max(peak, s.footprint) } }
    guard let b = sample() else { fail("pid \(target) went away") }
    let wall = now() - t0
    print(String(format: "cpu_s=%.2f cpu_pct=%.1f seconds=%.0f footprint_mb=%.0f footprint_max_mb=%.0f pid=%d", b.cpu - a.cpu, (b.cpu - a.cpu) / wall * 100, wall, b.footprint, peak, target))
default:
    fail("unknown probe \(args[0])")
}
