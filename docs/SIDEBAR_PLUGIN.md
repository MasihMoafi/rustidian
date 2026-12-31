# Build a Rust sidebar panel

If you already have a Rust function, the shortest path is a small form that calls it when you click a button. [Word count](../examples/word_count_panel.rs) is a complete example. Replace `count_words` with your own calculation and change the input and result widgets to fit. You can build and distribute the panel separately from the host.

The example targets Linux on x86-64. Use a Rustidian build that supports **Custom panel**. Released version 0.1.16 predates this feature. During development, build the host and example from the same checkout so they agree on the drawing protocol.

## Run the example

Start at the repository root with the [build prerequisites](../CONTRIBUTING.md) installed.

1. If your installed Rustidian predates the sidebar feature, build a compatible host once.

   ```sh
   cargo build --locked --release --bin rustidian
   ```

2. Build the example and package it in its own folder.

   ```sh
   cargo build --locked --release --features sidebar-sdk --example word_count_panel
   python3 scripts/package-plugin.py \
     --binary target/release/examples/word_count_panel \
     --id sidebar --version 1.0.0 --output target/word-count-panel
   ```

3. Open a copy of the demo notebook in your compatible host. From a source build, run `./target/release/rustidian ./demo-vault`. In **Settings → Plugins → Install from folder**, choose `target/word-count-panel`. Check the executable and version before choosing **Trust and install**. Only install programs you trust. Even the installation check runs the executable with your account’s permissions.

4. Close Settings. Click **Custom panel** in the tab strip. Type `red green blue` and click **Count**. You should see **3 words**. Replace the input with `one` and press **Enter**. You should see **1 word**.

## Programming interface

Use the [sidebar module](../src/sidebar.rs) with the `sidebar-sdk` feature. Run `cargo doc --locked --no-deps --features sidebar-sdk --lib` to generate the reference at `target/doc/rustidian/sidebar/index.html`.

| Entry point | What it does |
| --- | --- |
| `rustidian::sidebar::run(draw)` | Takes a mutable closure with one `&mut egui::Ui` argument. Call it once from `main`. It handles startup, version negotiation, input, painting and shutdown. Returns `Result<(), String>`. |
| `rustidian::sidebar::egui` | Re-exports the host's widget toolkit. Use it for text fields, buttons, tables, scrolling and other controls. |
| `rustidian::sidebar::probe(&response, name)` | Optional. Marks a control for the desktop test harness. Use fixed labels or synthetic results. Keep user text out of probe names. |

Keep backend state outside the draw closure and capture it with `move`. The app can draw many times per second. A click should start the calculation once.

```rust
use rustidian::sidebar::{egui, run};

fn main() -> Result<(), String> {
    let mut input = String::new();
    let mut count = None;
    run(move |ui| {
        if ui.add(egui::TextEdit::singleline(&mut input)).changed() {
            count = None;
        }
        if ui.button("Count").clicked() {
            count = Some(input.split_whitespace().count());
        }
        if let Some(value) = count {
            ui.label(value.to_string());
        }
    })
}
```

For slow work, send the input to a worker and read the result with a nonblocking channel. Pass a clone of `ui.ctx()` to the worker and call `request_repaint()` when it finishes. The host stops waiting for a frame after two seconds. Use `eprintln!` for diagnostics because the frame protocol owns standard input and output.

## Package your own backend

Use the example as a Cargo target in a checkout, alongside the repository's patched egui dependencies. If your backend is another crate, add it as a dependency for the example and refresh the lockfile. You only need to redistribute the panel folder, including its executable, `plugin.json`, and applicable license notices. The host launches the executable for you.

- **One active panel.** The package identifier is `sidebar`. Give every build with changed executable bytes a new version. Disable the active panel before installing a replacement. See [updates and rollback](NATIVE_PLUGINS.md#install-update-and-roll-back).
- **Lifetime.** Closing and reopening the sidebar keeps the panel's state during the session. Disabling it, changing vaults or quitting ends its process. Store any durable state yourself.
- **Access.** This interface sends panel input and styling. It provides no note text, vault path, selection or note-editing callback. A separate process still has your operating system permissions. This is a Rust interface, independent of Obsidian’s JavaScript plugin system.
- **Recovery.** If the program fails, use **Restart panel** or disable it from Settings. Uninstall removes all versions for the sidebar slot. The [desktop check](VERIFYING.md#native-gui-harness) is called `sidebar-plugin`.
