<div align="center">

<img src="docs/brand/themes/signature.png" width="104" height="104" alt="Rustidian’s pink split stone">

# Rustidian

**A fast, native Markdown notebook for Linux that opens your Obsidian vault in place.**

[**Try the notebook**](https://masihmoafi.com/rustidian/draw/index.html) · [**Download for Linux**](https://github.com/MasihMoafi/rustidian/releases/latest) · [Install](#quick-start) · [Benchmarks](#speed-and-memory) · [Architecture](#how-rustidian-works)

[![In Your Hands. Two figures touch noses beneath a golden moon, framed by flowers and constellations.](docs/images/in-your-hands.png)](#drawboard)

*In Your Hands* · Made in Rustidian with [Drawboard](#drawboard) · [Watch the 27-second tour](https://masihmoafi.com/rustidian/draw/index.html#tour)

</div>

## Explore your notes

Watch 45 field notes grow into a graph. Filter by **Forest** to isolate nine notes. Add **Coast** to see where **Old Growth** connects to **Open Ocean**.

![The graph grows in five colors. The folder filter isolates Forest, adds Coast, then brings all 45 notes back.](docs/images/rustidian-graph.gif)

Press **Ctrl+P** and choose **Open graph view**. In **Settings → Filters**, pick a folder, author or note type. Color each subject in **Groups**. Choose **Display → Animate** to replay the order you added notes.

For one note, choose **Open local graph**. Raise **Depth** to follow links further. At depth one, turn off **Outgoing links** to see which notes point here.

## Write in your own folder

Open a folder and start typing. Your notes stay in ordinary Markdown files. No account, import or conversion required.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/rustidian-light.png">
  <img src="docs/images/rustidian.png" alt="The Home note in Rustidian’s Signature palette, with a mountain sunrise, a linked note and an interactive checklist">
</picture>

- Type `[[` to link a note. Follow backlinks, search by alias or pin a search inside a note with a `query` block.
- Edit formatted text in Live Preview, switch to Source or split the view. Add callouts, checklists, equations and Mermaid diagrams.
- Move through table cells with the keyboard. Drag a column edge to resize it, then undo the change.
- Start a daily note from a template. Save your tabs and sidebars as a workspace and reopen them together.

[Try the sample notebook](https://masihmoafi.com/rustidian/draw/index.html). Follow **Field recording** to find out why the recording starts with eight seconds of silence. Return to **The Listening Sea** and choose **Edit drawing** to move the lantern boat.

## Listen and dictate

Install **Read aloud** and **Speech to text** in **Settings → Plugins**. Set up [Kokoro](https://github.com/thewh1teagle/kokoro-onnx) and [WhisperType](https://github.com/MasihMoafi/WhisperType) for local audio, or use your own [OpenRouter](https://openrouter.ai) key for hosted processing.

### Read aloud

Select a passage and press **Ctrl+Shift+R**. Hover over a heading to hear its section, or use the toolbar speaker for the entire note. Change the speed or jump back to the passage you're hearing.

https://github.com/user-attachments/assets/ffa86f67-2869-4b31-a748-9938c9ab750f

### Speech to text

Put the cursor where the words belong. Click the microphone, speak and click again. The transcript appears there. One Undo removes the entire dictation.

https://github.com/user-attachments/assets/f63fccee-77ce-4d7c-96f2-584041b21f45

## Drawboard

Drawboard saves editable Excalidraw drawings alongside your notes. Watch the whale, the lantern and the two figures in *In Your Hands* take shape layer by layer.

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

## Speed and memory

In ten warm launches on one Linux machine, Rustidian showed the same note before Obsidian every time. Both opened copies of the same 100-note folder.

| Median time from launch | Rustidian | Obsidian 1.14.4 |
| --- | ---: | ---: |
| Show the note | **0.61 seconds** | 3.77 seconds |
| Show typed text and confirm the save | **1.58 seconds** | 5.08 seconds |

[See all ten launches and the test setup](docs/performance/startup-2026-10-22/README.md). These are earlier builds. The results describe warm starts on this machine.

Two separate Linux tests measured editing and memory use.

- [Edit and save](https://github.com/MasihMoafi/rustidian/actions/runs/39817952278) took a median **79 milliseconds** in Rustidian and **439 milliseconds** in Ferrite 0.3.0.
- [One open note](docs/performance/footprint-2026-11-08/README.md) used **98 MiB** of proportional memory in a Rustidian 0.1.7 candidate and **284 MiB** in Obsidian 1.5.12. Rustidian used more processor time while idle, 7.37% of one core versus 1.10%.

## Native plugins

Choose **Settings → Plugins** to install any of the four bundled tools. Each runs in a separate process with your account's permissions. You can [update or roll back one plugin](docs/NATIVE_PLUGINS.md) and keep your notes and settings.

| Plugin | What you can do |
| --- | --- |
| [Drawboard](#drawboard) | Sketch over a diagram or turn a pasted table into a chart. |
| [Read aloud](#read-aloud) | Listen to a paragraph, section or whole note. |
| [Speech to text](#speech-to-text) | Dictate a passage at the cursor. |
| Agent | Press **Ctrl+Shift+A** to run Codex, Claude Code or Elpis beside your notes in the vault folder. |

## Compatibility

**Coming from Obsidian?** Rustidian reads Markdown notes, wiki links, tags, aliases, properties and selected settings. You can follow backlinks and explore local and global graphs. Keep Obsidian handy for Canvas, Bases and community plugins. Drawboard supports part of the Excalidraw format and has no live collaboration. [Check feature support](docs/PARITY.md).

**How are edits saved?** Rustidian saves after 600 milliseconds of inactivity. **Ctrl+S** saves immediately. If another app changes the same note, Rustidian keeps your edits open and pauses the save. Choose **Save a copy** to keep both versions.

**Can I sync computers?** You don't need a Rustidian account. [Sync the folder with Syncthing](docs/SYNCING.md) to keep copies on your own devices.

## Quick start

You'll need 64-bit Linux on Intel or AMD, with X11 or Wayland and glibc 2.35 or newer. Run `ldd --version` to check.

**Ubuntu 22.04 or newer**

Save the [Ubuntu package](https://github.com/MasihMoafi/rustidian/releases/latest/download/rustidian-linux-amd64.deb) and [checksums](https://github.com/MasihMoafi/rustidian/releases/latest/download/SHA256SUMS) in the same folder. Open a terminal in that folder and check the download.

```sh
sha256sum -c --ignore-missing SHA256SUMS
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

## How Rustidian works

The desktop app indexes links, watches the folder and writes changes to disk. Drawboard and Agent send their interface back to the app. The voice plugins exchange playback and transcription messages.

Follow the pink arrows from **Workspace** to **Vault folder** to see how a note gets saved. The green arrows show how Rustidian picks up changes you make in another editor.

![Rustidian system architecture. The desktop app owns the vault index and writes notes to disk. Drawboard, Agent, Read aloud and Speech to text each run in a separate process.](docs/images/rustidian-architecture.png)

[Full-size image](docs/images/rustidian-architecture.png) · [Plugin guide](docs/NATIVE_PLUGINS.md)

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
