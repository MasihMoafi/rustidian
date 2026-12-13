<div align="center">

<img src="docs/brand/themes/signature.png" width="80" height="80" alt="">

# Rustidian

**Open your Markdown vault on Linux. Keep your folders and links.**<br>
Rustidian reads Obsidian-format notes where they are. No account or import required.

[**Try the sample notebook in your browser**](https://masihmoafi.com/rustidian/draw/index.html) · [Check compatibility](#compatibility)

[**Ubuntu package**](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-amd64.deb) · [**AppImage**](https://github.com/MasihMoafi/rustidian/releases/latest) · [All install options](#quick-start)

[First note](#your-first-note) · [Drawboard](#drawboard) · [Shortcuts](#shortcuts)

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/rustidian-light.png">
  <img src="docs/images/rustidian.png" alt="The Home note in Rustidian’s Signature palette, with a mountain sunrise, a linked note and an interactive checklist">
</picture>

I built Rustidian because every note editor I tried felt too slow. Your notes stay on your computer as plain Markdown files. You can open them in another editor at any time.

**Try a link before you install.** In the [sample notebook](https://masihmoafi.com/rustidian/draw/index.html), follow **Field recording** to read about the eight seconds of silence. Follow **The Listening Sea** back, then choose **Edit drawing** to move the lantern boat. Or [watch the 27-second tour](https://masihmoafi.com/rustidian/draw/index.html#tour). Both demos use sample files.

## Quick start

You'll need 64-bit Linux on Intel or AMD, with X11 or Wayland and glibc 2.35 or newer. Run `ldd --version` to check.

**Ubuntu 22.04 or newer**

Save the [Ubuntu package](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-amd64.deb) and [checksums](https://github.com/MasihMoafi/rustidian/releases/latest/download/SHA256SUMS) in the same folder. Open a terminal in that folder and check the download.

```sh
sha256sum -c \
--ignore-missing \
SHA256SUMS
```

When the package name is followed by `OK`, open the package and click **Install**. Then launch **Rustidian** from Applications.

<details>
<summary><b>Prefer the terminal?</b></summary>

After the check passes, run `sudo apt install ./rustidian-linux-amd64.deb` in the same folder. Start the app with `rustidian`.

</details>

<details>
<summary><b>AppImage, Snap, Arch, npm and portable installs</b></summary>

- **AppImage** · Download the `.AppImage` file from the [latest release](https://github.com/MasihMoafi/rustidian/releases/latest), mark it executable in its file properties and open it.
- **Snap** · Run `sudo snap install rustidian`. For notes on removable drives, also run `sudo snap connect rustidian:removable-media`.
- **Arch and Omarchy** · Clone this repository, then run `makepkg -si` in [packaging/aur-bin](packaging/aur-bin).
- **npm** · Run `npx rustidian`. The launcher verifies the archive before opening Rustidian.
- **Portable** · Download the [archive](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-x86_64.tar.gz) and [checksums](https://github.com/MasihMoafi/rustidian/releases/latest/download/SHA256SUMS) into the same folder. Run the same check as above. When the archive passes, extract it into a new folder. Open a terminal there and run `./rustidian`. The file picker needs `zenity`.

</details>

## Your first note

Rustidian opens a demo notebook on first launch. Try this before you bring in your own notes.

1. Press **Ctrl+O**, type **First steps** and press **Enter**.
2. Add a line like `Back to [[Home]].` and press **Ctrl+S**. If the note opens in Reading view, press **Ctrl+E** first.
3. Press **Ctrl+E** to switch to Reading view and click **Home** to follow the link.

Press **Ctrl+P** and choose **Open local graph** to see the notes linked to **Home**.

**Ready for your notes?** Choose **File → Open folder…** or press **Ctrl+Alt+O**. Start with a copy of your notes folder, also called a *vault*.

**How did it go?** If a step was confusing, [tell me where you got stuck](https://github.com/MasihMoafi/rustidian/issues/new?title=First%20note%20feedback). GitHub issues are public. Use the sample notebook and leave out personal notes and file paths.

## Organize notes

Choose **Open graph view** from the command palette, then **Organize**. Find notes with the same title or no links to other notes. Check the folder to tell two checklists apart.

![Two checklists appear in different folders. The Sky checklist becomes Camera kit.](docs/images/rustidian-graph.gif)

Click a note to open it. Right-click it to rename it, move it or show it in your file manager. Dragging a dot only moves it on the canvas.

## Drawboard

Some ideas are easier to sketch. Drawboard saves editable Excalidraw drawings alongside your notes.

![A whale rises toward a lantern. Two figures reach for each other beneath the stars. Both scenes appear layer by layer in Drawboard.](docs/images/rustidian-drawing.gif)

<p align="center"><sub><em>The Listening Sea</em> &nbsp;·&nbsp; <em>In Your Hands</em></sub></p>

1. In **Settings → Plugins**, install **Drawboard** and make sure it's enabled.
2. Press **Ctrl+P** and choose **Excalidraw: Create new drawing**.
3. Draw a rectangle and a line across it. Press **B**, then click one side to fill just that region.

<details>
<summary><b>Align shapes, chart a table or update Drawboard</b></summary>

- Select several shapes and press **Ctrl+Shift+Arrow** to align their edges. With three or more, **Alt+H** and **Alt+V** even out the gaps.
- Paste a table with labels in the first column and numbers in the rest to create a bar, line or radar chart.
- Press **Ctrl+/** on the canvas to find more commands, including Mermaid diagrams.
- To switch to the copy bundled with Rustidian, save your work, disable Drawboard and choose **… → Use bundled version**. Enable it again. You can also [install a separate version](docs/NATIVE_PLUGINS.md#install-update-and-roll-back).

</details>

For a larger example, see [Rustidian’s own architecture diagram](#how-rustidian-works), drawn in Drawboard.

## Shortcuts

Press **Ctrl+P** to find a command by name. Here are the ones to try first.

| To do this | Press |
| --- | --- |
| Create a note | Ctrl+N |
| Jump to a note | Ctrl+O |
| Search all notes | Ctrl+Shift+F |
| Switch between reading and editing | Ctrl+E |
| Move between the editor and Files | F6 |
| Browse Files and open a note | ↑ or ↓, then Enter |
| Go back or forward | Alt+← or Alt+→ |
| Copy, cut or paste text or files | Ctrl+C, Ctrl+X or Ctrl+V |

In **Files**, paste into a folder or beside a file. Cut leaves the original in place until you paste.

<details>
<summary><b>More shortcuts and how to change them</b></summary>

In **Settings → Hotkeys**, click a shortcut and press the new keys. **Escape** cancels. **Reset** restores the default. **Ctrl+C**, **Ctrl+X** and **Ctrl+V** stay reserved for the clipboard.

- **Ctrl+Shift+O** opens a file from disk. **Ctrl+Alt+H** opens your home note.
- **Alt+Page Up** and **Alt+Page Down** jump between headings.
- **Ctrl+H**, **Ctrl+J**, **Ctrl+K** and **Ctrl+L** move left, down, up and right in a table.
- For a numbered duplicate or a folder picker, press **Ctrl+P** and search for **Make a copy of the current file** or **Move current file to another folder**.

</details>

## Make it yours

Pick a palette in **Settings → Appearance**. Use **Light** or **Dark**, or let **System** follow your desktop. Your choices stay with you when you switch notebooks.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/rustidian-palettes-light.png">
  <img src="docs/images/rustidian-palettes-dark.png" alt="The palette picker with Original teal, Love Space, Elpis Gold, Signature, Kanagawa, Midnight Ice and Forest">
</picture>

The Home note above uses **Signature**. [Compare the light and dark palettes](docs/brand/themes/README.md).

Set a home note, start a daily note from a template or pin the tabs you reach for most.

<details>
<summary><b>Arrange the sidebars and file tree</b></summary>

Drag icons to reorder the left shortcut strip, sidebar tabs or file toolbar. Right-click a button to move, hide or restore items. Choose **Add shortcut** on the left strip to add a panel. If you hide a group, use **…** to bring it back.

Drag a file or folder between rows to reorder it. Drop it directly on a folder to move it inside.

</details>

<details>
<summary><b>Write in Markdown or preview as you type</b></summary>

Use Live Preview to edit formatted text, including colored words. Switch to Source to see the markup or split the view to see both. Notes support tables, tasks, callouts, images, LaTeX math and Mermaid diagrams.

</details>

<details>
<summary><b>Listen to a passage or dictate a note</b></summary>

Install **Read aloud** or **Speech to text** in **Settings → Plugins**. Use local voices and transcription with [Kokoro](https://github.com/thewh1teagle/kokoro-onnx) and [WhisperType](https://github.com/MasihMoafi/WhisperType), or connect your own [OpenRouter](https://openrouter.ai) key.

**Listen** · Select a passage and click the red speaker to hear just that part. The toolbar speaker reads the whole note.

https://github.com/user-attachments/assets/ffa86f67-2869-4b31-a748-9938c9ab750f

**Dictate** · Click the microphone, speak and click again. The transcript appears at your cursor. Undo removes it in one step.

https://github.com/user-attachments/assets/f63fccee-77ce-4d7c-96f2-584041b21f45

</details>

<details>
<summary><b>Open a chat beside your notes</b></summary>

Install **Agent** in **Settings → Plugins**. Press **Ctrl+Shift+A** to run Codex, Claude Code or Elpis in the vault folder.

Select a reply and right-click to copy it. Hold **Shift** while dragging if the terminal handles mouse input. Each chat keeps its own draft. Right-click the draft to cut, copy, paste or select all.

</details>

## Compatibility

**Coming from Obsidian?** Rustidian reads Markdown notes, wiki links, tags, aliases, properties and selected settings. You can follow backlinks and explore local and global graphs. Keep Obsidian handy for Canvas, Bases and community plugins. Drawboard supports part of the Excalidraw format and has no live collaboration. [Check feature support](docs/PARITY.md).

**How are edits saved?** Rustidian saves after 600 milliseconds of inactivity. **Ctrl+S** saves immediately. If another app changes the same note, Rustidian keeps your edits open and pauses the save. Choose **Save a copy** to keep both versions.

**Can I sync computers?** You don't need a Rustidian account. [Sync the folder with Syncthing](docs/SYNCING.md) to keep copies on your own devices.

<details>
<summary><b>How fast is Rustidian?</b></summary>

These measurements come from earlier Linux builds. The reports describe the hardware, versions and limits of each comparison.

- [Startup](docs/performance/startup-2026-10-22/README.md) took **0.61 seconds** in Rustidian and 3.77 in Obsidian 1.14.4.
- [Edit and save](https://github.com/MasihMoafi/rustidian/actions/runs/39817952278) took **78.57 milliseconds** in Rustidian and 439.32 in Ferrite 0.3.0.
- [Memory use and download size](docs/performance/footprint-2026-11-08/README.md) were **98 MB and 28 MB** for Rustidian, compared with 284 MB and 108 MB for Obsidian 1.5.12.

</details>

## How Rustidian works

Follow the pink arrows from **Workspace** to **Vault folder** to see how a note gets saved. The green arrows show how Rustidian picks up changes you make in another editor.

![Rustidian system architecture. The desktop app owns the vault index and writes notes to disk. Drawboard, Agent, Read aloud and Speech to text each run in a separate process.](docs/images/rustidian-architecture.png)

[Full-size image](https://raw.githubusercontent.com/MasihMoafi/rustidian/main/docs/images/rustidian-architecture.png) · [Plugin guide](docs/NATIVE_PLUGINS.md)

## Contribute

If something breaks, [report a bug](https://github.com/MasihMoafi/rustidian/issues/new?template=bug_report.yml) with your Linux setup, the output of `rustidian --version` and the steps you took. If a vault behaves differently in Obsidian, [tell us what changed](https://github.com/MasihMoafi/rustidian/issues/new?template=parity_gap.yml).

Rustidian is written in Rust with egui. [Start contributing](CONTRIBUTING.md) with a keyboard fix, a Markdown example or a test on Wayland.

[MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt) · Rustidian is independent of Obsidian.

<details>
<summary>More projects by Masih</summary>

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

</details>
