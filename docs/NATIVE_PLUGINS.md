# Native feature packages

Drawboard, Agent, Speech to Text and Read Aloud run in separate executables.
The host owns vault files, saves, settings and the narrow UI adapters. Drawing
and terminal surfaces cross the process boundary as native egui meshes and input;
speech services exchange commands and playback/transcription status. These are
native Rust packages, not Obsidian JavaScript extensions.

## Install, update and roll back

The Linux bundle contains optional packages in `plugins/`. Choose **Install**
under **Settings → Plugins** to activate a bundled package. A host with no
installed packages does not load their contributions.

Use **…** beside a plugin to check its full version or uninstall it.
When the two versions differ, **Use bundled version** switches to the
version shipped with the app. Check the target version before switching,
especially if you installed a newer package separately. Finish active work and disable
the plugin first. Enable it again when ready to use the selected version.

For a separate package, extract the archive and open **Settings → Plugins →
Install from folder**. Browse to the folder containing `plugin.json` or paste
its path. Check the name and version. Choose **Trust and install** only for
code you trust. A package runs with the same permissions as your account.
Disable a running plugin before updating it. Updating a disabled plugin leaves
it disabled.

You can also install from a terminal with this command.

```sh
rustidian --install-plugin /path/to/extracted/package
```

The folder contains `plugin.json` and its executable. Installation validates the
platform and protocol and checks that the executable can start before selecting
its version. Versions are immutable: different executable bytes require a new
version. Installing an older package selects that version again without
rebuilding the host. Existing processes pick up a changed package path on their
next request.

Installed packages live under `$XDG_DATA_HOME/rustidian/plugins/` (normally
`~/.local/share/rustidian/plugins/`). Each package has a `versions/` directory
and an atomic `active` version pointer. Failed activation leaves the previous
version selected. Uninstall removes executable versions while retaining notes,
configuration and local drawing artwork. Disable retains the installed package.

The bundled features use `drawing`, `agent`, `dictation` and `read-aloud`.
The optional `sidebar` slot accepts one separately installed Rust panel.
See [Build a Rust sidebar panel](SIDEBAR_PLUGIN.md) for the programming
interface, example and limits. Executable packages run with your account's
permissions.

## Build and verification

`cargo build --locked --release --bins` builds the host and each service.
`scripts/package-plugin.py` stages one versioned package; `package-linux.py`
and `package-deb.py` include adjacent `plugins/` packages when present.
The external-plugin workflow runs compilation remotely and exercises actual
installation, rejected updates, rollback, native drawing, terminal interaction,
online dictation and speech playback with disposable profiles and test services.
Test speech providers do not download or run inference models.

Protocol 3 transfers texture patches as losslessly compressed premultiplied RGBA,
with a 32 MiB encoded-message limit and a 64 MiB total decoded-texture limit
per frame. High-zoom font atlases therefore do not expand into JSON pixel arrays.

Drawing failure exposes a restart control and keeps the host-owned saved
note unchanged. Service requests have bounded response deadlines. Normal
unload closes the service and cancels its owned work.
