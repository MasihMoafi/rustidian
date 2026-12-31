#!/usr/bin/env bash
# Exercise the actual installed snap on a disposable GitHub-hosted worker only.
set -euo pipefail
[[ ${RUNNER_ENVIRONMENT:-} == github-hosted && ${GITHUB_ACTIONS:-} == true ]] || exit 2
unset RUSTIDIAN_DEFAULT_VAULT RUST_NOTES_DEFAULT_VAULT WAYLAND_DISPLAY
export LIBGL_ALWAYS_SOFTWARE=1
profile="$HOME/snap/rustidian"
note_path() { find "$profile" -type f -path '*/rustidian/demo-vault/Home.md' -print -quit; }
if [[ -d "$profile" && -n "$(note_path)" ]]; then
  echo 'Expected an unused Snap profile.' >&2
  exit 2
fi
cd "$HOME"
launch() {
  local log="$RUNNER_TEMP/rustidian-$1.log" pid
  snap run rustidian >"$log" 2>&1 &
  pid=$!
  if ! timeout 30 xdotool search --sync --onlyvisible --name 'Home .*demo-vault .*Rustidian'; then
    cat "$log" >&2
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    exit 1
  fi
  kill "$pid"
  wait "$pid" || true
}
launch first
note=$(note_path)
test -w "$note"
cmp "$note" /snap/rustidian/current/share/rustidian/demo-vault/Home.md
printf '\nKeep this practice note edit\n' >> "$note"
launch reopen
grep -Fxq 'Keep this practice note edit' "$note"
echo 'The Snap opened the bundled notebook and kept the edit.'
