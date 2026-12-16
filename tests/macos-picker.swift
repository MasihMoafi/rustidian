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
    Thread.sleep(forTimeInterval: 2)
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == process.processIdentifier else {
        process.terminate()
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
    for _ in 0..<30 where process.isRunning { Thread.sleep(forTimeInterval: 0.1) }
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
