# Rustidian Draw Board — Full Excalidraw Parity Specification

Goal: Make Rustidian's built-in `.excalidraw` / `.excalidraw.md` draw board (`src/excalidraw.rs`, `src/excalidraw_ui.rs`, and modular helpers if needed) match **Excalidraw** in layout, visual fidelity, interaction model, and feature set — preserving full `.excalidraw` JSON schema compatibility.

## 1. Layout & Chrome (Exact Excalidraw Spatial Model)
- **Top-center floating toolbar**:
  - Tool lock (`Q`), divider
  - Hand (`H`), Select (`V`/`1`), Rectangle (`R`/`2`), Diamond (`D`/`3`), Ellipse (`O`/`4`), Arrow (`A`/`5`), Line (`L`/`6`), Freedraw (`P`/`7`), Text (`T`/`8`), Image (`9`), Eraser (`E`/`0`), Frame (`F`), Laser pointer (`K`)
  - Clean Excalidraw-style icons with subtle number badges, active highlight pill, keyboard shortcut tooltips.
- **Left floating properties panel** (NOT a cramped horizontal strip under the top bar!):
  - Appears on the left side when a drawing tool is active or one or more elements are selected.
  - Sections (contextual to active tool / selection, matching Excalidraw):
    1. **Stroke**: 5 quick swatches + hex/custom color picker.
    2. **Background**: Transparent + 5 quick pastel swatches + custom color picker.
    3. **Fill**: Hachure, Cross-hatch, Solid (actually rendered AND persisted as `fillStyle`: `"hachure" | "cross-hatch" | "solid"`).
    4. **Stroke width**: Thin (1), Bold (2), Extra bold (4).
    5. **Stroke style**: Solid, Dashed, Dotted.
    6. **Sloppiness**: Architect (`roughness: 0`), Artist (`roughness: 1`), Cartoonist (`roughness: 2`) — actually drives rough rendering amplitude & multi-pass wobble!
    7. **Edges**: Sharp (`roundness: null`) vs Round (`roundness: { "type": 3 }` for shapes, `{ "type": 2 }` for lines/arrows).
    8. **Arrow type** (for arrows/lines): Sharp, Curved (Catmull-Rom / quadratic spline with `roundness: { "type": 2 }`), Elbow (orthogonal right-angle routing with `elbowed: true`).
    9. **Arrowheads** (for arrows): Start arrowhead & End arrowhead selectors (`null`, `"arrow"`, `"bar"`, `"dot"`, `"triangle"`, `"triangle_outline"`, `"circle"`, `"circle_outline"`, `"diamond"`, `"diamond_outline"`, `"crowfoot_one"`, `"crowfoot_many"`, `"crowfoot_one_or_many"`).
    10. **Text** (for text/bound text): Font family (Excalifont/Hand-drawn `5`/`1`, Helvetica/Normal `2`, Cascadia/Code `3`), Font size (S 16 / M 20 / L 28 / XL 36), Text align (Left / Center / Right).
    11. **Opacity**: 0–100 slider.
    12. **Layers**: Send to back, Send backward, Bring forward, Bring to front (`Ctrl+Shift+[`, `Ctrl+[`, `Ctrl+]`, `Ctrl+Shift+]`).
    13. **Align & Distribute** (when 2+ elements selected): Align left/center/right, top/middle/bottom; Distribute horizontally/vertically (when 3+ selected).
    14. **Actions**: Duplicate (`Ctrl+D`), Delete (`Del`/`Backspace`), Link (`Ctrl+K`), Lock/Unlock (`Ctrl+Shift+L`), Group/Ungroup (`Ctrl+G` / `Ctrl+Shift+G`), Flip Horizontal (`Shift+H`), Flip Vertical (`Shift+V`).
- **Top-left hamburger menu**:
  - Open / Save / Export PNG / Export SVG / Copy as PNG / Copy as SVG
  - Reset canvas / Clear canvas
  - Toggle Grid (`Ctrl+'`), Snap to objects (`Alt+S`), Zen mode (`Alt+Z`), View mode (`Alt+R`), Dark/Light canvas mode, Canvas background swatches, Switch to Markdown source.
