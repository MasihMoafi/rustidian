# Rustidian feature coverage

Rustidian implements selected Obsidian-style workflows in native Rust. Full parity and an overall performance advantage have not been established.

| Area | Current coverage |
| --- | --- |
| Editing | Markdown Source/Live/Reading, syntax-highlighted text, autosave, Undo/Redo, folding, find/replace, VS Code-style Alt+Up/Down line moves, hover link strips with unlink, line numbers in reading-mode code blocks |
| Notes | Vault folders, links/backlinks, tags, properties, bookmarks, a configurable home note, daily notes, Periodic Notes (weekly, monthly, quarterly and yearly), templates, recovery |
| Search | Quick search, `query` code blocks rendered as clickable matching-note lists, and Dataview `TABLE` code blocks (folder or `[[note]]` sources, `WHERE`, `SORT`, column expressions) rendered as tables in Reading view; other Dataview syntax shows an explicit unsupported-query notice; embedded query rendering in Live Preview remains missing |
| Tables | Enter and Shift+Enter add lines within a cell, Tab and Shift+Tab move between cells, directional keyboard movement, row/column operations, insert above the header from its cell menu, row handle or top hover button (table-edit, table-select, table-edges), bottom/right append buttons, full-width titles and per-row cell counts (table-layout), bounded resizing and layout Undo |
| Graph | [Explore your notes](../README.md#explore-your-notes), local and global views, filters, color groups, node dragging and saved camera settings |
| Excalidraw drawings | Drawboard is an independent native plugin for `.excalidraw` and `.excalidraw.md`. Drawing parity is a separate goal. Compare [reference gestures](../tests/drawing_reference.py) with the native `drawing-gestures`, `drawing` and `drawing-library` checks. `drawing-menu` checks selection flips by right-click, command palette and Shift+H or Shift+V, including Undo. `drawing` checks view-mode restrictions. Full visual and interaction parity, tablet pressure and collaborative sessions remain open. |
| Workspace | Tabs, tab dragging, focused-tab navigation, heading jumps, editable command shortcuts, saved layouts, palettes and recent vaults (Desktop and the default vault stay pinned on top until removed from the list; an explicit open restores the pin) |
| Appearance | [Custom themes](brand/themes/README.md) with native fonts, colors and document layout. Optional browser CSS inside Reading view supports selectors and animations. Obsidian workspace and plugin selectors remain outside the note. |
| macOS | Native window frame (traffic lights, rounded corners, resize, fullscreen), File actions (Open file, Open folder) in the system menu bar, Command-key shortcut hints and the system UI font for the interface (proportional, semibold, bold and italic); Linux and Windows keep the custom title bar, in-app File menu and bundled interface font |
| Feature plugins | Agent, Drawboard, Read aloud and Speech to text have separate versioned native executable packages, with Settings install, bundled update, disable and uninstall controls and independent CLI update/rollback. Notes, artwork and saved configuration are preserved. A separate [Rust sidebar interface](SIDEBAR_PLUGIN.md) accepts one explicitly installed custom panel. Other third-party capabilities remain unsupported. See [native packages](NATIVE_PLUGINS.md). |
| Native HTML and media in Markdown | Selected HTML formatting, images, video cards, disclosures, YouTube and other `<iframe>` embeds as open-in-browser cards (YouTube embeds open their watch link; other embeds open their `src`), Mermaid diagrams and LaTeX mathematics; arbitrary browser-rendered HTML is not the rendering model |
| Existing Obsidian plugins | Unsupported; requires a JavaScript/browser runtime and API adapters |
| Agent tab | Included for terminal coding agents in the vault; it is not an Obsidian plugin runtime |
| PDF, Obsidian Canvas, Bases and complete Settings/graph parity | Missing or incomplete |

## Editing and sharing

- Editing a property preserves neighboring entries and their comments. If Rustidian cannot isolate the entry safely, it leaves the note unchanged and asks you to use Source mode.
- To share a crop without the original image, leave **Embed scene** off. Enabling it includes the editable drawing and its original image data in the exported file.

## Verification

The native `startup` check holds a small or large note read while opening Quick open, then releases it and checks the editor and saved bytes. The `background-io` check toggles two tasks while a save is pending, then repeats the action before indexing finishes. It checks both edits on disk after restart. The `table-select` check drags from prose into a table and checks the copied Markdown. The [input regression](../tests/undo_input_behavior.rs) compares mouse events delivered together and in separate frames.

The [native checks](../tests/gui_smoke.py) cover checking and unchecking tasks after an embedded HTML table (`tasks`) and following links after renames that introduce duplicate filenames or a trailing bracket (`title`).

The [Linux window run](https://github.com/MasihMoafi/rustidian/actions/runs/51617976982/job/159546413461) passed `background-io`, `page-preview`, `deletion-undo`, `drawing-menu`, `table-edit`, `table-edges`, `properties`, `note-dialogs` and `quick-create`. The `table-select` check sampled the view before the layout delay expired. The [rerun](https://github.com/MasihMoafi/rustidian/actions/runs/51623658533/job/159565448567) waited for the source view and verified the copied Markdown. It passed `table-select`, `table-edit` and `background-io` on the same executable (SHA-256 `2f7e483214a74709e9542dfc31c6d4f482305b8315dbb8eb44659de4878f2be7`). The [Rust checks](https://github.com/MasihMoafi/rustidian/actions/runs/51617970361) passed all 617 tests.

Native checks cover selected Linux X11 workflows; broader Wayland and other-platform coverage remains open. Refer to each release's BUILDINFO and notes for the checks actually performed on its exact executable.

The current lifecycle changes require remote `settings`, `agent-terminal`, `read-aloud` and `dictation` GUI checks, including active-work cancellation and re-enabling, on the exact candidate before release claims are made.

The `reading-links` check covers absolute paths and local file URLs to an unindexed note with a same-named sibling, parent-relative links, wiki links, tab counts and unchanged note bytes.
