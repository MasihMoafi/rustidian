# Rustidian feature coverage

Rustidian implements selected Obsidian-style workflows in native Rust. Full parity and an overall performance advantage have not been established.

| Area | Current coverage |
| --- | --- |
| Editing | Markdown Source/Live/Reading, syntax-highlighted text, autosave, Undo/Redo, folding, find/replace, VS Code-style Alt+Up/Down line moves, hover link strips with unlink, line numbers in reading-mode code blocks |
| Notes | Vault folders, links/backlinks, tags, properties, bookmarks, a configurable home note, daily notes, templates, recovery |
| Search | Quick search and `query` code blocks rendered as clickable matching-note lists in Reading view; embedded query rendering in Live Preview remains missing |
| Tables | Cell editing, directional keyboard movement, row/column operations, edge append buttons, bounded resizing and layout Undo |
| Graph | Global/local views, filters, groups/colors, node dragging, camera/preferences persistence |
| Excalidraw drawings | Native viewing/editing for `.excalidraw` and `.excalidraw.md`: shapes, bound text, images, multipoint and bound arrows, rotation/resizing, grouping, Alt-drag or Ctrl+Alt-drag duplication, Shift axis-locked movement, curved lines/arrows, elbow arrow segment dragging, z-ordering, stroke/fill styles, opacity, Undo/Redo, compact double-click label editing, object/canvas context actions and canvas-click menu dismissal, basic SVG/PNG export and preservation of plugin data. Hand-drawn multi-pass rough rendering, a visual arrowhead picker and image cropping with lockstep resize are implemented and covered; exact Excalidraw appearance and behavior, libraries, collaboration and full plugin parity remain incomplete. |
| Workspace | Tabs, tab dragging, focused-tab navigation, saved layouts, palettes and recent vaults |
| Appearance | Signature, Elpis Gold, Love Space and Original teal, plus three additional palettes; light/dark appearance and shared native controls |
| Feature plugins | Agent, Drawboard, Read aloud and Speech to text have separate versioned native executable packages, with Settings install/disable/uninstall controls and independent CLI update/rollback. Notes, artwork and saved configuration are preserved. The host catalog recognizes these four capabilities; arbitrary third-party capabilities and Obsidian extensions are not supported. See [native packages](NATIVE_PLUGINS.md). |
| Native HTML and media in Markdown | Selected HTML formatting, images, video cards, disclosures, Mermaid diagrams and LaTeX mathematics; arbitrary browser-rendered HTML is not the rendering model |
| Existing Obsidian plugins | Unsupported; requires a JavaScript/browser runtime and API adapters |
| Agent tab | Included for terminal coding agents in the vault; it is not an Obsidian plugin runtime |
| PDF, Obsidian Canvas, Bases and complete Settings/graph parity | Missing or incomplete |

Native checks cover selected Linux X11 workflows; broader Wayland and other-platform coverage remains open. Refer to each release's BUILDINFO and notes for the checks actually performed on its exact executable.

The current lifecycle changes require remote `settings`, `agent-terminal`, `read-aloud` and `dictation` GUI checks, including active-work cancellation and re-enabling, on the exact candidate before release claims are made.
