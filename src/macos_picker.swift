// Run AppKit on its own main thread so the editor can keep repainting.
import AppKit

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
// re-assert until it is the key window.
var attempts = 0
func takeFocus() {
    if app.isActive && panel.isKeyWindow {
        return
    }
    guard attempts < 100 else { return }
    attempts += 1
    NSRunningApplication.current.activate(options: [.activateAllWindows])
    if #available(macOS 14.0, *) {
        app.activate()
    } else {
        app.activate(ignoringOtherApps: true)
    }
    panel.makeKeyAndOrderFront(nil)
    panel.orderFrontRegardless()
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { takeFocus() }
}
DispatchQueue.main.async { takeFocus() }
if panel.runModal() == .OK, let url = panel.url {
    print(url.path)
}
