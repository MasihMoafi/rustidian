<div align="center">

<table>
  <tr>
    <td align="center"><img src="docs/brand/themes/signature.png" width="112" height="112" alt="Rustidian signature pink logo"><br><sub>Main · Signature</sub></td>
    <td align="center"><img src="docs/brand/rustidian.png" width="112" height="112" alt="Rustidian teal logo"><br><sub>Teal</sub></td>
    <td align="center"><img src="docs/brand/themes/love-space.png" width="112" height="112" alt="Rustidian Love Space logo"><br><sub>Love Space</sub></td>
    <td align="center"><img src="docs/brand/themes/elpis-gold.png" width="112" height="112" alt="Rustidian Elpis Gold logo"><br><sub>Elpis Gold</sub></td>
  </tr>
</table>

# Rustidian

### Like Obsidian, but fast.<br>A native Markdown notebook for Linux. Your files, no account.

[![Latest release](https://img.shields.io/github/v/release/MasihMoafi/rustidian?style=flat-square&color=0f766e&label=release)](https://github.com/MasihMoafi/rustidian/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-x86__64-0f766e?style=flat-square&logo=linux&logoColor=white)](#quick-start)
[![Written in Rust](https://img.shields.io/badge/written_in-Rust-b7410e?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![MIT license](https://img.shields.io/badge/license-MIT-555?style=flat-square)](LICENSE)
[![Stars](https://img.shields.io/github/stars/MasihMoafi/rustidian?style=flat-square&color=c9a227)](https://github.com/MasihMoafi/rustidian/stargazers)

<a href="https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-amd64.deb"><img src="https://img.shields.io/badge/Download_.deb-Ubuntu_24.04+-0f766e?style=for-the-badge&logo=ubuntu&logoColor=white" alt="Download the .deb"></a>
&nbsp;
<a href="#quick-start"><img src="https://img.shields.io/badge/Snap_·_AppImage_·_AUR-more_installs-333?style=for-the-badge&logo=snapcraft&logoColor=white" alt="Other ways to install"></a>

Opens your Obsidian vaults as they are. Started in **0.61 s vs Obsidian's 3.77 s** in our [paired test](docs/performance/startup-2026-10-22/README.md).<br><sub>Independent project, not affiliated with Obsidian.</sub>

</div>

<br>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/rustidian-light.png">
  <img src="docs/images/rustidian.png" alt="Rustidian showing its bundled Markdown notebook">
</picture>

I built Rustidian for myself because every note editor I tried felt too slow. **Speed and stability** guide it: ordinary Markdown folders, native editing, linked notes and graphs. Contributors are welcome.

<img src="docs/images/rustidian-graph.gif" width="100%" alt="Rustidian's graph animation revealing linked notes and highlighting their connections">

<img src="docs/images/rustidian-drawing.gif" width="100%" alt="A whale approaches a lantern on the water. Two figures reach for each other under a starry sky. Both scenes take shape in Drawboard.">
<p align="center"><sub><em>The Listening Sea</em> and <em>In Your Hands</em> take shape layer by layer in Drawboard. Each drawing is an editable Excalidraw scene saved in a Markdown file. <a href="docs/NATIVE_PLUGINS.md#install-update-and-roll-back">Install or update Drawboard</a></sub></p>

## New in 0.1.7: listen and dictate

<table>
<tr>
<td width="50%" valign="top">

### 🔊 Hear any passage

Select text and a red speaker appears beside it: it reads only those sentences. The toolbar speaker reads the whole note, in reading and editing views. Markdown symbols are skipped, at speeds up to 2×.

</td>
<td width="50%" valign="top">

### 🎙️ Dictate into a note

Click the microphone, speak, click again. The text lands at your cursor as one edit you can undo.

Both run on your own [OpenRouter](https://openrouter.ai) key, kept in your system keyring, or fully on your machine with [Kokoro](https://github.com/thewh1teagle/kokoro-onnx) and [WhisperType](https://github.com/MasihMoafi/WhisperType).

</td>
</tr>
</table>

https://github.com/user-attachments/assets/ffa86f67-2869-4b31-a748-9938c9ab750f

<p align="center"><sub>Three sentences selected in turn; each red speaker reads only its sentence. Turn the sound on.</sub></p>

https://github.com/user-attachments/assets/f63fccee-77ce-4d7c-96f2-584041b21f45

<p align="center"><sub>The microphone turns red while recording; the transcript appears at the cursor.</sub></p>

### 🎨 Four palettes, logo included

<table>
  <tr>
    <td align="center"><img src="docs/brand/rustidian.png" width="72" alt=""><br><sub>Teal</sub></td>
    <td align="center"><img src="docs/brand/themes/love-space.png" width="72" alt=""><br><sub>Love Space</sub></td>
    <td align="center"><img src="docs/brand/themes/elpis-gold.png" width="72" alt=""><br><sub>Elpis Gold</sub></td>
    <td align="center"><img src="docs/brand/themes/signature.png" width="72" alt=""><br><sub>Signature</sub></td>
  </tr>
</table>

## Why Rustidian?

<table>
<tr>
<td width="33%" valign="top"><b>⚡ Native throughout</b><br>Rust powers the interface, editor, Markdown renderer, search and vault operations.</td>
<td width="33%" valign="top"><b>✍️ Write your way</b><br>Live, source and reading modes. Tables, callouts, images, LaTeX math and native Mermaid diagrams.</td>
<td width="33%" valign="top"><b>🔗 Follow your ideas</b><br>Wiki links, backlinks, tags, aliases, properties, bookmarks and vault-wide search.</td>
</tr>
<tr>
<td valign="top"><b>📅 Return to your rhythm</b><br>Daily notes, a configurable home note, templates, pinned tabs, named workspaces and tab restoration.</td>
<td valign="top"><b>🤖 Work beside an agent</b><br>The Agent tab (Ctrl+Shift+A) runs Codex, Claude Code or Elpis in your vault folder.</td>
<td valign="top"><b>🛡️ Keep control of your files</b><br>Plain Markdown, atomic saves, external-change protection, recovery snapshots and a recoverable Trash.</td>
</tr>
</table>

## Quick start

Needs Linux x86_64 with **glibc 2.39 or newer** (Ubuntu 24.04+; check with `ldd --version`) and an X11 or Wayland desktop.

Download the **[Debian/Ubuntu package](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-amd64.deb)** and its [checksums](https://github.com/MasihMoafi/rustidian/releases/latest/download/SHA256SUMS), then:

```sh
sha256sum --check --ignore-missing SHA256SUMS
sudo apt install ./rustidian-linux-amd64.deb
rustidian
```

The first launch opens a writable demo vault. To use your own notes, try a copy of your vault first: **File → Open folder…**, no import or account needed.

<details>
<summary><b>Other ways to install</b>: Snap, AppImage, Arch, portable archive</summary>

- **npm:** Run `npx rustidian` on Linux x86_64. The launcher verifies the release archive before opening the app.
- **Snap:** `sudo snap install rustidian`. It reads vaults in your home folder; `sudo snap connect rustidian:removable-media` opens vaults on other drives.
- **AppImage:** download it from the [latest release](https://github.com/MasihMoafi/rustidian/releases/latest), `chmod +x` it and run it.
- **Arch and Omarchy:** `git clone https://github.com/MasihMoafi/rustidian && cd rustidian/packaging/aur-bin && makepkg -si` builds a native package from the release's exact executable.
- **Portable:** download the [tar archive](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-x86_64.tar.gz) and the checksums. The Open dialogs need `zenity`.

  ```sh
  sha256sum --check --ignore-missing SHA256SUMS
  mkdir rustidian && tar -xzf rustidian-linux-x86_64.tar.gz -C rustidian
  cd rustidian && ./rustidian            # python3 install.py adds it to your menu
  ```

</details>

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Shortcut | Action |
| --- | --- |
| Ctrl+P | Command palette |
| Ctrl+O | Quick switcher |
| Ctrl+Shift+O | Open an existing file |
| Ctrl+Alt+O | Open an existing folder as a vault |
| Ctrl+N | New note |
| Ctrl+Alt+H | Open the configured home note |
| Ctrl+E | Switch reading/editing |
| Alt+Page Up / Page Down | Jump to the previous or next heading |
| F6 | Switch between the editor and the file list |
| Up / Down, then Enter | Browse files and return to the note |
| Ctrl+C / X / V | Copy, cut or paste text. In Files, copy or cut selected files and folders, then paste into a folder or beside a file. Cut moves the originals only when you paste. |
| Alt+Left / Right or mouse Back / Forward | Return to a previous document or go forward |
| Ctrl+H / Ctrl+J / Ctrl+K / Ctrl+L | Move left, down, up or right between table cells |
| Ctrl+Shift+F | Search the vault |
| Ctrl+S | Save |

To change a listed command, open **Settings → Hotkeys**, click its shortcut
and press the new keys. Escape cancels. Reset restores the default.
Ctrl+C, Ctrl+X and Ctrl+V are reserved for the clipboard. For a numbered
duplicate or a folder picker, use Ctrl+P and search for **Make a copy of the
current file** or **Move current file to another folder**.
Ctrl+Alt+Up and Ctrl+Alt+Down also jump between headings on desktops
that leave those shortcuts available.

Drag an icon within the left shortcut strip, either sidebar tab row or
the file toolbar to move it. Right-click a button in that group to hide,
restore or move items, or reset the layout. Choose **Add shortcut** on the
left strip for quick access to Agent, Settings or a sidebar panel. If you
hide a whole group, use its **…** button to bring items back.

In Live Preview, a colored word keeps its formatting while you edit it.
Switch to Source editing to see the underlying color markers.

Drag a file or folder to a row boundary to reorder siblings. Drop it on a
folder to move it inside.

In Agent, select a reply and right-click to copy it. Use Shift while
dragging if the terminal application handles mouse input. Each chat has
its own editable draft. Right-click the draft for Cut, Copy, Paste and
Select all. Send submits it. Click the terminal to use its own shortcuts.

See [installing a plugin from a folder](docs/NATIVE_PLUGINS.md#install-update-and-roll-back)
to add a package or update it independently.

</details>

<details>
<summary><b>Drawboard</b> · Edit Excalidraw drawings</summary>

Open **Settings → Plugins** and enable **Drawboard**. If an earlier
package is selected, save your work, turn Drawboard off and open **…**.
Choose **Use bundled version** and turn Drawboard back on. You can also
[install Drawboard separately](docs/NATIVE_PLUGINS.md#install-update-and-roll-back).

Press **Ctrl+P** and choose **Excalidraw: Create new drawing**. Try these controls on the canvas.

- Draw a rectangle and a line across it. Press **B** and click either region to fill it.
- Select several shapes. **Ctrl+Shift+Arrow** aligns their edges. With three or more selected, **Alt+H** and **Alt+V** even out the gaps.
- Paste a table with labels in the first column and numbers in the others to create a bar, line or radar chart.
- Press **Ctrl+/** to find drawing commands, including polygon conversion and Mermaid diagrams.

</details>

<details>
<summary><b>Coming from Obsidian?</b> Why plugins don't run, and how saving works</summary>

Rustidian reads ordinary Markdown files and selected Obsidian settings. Its interface is native Rust (egui/eframe); Obsidian plugins need Obsidian's JavaScript API and often its browser DOM, so they do not run. Drawboard edits Excalidraw-format drawings locally. Some Excalidraw features and live collaboration remain unsupported. Obsidian Canvas, Bases and other plugin workflows are still missing; keep Obsidian for those.

Edits autosave after 600 ms of inactivity; **Ctrl+S** saves at once. If another program changes a note, Rustidian keeps your buffer and refuses to overwrite the outside change; **Save a copy** keeps your version.

</details>

## Sync between computers

Rustidian has no sync service or account. Because a vault is an ordinary Markdown folder, [Syncthing can synchronize it directly between your computers](docs/SYNCING.md), with optional file versioning and explicit conflict copies.

## Speed

| Test | Rustidian | Other |
| --- | ---: | ---: |
| [Startup to a complete note](docs/performance/startup-2026-10-22/README.md) | **0.61 s** | Obsidian 1.14.4: 3.77 s |
| [Edit-and-save acknowledgement](https://github.com/MasihMoafi/rustidian/actions/runs/39817952278) | **78.57 ms** | Ferrite 0.3.0: 439.32 ms |
| [Memory with a note open](docs/performance/footprint-2026-11-08/README.md) | **98 MB** | Obsidian 1.5.12: 284 MB |
| [Linux download](docs/performance/footprint-2026-11-08/README.md) | **28 MB** | Obsidian 1.5.12: 108 MB |

<sub>Startup and save were measured on older builds; memory (whole process tree, PSS) and download on 8 Nov 2026 with the same vault on one Linux machine. Method and limits are in the linked reports and the [comparison script](scripts/compare-editors.py).</sub>

## Status

A work in progress toward full support for Obsidian-format vaults.

| Area | State |
| --- | --- |
| Markdown editing, links, tasks, tables, Mermaid, LaTeX math | ✅ Works; parity work continues |
| Vaults, daily notes, templates, workspaces, recovery | ✅ Works, with gaps |
| Global and local graph | ✅ Works; parity work continues |
| Excalidraw-format drawings | ✅ Native editing with Drawboard. Compatibility is partial. |
| Canvas, Bases, full settings and hotkeys | 🚧 Missing or incomplete |
| Obsidian community plugins | ❌ Unsupported |

The [coverage ledger](docs/PARITY.md) lists what works and what is left.

## Contribute

Open a copied vault, edit and save a note, follow a link, then reopen it. [Report what broke](https://github.com/MasihMoafi/rustidian/issues/new?template=bug_report.yml) with `rustidian --version` and your Linux setup, or a [difference from Obsidian](https://github.com/MasihMoafi/rustidian/issues/new?template=parity_gap.yml). Rust/egui contributors can start with Markdown rendering, keyboard access or Wayland testing; see [CONTRIBUTING.md](CONTRIBUTING.md).

If Rustidian is useful to you, a ⭐ helps others find it.

<div align="center"><sub><a href="LICENSE">MIT license</a> · <a href="THIRD_PARTY_NOTICES.txt">Third-party notices</a> · Independent, not affiliated with Obsidian.</sub></div>

<!-- more-projects:start -->
## More projects

- [Elpis](https://github.com/MasihMoafi/Elpis): a coding agent for the terminal and desktop, with explicit context control
- [rag-mcp](https://github.com/MasihMoafi/rag-mcp): local hybrid search over your documents, as a CLI and MCP server
- [Skills](https://github.com/MasihMoafi/skills): SKILL.md workflows for coding agents
- [WhisperType](https://github.com/MasihMoafi/WhisperType): local voice input for developers
- [Read Aloud](https://github.com/MasihMoafi/read-aloud): select text, press Super+R, hear it in a local voice
- [Love Spot](https://github.com/MasihMoafi/love-spot): a shared drawing board where characters talk, draw and compete with you
- [SVG Studio](https://svg.masihmoafi.com): high-quality image vectorization
- [Pin](https://github.com/MasihMoafi/pin): an always-on-top priority note, saved as plain Markdown
- [Clocki](https://github.com/MasihMoafi/clocki): a floating desktop timer for tracking focus hours

All of them: [masihmoafi.com](https://masihmoafi.com/projects)
<!-- more-projects:end -->
