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
# macOS keeps the in-app File menu until the native File menu replacement
# lands: the custom title bar with its File menu is drawn on every platform.
if ! grep -q '"file-menu"' "$root/probe.json"; then
    echo "in-app File menu was not rendered on macOS" >&2
    exit 1
fi
# With no interface font chosen the interface uses the system UI family.
if ! grep -Eq 'interface_font \.' "$root/phase.log"; then
    echo "system UI font was not applied on macOS" >&2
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
