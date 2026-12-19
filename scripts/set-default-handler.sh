#!/usr/bin/env bash
# Register Rustidian as the macOS LaunchServices default handler for its URL schemes.
# Usage: scripts/set-default-handler.sh [path/to/Rustidian.app]
set -euo pipefail

app=${1:-/Applications/Rustidian.app}
if [[ ! -d "$app" ]]; then
    echo "Rustidian.app not found: $app" >&2
    exit 1
fi

plist="$app/Contents/Info.plist"
bundle_id=$(plutil -extract CFBundleIdentifier raw -o - "$plist")
schemes=()
while IFS= read -r scheme; do
    schemes+=("$scheme")
done < <(plutil -extract CFBundleURLTypes.0.CFBundleURLSchemes json -o - "$plist" \
    | python3 -c 'import json, sys; [print(s) for s in json.load(sys.stdin)]')
if [[ ${#schemes[@]} -eq 0 ]]; then
    echo "No CFBundleURLTypes schemes in $plist" >&2
    exit 1
fi

swift - "$bundle_id" "${schemes[@]}" <<'SWIFT'
import Foundation
import CoreServices

let arguments = CommandLine.arguments
let bundleID = arguments[1]
var failed = false
for scheme in arguments.dropFirst(2) {
    let status = LSSetDefaultHandlerForURLScheme(scheme as CFString, bundleID as CFString)
    if status != noErr {
        FileHandle.standardError.write("failed to set \(scheme) -> \(bundleID): OSStatus \(status)\n".data(using: .utf8)!)
        failed = true
    }
}
exit(failed ? 1 : 0)
SWIFT

sleep 2
lsregister="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
"$lsregister" -f "$app"
"$lsregister" -r -domain local -domain system -domain user
sleep 1

swift - "$bundle_id" "${schemes[@]}" <<'SWIFT'
import AppKit

let arguments = CommandLine.arguments
let bundleID = arguments[1]
var failed = false
for scheme in arguments.dropFirst(2) {
    guard let url = URL(string: "\(scheme)://"), let app = NSWorkspace.shared.urlForApplication(toOpen: url) else {
        FileHandle.standardError.write("no handler resolved for \(scheme)://\n".data(using: .utf8)!)
        failed = true
        continue
    }
    let resolved = Bundle(url: app)?.bundleIdentifier ?? ""
    print("\(scheme):// -> \(app.path) (\(resolved))")
    if resolved != bundleID {
        FileHandle.standardError.write("expected \(bundleID) for \(scheme)://\n".data(using: .utf8)!)
        failed = true
    }
}
exit(failed ? 1 : 0)
SWIFT
