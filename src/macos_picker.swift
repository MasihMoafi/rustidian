// Run AppKit on its own main thread so the editor can keep repainting.
import AppKit

// Remember which app launched the helper before the panel is created, so a
// later switch to another app can be told apart from a slow first activation.
// The Rustidian app passes its own process id; a direct launch falls back to
// the app that is frontmost when the helper starts.
let launcher = ProcessInfo.processInfo.environment["RUSTIDIAN_PICKER_LAUNCHER_PID"]
    .flatMap { pid_t($0) } ?? NSWorkspace.shared.frontmostApplication?.processIdentifier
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
// retry for at most two seconds while the launching app stays in front. If
// another app comes in front of the launching app, the user has switched
// away: stop so the panel never comes over that app. The deprecated
// activate(ignoringOtherApps:) call stays alongside the macOS 14 API because
// macOS 15 still grants it where the newer call is refused.
var switchedAway = false
let observer = NSWorkspace.shared.notificationCenter.addObserver(
    forName: NSWorkspace.didActivateApplicationNotification,
    object: nil,
    queue: .main
) { notification in
    guard let activated = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else {
        return
    }
    if activated.processIdentifier != ownPid && activated.processIdentifier != launcher {
        switchedAway = true
    }
}
var deadline: TimeInterval?
func takeFocus() {
    if app.isActive && panel.isKeyWindow {
        return
    }
    if switchedAway {
        return
    }
    let now = ProcessInfo.processInfo.systemUptime
    let limit = deadline ?? now + 2
    deadline = limit
    guard now < limit else { return }
    guard let frontmost = NSWorkspace.shared.frontmostApplication?.processIdentifier else {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { takeFocus() }
        return
    }
    if frontmost != ownPid && frontmost != launcher {
        return
    }
    NSRunningApplication.current.activate(options: [.activateAllWindows])
    if #available(macOS 14.0, *) {
        app.activate()
    }
    app.activate(ignoringOtherApps: true)
    panel.makeKeyAndOrderFront(nil)
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { takeFocus() }
}
DispatchQueue.main.async { takeFocus() }
if panel.runModal() == .OK, let url = panel.url {
    print(url.path)
}
