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

func secondApp(excluding launcher: pid_t?) -> NSRunningApplication? {
    if let other = NSWorkspace.shared.runningApplications.first(where: {
        $0.activationPolicy == .regular && $0.processIdentifier != launcher
    }) {
        return other
    }
    let url = URL(fileURLWithPath: "/System/Applications/TextEdit.app")
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.activates = false
    var launched: NSRunningApplication?
    var finished = false
    NSWorkspace.shared.openApplication(at: url, configuration: configuration) { app, _ in
        launched = app
        finished = true
    }
    let deadline = Date().addingTimeInterval(15)
    while !finished && Date() < deadline {
        RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    }
    return launched
}

// Switching to another app while the picker starts must leave that app in
// front: the helper stops retrying instead of pulling the panel over it.
let launcher = NSWorkspace.shared.frontmostApplication?.processIdentifier
guard let other = secondApp(excluding: launcher) else {
    print("No second app is available to switch to")
    exit(1)
}
let switching = Process()
switching.executableURL = helper
switching.arguments = ["file", "Open file", root.path]
try switching.run()
// Let the helper record the launching app before switching away, while the
// panel is still starting up.
Thread.sleep(forTimeInterval: 0.5)
other.activate(options: [.activateAllWindows])
let switchedAt = Date()
var stoleFocus = false
while Date().timeIntervalSince(switchedAt) < 2.5 {
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    if NSWorkspace.shared.frontmostApplication?.processIdentifier == switching.processIdentifier {
        stoleFocus = true
        break
    }
}
if switching.isRunning { switching.terminate() }
if stoleFocus {
    print("The picker pulled focus back from", other.localizedName ?? "another app")
    exit(1)
}
print("Verified switching apps during picker startup leaves", other.localizedName ?? "the other app", "in front")
