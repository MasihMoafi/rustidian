# Rustidian feature coverage

Rustidian implements selected Obsidian-style workflows in native Rust. Full parity and an overall performance advantage have not been established.

| Area | Current coverage |
| --- | --- |
| Editing | Markdown Source/Live/Reading, syntax-highlighted text, autosave, Undo/Redo, folding, find/replace |
| Notes | Vault folders, links/backlinks, tags, properties, bookmarks, a configurable home note, daily notes, templates, recovery |
| Search | Quick search and `query` code blocks rendered as clickable matching-note lists in Reading view; embedded query rendering in Live Preview remains missing |
| Tables | Cell editing, directional keyboard movement, row/column operations, edge append buttons, bounded resizing and layout Undo |
| Graph | Global/local views, filters, groups/colors, node dragging, camera/preferences persistence |
| Excalidraw drawings | Native viewing/editing for `.excalidraw` and `.excalidraw.md`: filled shapes, container-bound multiline text, embedded raster images, paste-image insertion, multipoint lines and arrows with endpoint-binding metadata, rotation/resizing, grouping, copy/paste/cut/duplicate, Ctrl+Alt copy-drag, Shift axis-locked movement, curved lines/arrows, z-ordering, dashed/dotted strokes, solid/hatch fills, opacity, Undo/Redo and preservation of plugin data; roughjs-exact rendering, image cropping UI, libraries, export workflows, collaboration and full Excalidraw plugin parity remain incomplete |
| Workspace | Tabs, tab dragging, focused-tab navigation, saved layouts, palettes and recent vaults |
| Appearance | Four palettes with matching icons, light/dark appearance and shared native controls |
| Native HTML and media in Markdown | Selected HTML formatting, images, video cards, disclosures, Mermaid diagrams and LaTeX mathematics; arbitrary browser-rendered HTML is not the rendering model |
| Existing Obsidian plugins | Unsupported; requires a JavaScript/browser runtime and API adapters |
| Agent tab | Included for terminal coding agents in the vault; it is not an Obsidian plugin runtime |
| PDF, Obsidian Canvas, Bases and complete Settings/graph parity | Missing or incomplete |

Native checks cover selected Linux X11 workflows; broader Wayland and other-platform coverage remains open. Refer to each release's BUILDINFO and notes for the checks actually performed on its exact executable.