- **Bottom-left bar**: Zoom out (`-`), Zoom % button (click to reset 100%, `Ctrl+0`), Zoom in (`+`), Undo (`Ctrl+Z`), Redo (`Ctrl+Shift+Z` / `Ctrl+Y`).
- **Bottom-right**: Help (`?`) opening a keyboard-shortcuts overlay.

## 2. Core Drawing & Curve Editing Parity (Critical!)
- **Curved & Multi-point Lines/Arrows**:
  - Creating an arrow/line: click-drag creates a 2-point segment; clicking multiple times creates a multi-point polyline/curve (Esc/Enter/double-click finishes).
  - **Point / Curve editing mode**: Selecting a line or arrow shows draggable endpoint handles AND midpoint-insertion ghost handles (or double-click / Enter on a selected arrow/line enters point-edit mode):
    - Dragging a midpoint handle inserts a bend control point and curves the arrow smoothly (when Arrow type = Curved) or bends the polyline (when Sharp) or adjusts elbow segments (when Elbow).
    - Dragging existing points reshapes the curve live; Delete removes a selected intermediate point.
    - Curve rendering uses smooth Catmull-Rom / cubic Bezier interpolation matching Excalidraw's `roundness` behavior; arrowheads orient along the true tangent of the curve at start/end!
  - **Elbow arrows**: Orthogonal horizontal/vertical segments with clean 90° routing and binding to shape edges.
- **Arrow binding & snapping**:
  - Dragging an arrow endpoint near a rectangle/diamond/ellipse/frame highlights the target shape and binds `startBinding` / `endBinding` (`elementId`, `focus`, `gap`, `fixedPoint`).
  - Moving/resizing a bound shape updates connected arrow endpoints live.
  - Double-clicking an arrow adds/edits a bound label centered on the arrow path.
- **Shapes, Text, Freedraw, Images, Frames, Laser, Eraser**:
  - Rectangles, Diamonds, Ellipses with accurate hit-testing, rotation, 8-handle resize (Shift preserves aspect ratio, Alt resizes from center), rounded corners, and double-click bound text inside any shape.
  - Freedraw: smooth pressure/velocity-tapered strokes (or clean smoothed polyline with stroke width & sloppiness) saved as `freedraw` elements.
  - Text: inline multi-line editing, font family/size/alignment, auto-sizing width/height, `Ctrl+Enter` or click-outside commits.
  - Image tool (`9`): opens native file picker (or drag-and-drop / paste) and embeds into `files` map + `image` element with aspect-ratio-preserving resize.
  - Frame tool (`F`): creates `frame` containers with editable top-left frame label, clips/groups child elements (`frameId`), moves children with frame.
  - Laser pointer (`K`): ephemeral fading red trail on canvas (does not dirty document).
  - Eraser (`E`/`0`): drag-sweep highlights elements to erase with dimmed preview, deletes on pointer release with single undo step.
- **Copy/Paste Styles**: `Ctrl+Alt+C` copies style properties; `Ctrl+Alt+V` applies them to selected elements.
- **Grid & Smart Guides / Object Snapping**: Optional visible dot/line grid with snap-to-grid, plus alignment guide lines when dragging near other elements' edges/centers.
- **Export**: Export visible/selected scene to valid SVG and PNG files.

## 3. Quality, Modularity, and Verification
- Keep code modular (`src/excalidraw.rs`, `src/excalidraw_ui.rs`, and focused submodules under `src/excalidraw/` if `excalidraw_ui.rs` grows further).
- Write unit tests for:
  - Curve interpolation & midpoint insertion / tangent arrowhead angles
  - Elbow arrow orthogonal routing
  - Fill styles (`hachure`, `cross-hatch`, `solid`) & roughness levels (0/1/2)
  - Arrowhead types, Frame containment, Align/Distribute, Lock, Flip H/V, Copy/Paste styles, SVG/PNG export
  - JSON round-trip preserving all Excalidraw fields without data loss
- Run `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, and capture a real rendered screenshot of a rich board (curved arrows, elbow arrows, hachure/cross-hatch/solid shapes, frames, left properties panel, top toolbar) to visually verify parity.
