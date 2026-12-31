<div align="center">

<img src="docs/brand/themes/rustidian-christmas-knit-faceless.png" width="96" height="96" alt="Rustidian logo">

# Rustidian

**A native Markdown editor for Linux and macOS (preview). Open your Obsidian vault in place.**

[**Download for Linux**](https://github.com/MasihMoafi/rustidian/releases/latest) · [**Download for macOS (preview)**](https://github.com/MasihMoafi/rustidian/releases/tag/v0.1.15-macos.1)

[Project overview](https://masihmoafi.com/projects/rustidian) · [Install](#quick-start) · [Compare with Obsidian](#speed-and-memory)

**Try it in your browser.** [Open the sample notebook][sample] and follow **Field recording**. What hit the boat just before the water went quiet? [Tell me what you found](https://github.com/MasihMoafi/rustidian/discussions/56).

![In Your Hands. Two figures touch noses beneath a golden moon, framed by flowers and stars.](docs/images/in-your-hands.png)

*In Your Hands* · Watch the drawing take shape in Rustidian’s [Drawboard](#drawboard) on Linux.

[![Rustidian’s tabs and drawing tools stay visible as the two figures and a whale appear layer by layer.](docs/images/rustidian-drawing.gif)][replay]

[Download the in-app replay (MP4)][replay]

[sample]: https://masihmoafi.com/rustidian/draw/index.html
[replay]: https://github.com/MasihMoafi/rustidian/raw/refs/heads/main/docs/images/rustidian-drawing.mp4

</div>

Rustidian is a local-first note-taking app built with Rust and egui. Open a folder of Markdown files, type `[[` to link two notes and follow the backlinks to see what points here. Your files stay on disk, where you can edit them with other tools.

## Speed and memory

Rustidian showed the same note in **0.61 seconds** versus **3.77 seconds** for Obsidian. In a separate test it used **66% less memory** with one note open. Obsidian used less processor time at idle.

| Linux measurements | Rustidian | Obsidian |
| --- | ---: | ---: |
| [Launch to visible note](docs/performance/startup-2026-10-22/README.md) | **0.61 s** | 3.77 s |
| Launch to visible typing and confirmed save | **1.58 s** | 5.08 s |
| [Memory with one note open](docs/performance/footprint-2026-11-08/README.md) | **98 MiB** | 284 MiB |
| Memory with ten tabs open | **98 MiB** | 284 MiB |
| Idle processor use, share of one core | 7.37% | **1.10%** |

The launch figures are medians from ten warm starts with matching 100-note folders and Obsidian 1.14.4. The memory and processor tests used a Rustidian 0.1.7 candidate and Obsidian 1.5.12. Memory counts each app’s share of shared pages. These are historical results on Linux.

## Features

| What you can do | In Rustidian |
| --- | --- |
| [Write and revise](#write-in-your-own-folder) | Live Preview, Source, Reading view, split panes, folding, find and replace, checklists and keyboard editing for tables |
| Organize a vault | Wiki links, backlinks, tags, aliases, properties, bookmarks, daily notes and templates |
| [Search and explore](#explore-your-notes) | Quick search, embedded queries, local and global graphs, filters, color groups and animated history |
| [Draw and diagram](#drawboard) | Editable Excalidraw files, region fills, alignment tools, charts from tables, Mermaid and equations |
| [Work with an agent](#native-plugins) | Open Codex, Claude Code or Elpis beside your notes with **Ctrl+Shift+A** |
| [Listen and dictate](#listen-and-dictate) | Read a selection aloud with a local or hosted voice, or dictate at the cursor using online transcription |
| [Customize the workspace](#make-it-yours) | Saved layouts, draggable tabs, configurable shortcuts, eight built-in palettes, custom colors and system appearance |
| [Protect edits](#compatibility) | Autosave, recovery, conflict detection and the option to save a separate copy |
| [Extend the app](#how-rustidian-works) | Four native plugins run in separate processes and can be updated or rolled back independently |

**Coming from Obsidian?** Keep Obsidian handy for Canvas, Bases and community plugins. [Check compatibility before switching](docs/PARITY.md).

## How Rustidian works

This diagram was drawn in Drawboard. The desktop app indexes links, watches the folder and writes changes to disk. Drawboard and Agent send their interface back to the app. The voice plugins exchange playback and transcription messages.

Follow the pink arrows from **Workspace** to **Vault folder** to see how a note gets saved. The green arrows show how Rustidian picks up changes you make in another editor.

![Rustidian system architecture. The desktop app owns the vault index and writes notes to disk. Drawboard, Agent, Read aloud and Speech to text each run in a separate process.](docs/images/rustidian-architecture.png)

[Full-size image](docs/images/rustidian-architecture.png) · [Plugin guide](docs/NATIVE_PLUGINS.md)

## Drawboard

Drawboard saves editable Excalidraw drawings alongside your notes. In [The Listening Sea][sample], choose **Edit drawing** and move the lantern boat closer to the whale.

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


## Explore your notes

Watch 45 field notes grow into a graph. Filter by **Forest** to isolate nine notes. Add **Coast** to see where **Old Growth** connects to **Open Ocean**.

![The graph grows in five colors. The folder filter isolates Forest, adds Coast, then brings all 45 notes back.](docs/images/rustidian-graph.gif)

Press **Ctrl+P** and choose **Open graph view**. In **Settings → Filters**, pick a folder, author or note type. Color each subject in **Groups**. Choose **Display → Animate** to replay the order you added notes.

For one note, choose **Open local graph**. Raise **Depth** to follow links further. At depth one, turn off **Outgoing links** to see which notes point here.

## Listen and dictate

In **Settings → Plugins**, install **Read aloud**, **Speech to text** or both.

### Read aloud

Choose [Kokoro](https://github.com/thewh1teagle/kokoro-onnx) or Qwen for local playback. For a hosted voice, use your own [OpenRouter](https://openrouter.ai) key.

Select a passage and press **Ctrl+Shift+R**. Hover over a heading to hear its section, or use the toolbar speaker for the entire note. Change the speed or jump back to the passage you're hearing.

https://github.com/user-attachments/assets/ffa86f67-2869-4b31-a748-9938c9ab750f

### Speech to text

**Dictation sends your recording to an online service.** Check which provider you selected before you record. Rustidian sends the audio to OpenRouter or uses [WhisperType](https://github.com/MasihMoafi/WhisperType#recordings-and-privacy) to send it to Codex.

Put the cursor where the words belong. Click the microphone, speak and click again. The transcript appears there. One Undo removes the entire dictation.

https://github.com/user-attachments/assets/f63fccee-77ce-4d7c-96f2-584041b21f45

## Native plugins

Have a Rust backend that needs a user interface? [Build a custom sidebar panel](docs/SIDEBAR_PLUGIN.md) with the word-count example.

On Linux, install **Agent**, **Drawboard**, **Read aloud** or **Speech to text** in **Settings → Plugins**. Each runs with your account’s permissions. [Update or roll back one plugin](docs/NATIVE_PLUGINS.md) while keeping your notes and settings.

## Compatibility

**Coming from Obsidian?** Rustidian reads Markdown notes, wiki links, tags, aliases, properties and selected settings. You can follow backlinks and explore local and global graphs. Keep Obsidian handy for Canvas, Bases and community plugins. Drawboard supports part of the Excalidraw format and has no live collaboration. [Check feature support](docs/PARITY.md).

**What if my notes folder links to a large dataset?** On Linux, Rustidian skips symbolic links inside the vault. It leaves the links in place without indexing or watching the files they point to.

**How are edits saved?** Rustidian saves after 600 milliseconds of inactivity. **Ctrl+S** saves immediately. If another app changes the same note, Rustidian keeps your edits open and pauses the save. Choose **Save a copy** to keep both versions.

**Can I sync computers?** You don't need a Rustidian account. [Sync the folder with Syncthing](docs/SYNCING.md) to keep copies on your own devices.

## Quick start

### macOS preview

Choose **Apple silicon** or **Intel** in the [macOS release](https://github.com/MasihMoafi/rustidian/releases/tag/v0.1.15-macos.1). Check **Apple menu → About This Mac** if you're unsure.

This preview includes the notebook and sample vault, but not the Linux plugins. Apple hasn't notarized the app, so macOS may block it. Follow the release instructions to verify the archive before opening it.

### Linux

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

<details>
<summary><b>Nix and NixOS (flake, x86_64 Linux)</b></summary>

- **Run directly:** `nix run github:MasihMoafi/rustidian`
- **Dev shell:** `nix develop github:MasihMoafi/rustidian` (Rust toolchain and graphics libraries)
- **Flake input:** add `rustidian.url = "github:MasihMoafi/rustidian";` and install `inputs.rustidian.packages.${system}.default`

</details>

## Your first note

Rustidian opens a demo notebook on first launch. Try this before you bring in your own notes.

1. Press **Ctrl+O**, type **First steps** and press **Enter**.
2. Add `My first link: [[Home]]` below the heading and press **Ctrl+S**. If the note opens in Reading view, press **Ctrl+E** first.
3. Press **Ctrl+E** to switch to Reading view and click **Home** on the new line.
4. Quit Rustidian, open it again and find **First steps**. Look for **My first link**. The Home link at the bottom was already there.

Press **Ctrl+P** and choose **Open local graph** to see the notes linked to **Home**.

**Ready for your notes?** Choose **File → Open folder…** or press **Ctrl+Alt+O**. Start with a copy of your notes folder, also called a *vault*.

**How did it go?** If a step was confusing, [share your first-link experience](https://github.com/MasihMoafi/rustidian/discussions/56). The discussion is public. Use the sample notebook and leave out personal notes and file paths.

## Make it yours

Pick a palette in **Settings → Appearance**, or choose [Custom](docs/brand/themes/README.md#custom-theme) to set fonts, layout and colors. For selectors and animations, turn on **Full CSS in Reading view**. Your choices follow you across notebooks.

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

## Contribute

If something breaks, [report a bug](https://github.com/MasihMoafi/rustidian/issues/new?template=bug_report.yml) with your operating system, Rustidian version and the steps you took. If a vault behaves differently in Obsidian, [tell us what changed](https://github.com/MasihMoafi/rustidian/issues/new?template=parity_gap.yml).

Rustidian is written in Rust with egui. [Start contributing](CONTRIBUTING.md) with a keyboard fix, a Markdown example or a test on Wayland.

[MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt) · Rustidian is independent of Obsidian.

<details>
<summary>More projects by Masih</summary>

<!-- more-projects:start -->
## More projects

- [Elpis](https://github.com/MasihMoafi/Elpis): a coding agent harness for Linux with an [Electron desktop app](https://elpis.masihmoafi.com/#desktop-app) and a Rust terminal
- [rag-mcp](https://github.com/MasihMoafi/rag-mcp): local hybrid search over your documents, as a CLI and MCP server
- [Skills](https://github.com/MasihMoafi/skills): SKILL.md workflows for coding agents
- [WhisperType](https://github.com/MasihMoafi/WhisperType) for online dictation
- [Read Aloud](https://github.com/MasihMoafi/read-aloud): select text, press Super+R, hear it in a local voice
- [Love Spot](https://github.com/MasihMoafi/love-spot): a shared drawing board where characters talk, draw and compete with you
- [SVG Studio](https://svg.masihmoafi.com): high-quality image vectorization
- [Pin](https://github.com/MasihMoafi/pin): an always-on-top priority note, saved as plain Markdown
- [Clocki](https://github.com/MasihMoafi/clocki): a floating desktop timer for tracking focus hours

All of them: [masihmoafi.com](https://masihmoafi.com/projects)
<!-- more-projects:end -->

</details>
