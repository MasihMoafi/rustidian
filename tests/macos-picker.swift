// Exercise the standard chooser on a disposable macOS runner.
import AppKit

func key(_ code: CGKeyCode, _ flags: CGEventFlags = []) {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        event.flags = flags
        event.post(tap: .cghidEventTap)
    }
    Thread.sleep(forTimeInterval: 0.4)
}

guard CGPreflightPostEventAccess() else {
    print("This runner cannot send keyboard events to the system chooser")
    exit(77)
}
let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
defer { try? FileManager.default.removeItem(at: root) }
let note = root.appendingPathComponent("Sample note.md")
try Data("hello".utf8).write(to: note)
let helper = URL(fileURLWithPath: CommandLine.arguments[1])
for (kind, target) in [("file", note), ("folder", root), ("file", nil)] {
    let process = Process()
    process.executableURL = helper
    process.arguments = [kind, "Open " + kind, root.path]
    let output = Pipe()
    process.standardOutput = output
    try process.run()
    let deadline = Date().addingTimeInterval(20)
    let started = Date()
    while process.isRunning && Date() < deadline {
        if NSWorkspace.shared.frontmostApplication?.processIdentifier == process.processIdentifier {
            break
        }
        RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    }
    print("Chooser focus wait in seconds:", Date().timeIntervalSince(started))
    // AppKit still needs to populate the directory after activating the panel.
    Thread.sleep(forTimeInterval: 1.5)
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == process.processIdentifier else {
        print("Frontmost:", NSWorkspace.shared.frontmostApplication?.localizedName ?? "none")
        if process.isRunning { process.terminate() }
        print("The open panel did not take focus")
        exit(1)
    }
    let capture = Process()
    capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    capture.arguments = ["-x", "panel-" + (target == nil ? "cancel" : kind) + ".png"]
    try capture.run()
    capture.waitUntilExit()
    if target == nil {
        key(53) // Escape
    } else {
        if kind == "file" { key(124) } // Right moves from the current folder into its only file.
        key(36) // Return accepts the selection or current directory.
    }
    for _ in 0..<120 where process.isRunning { Thread.sleep(forTimeInterval: 0.1) }
    if process.isRunning {
        let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
        for window in windows ?? [] where window[kCGWindowLayer as String] as? Int == 0 {
            print(window[kCGWindowOwnerName as String] ?? "", window[kCGWindowName as String] ?? "")
        }
        process.terminate()
        print("Chooser did not respond for " + kind)
        exit(1)
    }
    let path = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        .trimmingCharacters(in: .newlines)
    precondition(process.terminationStatus == 0)
    if let target {
        precondition(URL(fileURLWithPath: path).resolvingSymlinksInPath().path == target.resolvingSymlinksInPath().path)
    } else {
        precondition(path.isEmpty)
    }
    print("Verified", kind, target == nil ? "cancellation" : "selection")
}

func waitUntilFrontmost(_ app: NSRunningApplication, seconds: TimeInterval) -> Bool {
    let deadline = Date().addingTimeInterval(seconds)
    repeat {
        if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
            return true
        }
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    } while Date() < deadline
    return false
}

func pickerWindowOver(_ appPid: pid_t, pickerPid: pid_t) -> Bool {
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    var pickerIndex: Int?
    var appIndex: Int?
    for (index, window) in windows.enumerated() {
        // Only normal-layer windows stack against each other; the panel's
        // helper window at layer 8 always sorts above every normal window.
        guard (window[kCGWindowLayer as String] as? Int) == 0 else { continue }
        let owner = window[kCGWindowOwnerPID as String] as? pid_t ?? 0
        if owner == pickerPid && pickerIndex == nil { pickerIndex = index }
        if owner == appPid && appIndex == nil { appIndex = index }
    }
    guard let pickerIndex, let appIndex else { return false }
    return pickerIndex < appIndex
}

func secondApp(excluding launcher: pid_t?) -> (NSRunningApplication, Bool)? {
    if let other = NSWorkspace.shared.runningApplications.first(where: {
        $0.activationPolicy == .regular && $0.processIdentifier != launcher && $0.isFinishedLaunching
    }) {
        return (other, false)
    }
    let url = URL(fileURLWithPath: "/System/Applications/TextEdit.app")
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.activates = false
    var launched: NSRunningApplication?
    var finished = false
    NSWorkspace.shared.openApplication(at: url, configuration: configuration) { app, _ in
        DispatchQueue.main.async {
            launched = app
            finished = true
        }
    }
    let deadline = Date().addingTimeInterval(15)
    while !finished && Date() < deadline {
        RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    }
    guard let launched else { return nil }
    let launchDeadline = Date().addingTimeInterval(10)
    while !launched.isFinishedLaunching && Date() < launchDeadline {
        RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    }
    return (launched, true)
}

// Switching to another app while the picker starts must leave that app in
// front: the helper stops retrying instead of pulling the panel over it.
RunLoop.current.run(until: Date().addingTimeInterval(0.5))
guard let launcher = NSWorkspace.shared.runningApplications.first(where: {
    $0.activationPolicy == .regular && !$0.isTerminated
}) else {
    print("No app is available to launch the picker from")
    exit(1)
}
guard let picked = secondApp(excluding: launcher.processIdentifier) else {
    print("No second app is available to switch to")
    exit(1)
}
let other = picked.0
let launchedByTest = picked.1
// The previous panel can still be relinquishing focus. Establish the
// launcher before starting the picker, then never intervene in the switch.
let setupDeadline = Date().addingTimeInterval(10)
repeat {
    launcher.activate(options: [.activateAllWindows])
    if waitUntilFrontmost(launcher, seconds: 0.5) { break }
} while !launcher.isTerminated && Date() < setupDeadline
guard NSWorkspace.shared.frontmostApplication?.processIdentifier == launcher.processIdentifier else {
    if launchedByTest { other.terminate() }
    print("Could not bring", launcher.localizedName ?? "the launcher", "to the front")
    exit(1)
}
let switching = Process()
switching.executableURL = helper
switching.arguments = ["file", "Open file", root.path]
var environment = ProcessInfo.processInfo.environment
environment["RUSTIDIAN_PICKER_LAUNCHER_PID"] = String(launcher.processIdentifier)
switching.environment = environment
try switching.run()
other.activate(options: [.activateAllWindows])
// Confirm the switch first: a failed switch is not a picker focus steal.
guard waitUntilFrontmost(other, seconds: 5) else {
    if switching.isRunning { switching.terminate() }
    if launchedByTest { other.terminate() }
    print("Could not switch to", other.localizedName ?? "another app")
    exit(1)
}
let switchedAt = Date()
var stoleFocus = false
while Date().timeIntervalSince(switchedAt) < 2.5 {
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    if NSWorkspace.shared.frontmostApplication?.processIdentifier == switching.processIdentifier
        || pickerWindowOver(other.processIdentifier, pickerPid: switching.processIdentifier) {
        stoleFocus = true
        break
    }
}
if switching.isRunning { switching.terminate() }
if launchedByTest { other.terminate() }
if stoleFocus {
    print("The picker pulled focus back from", other.localizedName ?? "another app")
    exit(1)
}
print("Verified switching apps during picker startup leaves", other.localizedName ?? "the other app", "in front")
