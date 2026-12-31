# Verifying Rustidian behavior

Rustidian is a native GUI application. A behavior check counts when it
drives real input through the real window and inspects both the visible
result and the saved bytes or state. A source-code search, a probe
rectangle by itself, or a passed unit test is not enough for a UI claim.

## Fast checks

Run these first; stop at the first failure:

```sh
cargo fmt --all -- --check
python3 -m compileall -q scripts tests
python3 scripts/lint-packaging.py
```

The packaging lint also checks workflow pins, package inputs and public
hygiene. Compilation, Clippy and tests are heavier:

```sh
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets --no-fail-fast
```

Use the pinned toolchain in `rust-toolchain.toml`. The Linux system
packages and GUI-test dependencies are the ones installed by
`.github/workflows/native.yml` and `.github/workflows/ux.yml`; the
devcontainer in `.devcontainer/` carries the same tools.

## Native GUI harness

`tests/gui_smoke.py` is the authoritative GUI harness. It:

- copies `demo-vault/` into a fresh temporary `Test Vault`;
- starts a private Xvfb display;
- points the XDG config, state and data homes at temporary folders;
- unsets the default-vault variable and sets the UI-probe path;
- launches an explicitly selected executable with that disposable vault;
- writes evidence under `reports/` or the directory passed with
  `--report-dir`.

Never point the harness or a manual drive at a real user vault, profile
or open window. Never test a debug build as proof of release behavior.
A release claim belongs to the exact optimized binary whose SHA-256 is
reported.

Run one focused section:

```sh
python3 tests/gui_smoke.py \
  --binary target/release/rustidian \
  --section undo
```

Useful sections include:

- `undo` — real editing input, Undo/Redo and exact saved bytes;
- `view-modes` — Source, Live preview and Reading behavior;
- `quick-ranking` — Ctrl+O ordering, aliases and outside files;
- `file-toolbar` — explorer expansion, collapse and folder opening;
- `table-edit`, `table-resize` and `table-select` — table workflows;
- `sidebar-plugin` — build the [word-count panel](SIDEBAR_PLUGIN.md) into `reports/word-count-panel` and check its installation, input, saved enable state, restart and removal. The desktop workflow stages the example when this section is selected.
- `palettes`, `custom-theme` and `font-controls` — visible appearance controls;
- `css-reader` — native font and layout changes, a grid selected by note frontmatter, animation and reduced motion, task edits, restart and native recovery. Use a runner with Chrome, Chromium or Brave installed.
- `home-note` — the configurable home note through Settings, the ribbon, Ctrl+Alt+H and the command palette;
- `read-aloud` and `voice-account` — audio UI using safe test doubles;
- `file-move` — moving notes while links and tabs stay correct;
- `workspaces` and `recovery` — persisted state and conflict recovery.

`--section all` is broad and slow. Prefer the smallest section that
covers the changed behavior, then add neighboring sections when the
change crosses a boundary.

## Evidence standard

A passing harness run should leave or print:

- the selected binary's SHA-256;
- the section name and exit status;
- `gui-<section>-results.json` summaries;
- screenshots and matching `*-controls.json` where appearance matters;
- exact note bytes, `vault.diff` or saved state where mutation matters;
- application and Xvfb logs on failure.

Open and inspect screenshots before making a visual claim. Report the
binary hash with the claim. If a check cannot run, report the missing
precondition instead of substituting a weaker proof.

## Adding or changing a GUI check

Add a `*_checks` function beside its siblings in `tests/gui_smoke.py`,
wire a `--section` choice and dispatch block, and keep the section in
the `all` list. Use existing helpers for opening notes, commands, key
input, Unicode paste, probe rectangles, screenshots and title waits.
Prefer stable UI-probe names such as `editor`, `dialog-input-focused`,
`quick-open:<path>`, `command:<name>` and `view-mode:<mode>` over
coordinates.

Run a new or changed check locally against an existing binary before
spending a CI round. Running an existing CI-built binary is not a local
Rust build. Do not weaken a failing check to make it pass.

## GitHub Actions

Push the work branch, then run the quick native gate manually when it
does not trigger automatically:

```sh
gh workflow run native.yml --ref BRANCH
```

For selected native GUI sections without packaging:

```sh
gh workflow run ux.yml --ref BRANCH \
  -f gui_only=true \
  -f sections="undo quick-ranking"
```

For release candidates, follow `docs/RELEASING.md`; it owns the full
optimized-build, package, preflight and publication sequence.

## Coverage claims

`docs/PARITY.md` owns Obsidian coverage and known gaps. Update it when
behavior changes, and cite the checks performed. Do not turn one passing
workflow into a claim of complete Obsidian parity, whole-application
speed, or support for an untested platform.
