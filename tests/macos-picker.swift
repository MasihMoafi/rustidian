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
let script = try String(contentsOfFile: "src/choose.applescript", encoding: .utf8)
for (kind, target) in [("file", note), ("folder", root), ("file", nil)] {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
    process.arguments = ["-e", script, kind, "Open " + kind, root.path]
    let output = Pipe()
    process.standardOutput = output
    try process.run()
    Thread.sleep(forTimeInterval: 2)
    print("Active:", NSWorkspace.shared.frontmostApplication?.localizedName ?? "none")
    if let target {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(target.path, forType: .string)
        key(5, [.maskCommand, .maskShift])
        key(9, .maskCommand)
        Thread.sleep(forTimeInterval: 1.5)
        key(36)
        key(36)
    } else {
        key(53)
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
