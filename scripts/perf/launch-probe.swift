// Cold start and idle cost of a menu bar app, read from outside the app: no pixels, no input, no permission.
//   swiftc -O scripts/perf/launch-probe.swift -o build/perf/launch-probe
//   build/perf/launch-probe <App.app> [--idle <seconds>] [--settle <seconds>] [--env KEY=VALUE]... [--stderr <file>]
//
// Starts the app with `open -n -g` (a new instance, in the background) and measures, from just before `open`:
//   process_ms  until a process runs the app's executable;
//   tray_ms     until that process owns a status item (a window at the status-bar level, from the window list's
//               metadata: owner and level only, which needs no Screen Recording permission).
// With --idle, it then waits --settle seconds (default 5) and samples the process every second for --idle seconds:
// CPU time used (proc_pid_rusage), resident size and physical footprint (what Activity Monitor calls Memory).
// Prints one line `pid=… process_ms=… tray_ms=… idle_cpu_pct=… rss_mb=… footprint_mb=…` and leaves the app running:
// the caller stops it by that pid.
import AppKit
import CoreGraphics
import Darwin

func usage() -> Never {
    print("usage: launch-probe <App.app> [--idle <s>] [--settle <s>] [--env KEY=VALUE]... [--stderr <file>]")
    exit(64)
}

var args = Array(CommandLine.arguments.dropFirst())
guard let appArg = args.first else { usage() }
args.removeFirst()
let app = URL(fileURLWithPath: appArg).standardizedFileURL.resolvingSymlinksInPath()
var idle = 0.0, settle = 5.0, openArgs = ["-n", "-g"]
while !args.isEmpty {
    let flag = args.removeFirst()
    guard let value = args.first else { usage() }
    args.removeFirst()
    switch flag {
    case "--idle": idle = Double(value) ?? 0
    case "--settle": settle = Double(value) ?? 5
    case "--env": openArgs += ["--env", value]
    case "--stderr": openArgs += ["--stderr", value]
    default: usage()
    }
}
guard let bundle = Bundle(url: app), let executable = bundle.executableURL?.resolvingSymlinksInPath().path else {
    print("not an app: \(app.path)"); exit(66)
}

func now() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1e9 }

/// Every process running `path`.
func pids(running path: String) -> [pid_t] {
    let count = proc_listallpids(nil, 0)
    var all = [pid_t](repeating: 0, count: Int(count) + 64)
    let n = proc_listallpids(&all, Int32(all.count * MemoryLayout<pid_t>.size))
    var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
    return all.prefix(Int(max(n, 0))).filter { pid in
        pid > 0 && proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 && String(cString: buffer) == path
    }
}

/// Whether `pid` owns a window at the status-bar level (a menu bar item).
func hasStatusItem(_ pid: pid_t) -> Bool {
    guard let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] else { return false }
    let level = Int(CGWindowLevelForKey(.statusWindow))
    return list.contains { ($0[kCGWindowOwnerPID as String] as? Int) == Int(pid) && ($0[kCGWindowLayer as String] as? Int) == level }
}

struct Usage { var cpu: Double; var footprint: Double; var resident: Double }

func usage(of pid: pid_t) -> Usage? {
    var info = rusage_info_v4()
    let ok = withUnsafeMutablePointer(to: &info) { p in
        p.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
    }
    guard ok == 0 else { return nil }
    var timebase = mach_timebase_info_data_t()
    mach_timebase_info(&timebase)
    let ticks = Double(info.ri_user_time + info.ri_system_time) * Double(timebase.numer) / Double(timebase.denom)
    return Usage(cpu: ticks / 1e9, footprint: Double(info.ri_phys_footprint) / 1_048_576, resident: Double(info.ri_resident_size) / 1_048_576)
}

let before = Set(pids(running: executable))
let t0 = now()
let open = Process()
open.executableURL = URL(fileURLWithPath: "/usr/bin/open")
open.arguments = openArgs + [app.path]
try open.run()

var pid: pid_t = 0
var processAt = 0.0, trayAt = 0.0
while now() - t0 < 30 {
    if pid == 0, let p = pids(running: executable).first(where: { !before.contains($0) }) { pid = p; processAt = now() }
    if pid != 0, hasStatusItem(pid) { trayAt = now(); break }
    usleep(1000)
}
guard pid != 0 else { print("no process within 30 s"); exit(1) }
var line = "pid=\(pid) process_ms=\(String(format: "%.0f", (processAt - t0) * 1000))"
line += trayAt > 0 ? " tray_ms=\(String(format: "%.0f", (trayAt - t0) * 1000))" : " tray_ms=none"

if idle > 0 {
    Thread.sleep(forTimeInterval: settle)
    guard let start = usage(of: pid) else { print(line + " idle=process gone"); exit(1) }
    var resident: [Double] = [], footprint: [Double] = []
    let s0 = now()
    var last = start
    while now() - s0 < idle {
        Thread.sleep(forTimeInterval: 1)
        guard let u = usage(of: pid) else { break }
        last = u; resident.append(u.resident); footprint.append(u.footprint)
    }
    let seconds = now() - s0
    let mean = { (v: [Double]) in v.isEmpty ? 0 : v.reduce(0, +) / Double(v.count) }
    line += String(format: " idle_s=%.0f idle_cpu_s=%.3f idle_cpu_pct=%.3f rss_mb=%.1f rss_max_mb=%.1f footprint_mb=%.1f footprint_max_mb=%.1f",
                   seconds, last.cpu - start.cpu, (last.cpu - start.cpu) / seconds * 100, mean(resident), resident.max() ?? 0,
                   mean(footprint), footprint.max() ?? 0)
}
print(line)
