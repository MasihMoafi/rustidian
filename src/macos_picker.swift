// Run AppKit on its own main thread so the editor can keep repainting.
import AppKit

// Remember which app launched the helper before the panel is created, so a
// later switch to another app can be told apart from a slow first activation.
let launcher = NSWorkspace.shared.frontmostApplication?.processIdentifier
let ownPid = ProcessInfo.processInfo.processIdentifier

let args = CommandLine.arguments
guard args.count == 3 || args.count == 4, ["file", "folder"].contains(args[1]) else {
    exit(2)
}
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let panel = NSOpenPanel()
panel.title = args[2]
panel.canChooseFiles = args[1] == "file"
panel.canChooseDirectories = args[1] == "folder"
panel.allowsMultipleSelection = false
if args.count == 4 {
    panel.directoryURL = URL(fileURLWithPath: args[3], isDirectory: true)
}
// A helper launched by the app starts in the background. Asking to activate
// before the panel is on screen can be dropped, leaving the panel visible but
// inactive with its Open button disabled; activate once the panel is up and
// retry for at most one second. Once the helper has been active, or another
// app comes in front of the launching app, the user has switched away: stop
// so the panel never comes over that app.
var attempts = 0
var becameActive = false
var deadline: Date?
func takeFocus() {
    if app.isActive && panel.isKeyWindow {
        return
    }
    let frontmost = NSWorkspace.shared.frontmostApplication?.processIdentifier
    if frontmost == ownPid {
        becameActive = true
    } else if becameActive || (frontmost != nil && launcher != nil && frontmost != launcher) {
        return
    }
    let limit = deadline ?? Date().addingTimeInterval(1)
    deadline = limit
    guard Date() < limit else { return }
    attempts += 1
    NSRunningApplication.current.activate(options: [.activateAllWindows])
    if #available(macOS 14.0, *) {
        app.activate()
    } else {
        app.activate(ignoringOtherApps: true)
    }
    panel.makeKeyAndOrderFront(nil)
    if attempts == 1 {
        panel.orderFrontRegardless()
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { takeFocus() }
}
DispatchQueue.main.async { takeFocus() }
if panel.runModal() == .OK, let url = panel.url {
    print(url.path)
}
