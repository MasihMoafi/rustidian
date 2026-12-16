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
app.activate(ignoringOtherApps: true)
if panel.runModal() == .OK, let url = panel.url {
    print(url.path)
}
