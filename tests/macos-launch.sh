#!/bin/bash
set -euo pipefail
bundle=$1
app="$bundle/Contents/MacOS/rustidian"
codesign --verify --strict "$bundle"
"$app" --version
root=$(mktemp -d)
export HOME="$root" XDG_CONFIG_HOME="$root/config" XDG_STATE_HOME="$root/state" XDG_DATA_HOME="$root/data"
export RUSTIDIAN_UI_PROBE="$root/probe.json" RUSTIDIAN_ELSEWHERE_ROOT="$root" RUSTIDIAN_PHASE_LOG="$root/phase.log"
unset RUSTIDIAN_DEFAULT_VAULT RUST_NOTES_DEFAULT_VAULT
launch() {
    local expected=$1
    shift
    rm -f "$root/probe.json"
    "$app" "$@" > "$root/app.log" 2>&1 &
    pid=$!
    for i in {1..60}; do
        kill -0 "$pid" || break
        if grep -Fq "\"tab:$expected\"" "$root/probe.json" 2>/dev/null; then
            echo "Opened $expected"
            kill "$pid"
            wait "$pid" || true
            return 0
        fi
        sleep 1
    done
    cat "$root/app.log"
    kill "$pid" || true
    return 1
}
launch Home.md
# macOS uses the native window frame and menu bar: the custom title bar
# (in-app File menu, drag region, window buttons) must not be drawn.
if grep -Eq '"(file-menu|window-title-drag|window:)' "$root/probe.json"; then
    echo "custom title bar rendered on macOS" >&2
    exit 1
fi
# With no interface font chosen the interface uses the system UI family.
if ! grep -q 'interface_font ' "$root/phase.log"; then
    echo "system UI font was not applied on macOS" >&2
    exit 1
fi
# The native File menu carries both actions with a live target; without them
# the app has no visible Open file… / Open folder… command on macOS.
if ! grep -Eq 'native_menu File/Open file.* action=openFile: target=RustidianFileMenuTarget$' "$root/phase.log"; then
    echo "native File → Open file… menu item is missing" >&2
    exit 1
fi
if ! grep -Eq 'native_menu File/Open folder.* action=openFolder: target=RustidianFileMenuTarget$' "$root/phase.log"; then
    echo "native File → Open folder… menu item is missing" >&2
    exit 1
fi
demo="$XDG_DATA_HOME/rustidian/demo-vault/Home.md"
cmp "$demo" "$bundle/Contents/Resources/demo-vault/Home.md"
printf 'Keep this edit\n' > "$demo"
launch Home.md
grep -Fxq 'Keep this edit' "$demo"
mkdir "$root/Notes"
printf '# First note\n\n[[Second]]\n' > "$root/Notes/Home.md"
printf '# Second\n' > "$root/Notes/Second.md"
"$app" --check-vault "$root/Notes" | grep 'notes=2 '
launch Second.md "$root/Notes/Second.md"
codesign --verify --strict "$bundle"
