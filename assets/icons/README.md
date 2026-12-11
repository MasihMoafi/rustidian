# Generated native icons

Raster artwork was made with the session's built-in `image_gen.imagegen` tool. No Codex CLI or separate image API was invoked. The underlying image model was not independently identified.

The workflow follows Masih's [logo skill](../../../skills/logo/SKILL.md): preserve images and prompts, select artwork, convert with SVG Studio's multicolour engine, verify genuine paths, and inspect source/vector proofs before native integration.

## Selection and conversion

- `artwork/candidate-{a,b,c}.png` and their prompts preserve three generated sheets. A was selected for its lighter rounded line work; B is angular and C heavier.
- The ambiguous folder-shaped new-tab glyph was replaced with separately generated `new-tab-original.png`. `more-original.png` supplies the three-dot note-actions menu. Both prompts are saved.
- `scripts/build-icons.mjs` extracts equal atlas cells, removes transparent margins, fits artwork proportionally into a standard viewport, then calls SVG Studio's `vectorizeMulticolourImage` with palette 2 and background removal disabled.
- `artwork/source-*.png` are normalized inputs; `artwork/traced-*.svg` are unchanged trace results. Native SVGs have only fills changed to white for egui tinting. Paths, holes, and viewBoxes are preserved.
- `manifest.json` records engine, settings, sources, adjustments, path counts, and output sizes. The native assets contain genuine paths, without embedded rasters, fonts, or active content.

## Icon meanings

| Asset | Meaning |
| --- | --- |
| `files.svg`, `search.svg` | File explorer; vault search |
| `graph.svg` | Open the global graph; generated source, SVG Studio trace and native-size proofs are in `artwork/graph-toolbar/` |
| `new-note.svg` | Create a Markdown note |
| `new-tab.svg` | Empty tab; creates no file |
| `sidebar-left.svg`, `sidebar-right.svg` | Toggle the corresponding sidebar |
| `back.svg`, `forward.svg` | Previous/next visited note |
| `reading.svg`, `edit.svg` | Enter reading/source mode |
| `more.svg` | Note-actions menu |
| `commands.svg` | Command palette |
| `outline.svg` | Decorative outline heading, not a button |
| `split.svg`, `save.svg`, `vault.svg`, `appearance.svg` | Corresponding named actions; these remain accessible through labeled menus/commands rather than ambiguous primary buttons |

## Property icons

Eight property glyphs were generated with the same built-in image tool after measuring Obsidian's properties layout. `artwork/property-sheet-original.png` and its prompt retain the selected image; the first transparent sheet was rejected for visible noise and is retained with that reason. The clean white canvas was removed by luminance coverage, then each glyph was cropped and traced through the same SVG Studio module. Only explicit fill colours change for native tinting. `manifest.json` records the preprocessing and all selected assets. The proof includes all eight property icons and their counters at native UI sizes. The logo skill's six pipeline regression checks pass.

## Explorer and disclosure icons

New Folder, Sort, Collapse All and the disclosure chevron were generated as images and traced through SVG Studio. The Files tab uses a newly generated plain folder. Originals, exact prompts, selection reasons and preprocessing are retained under artwork. There are31 distinct selected assets; reports/icon-reproduction-31.json verifies byte-for-byte reproduction of every native SVG from its selected generated source.

Close and Copy use the same generated-image workflow. Their selected monochrome SVG Studio conversion retains the generated rounded corners; two earlier multicolour proof sheets were rejected for flattening them. The prepared raster is768px and the engine’s10px padding is cropped through viewBox only. Exact settings and original artwork are retained.

## Proof and reproduction

`proof/source-vs-vector.html` compares all traces at 24/48/128/512px on light/dark surfaces with full-frame and foreground measurements. `proof/native-tints.png` compares silhouettes with the actual native tinting at 12/18/24/48px. Both were inspected for counters, silhouettes, margins, speckles, and legibility, followed by native-window review in both themes. Rust tests reject duplicated artwork across distinct icon identities and embedded rasters/text/scripts/foreign objects.

```sh
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-icons.mjs
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-atlas-icons.mjs properties
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-atlas-icons.mjs file-toolbar
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-atlas-icons.mjs files-tab
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-atlas-icons.mjs disclosure
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/build-atlas-icons.mjs code-controls
SVG_STUDIO_MODULE=/workspace/svg-wt-multicolour/mcp-server/dist/vectorize.js node scripts/prove-icons.mjs
```

Node and SVG Studio prepare artwork; the application itself remains native Rust.


## Knowledge-action artwork — 21 October

Six additional icons (Graph, Canvas, Bookmark, Daily note, Templates, Recovery) were generated with the built-in image tool and traced through the existing SVG Studio monochrome engine. The exact sheet/prompt, prepared 768px rasters, traces, options and paths are retained. Source/SVG pairs were inspected at24/48/128/512px and native tints at12/18/24/48px on both themes; counters, silhouettes and margins are preserved. The six pipeline regressions pass. Reports knowledge-icons-native-proof.png and knowledge-proof-a/b.png contain inspection crops. Release `21a1271` integrates Bookmark with the verified file-bookmark workflow. Graph, Canvas, Daily note, Templates and Recovery remain prepared artwork; their features are not implied by these assets.

## Callout artwork — 21 October

Thirteen callout symbols were generated with the built-in image tool using the knowledge sheet as a style reference, then traced through SVG Studio's existing monochrome engine. The new sheet/prompt, prepared rasters, unchanged traces and native tint variants are retained. All thirteen source/vector pairs were inspected at24/48/128/512px and native12/18/24/48px in both themes; the six pipeline checks pass. Release `21a1271` retains all thirteen callout types; native callout behavior passes in CI and locally, and dark/light/rich/wrapped-title screenshots were inspected. There are 50 selected artworks, with 45 referenced by verified source and five knowledge-action assets still prepared only.

The complete proof is now paginated at30 marks per sheet to stay below the renderer's32767px canvas limit. `proof/source-vs-vector.html` indexes every sheet, and `source-vs-vector.json` retains all measurements. Per-size render crops are intermediate output; the indexed proof sheets are the retained inspection artifact.

## Window controls and file Trash — 21 October

Minimize, Maximize and Restore come from `artwork/window-controls-sheet-original.png`; Trash comes from `artwork/trash-original.png`. Their exact built-in generation prompts, normalized source rasters, unchanged SVG Studio traces and white-fill native variants are retained in the manifest. The existing generated Close icon is reused for closing. Reproduce these four glyphs with `scripts/build-atlas-icons.mjs window-controls` and `scripts/build-atlas-icons.mjs trash` using the engine above. `proof/window-controls.html` and its PNG/JSON retain the source/vector comparison; all six logo-pipeline checks pass.

## Agent fullscreen brackets

`fullscreen.svg` and `fullscreen-exit.svg` are hand-authored geometric source SVGs, not traced generated artwork. The window-control metaphors above were illegible in the Agent terminal header at native control size, so these use conventional corner brackets instead. They need no raster reproduction step; their proof is the Agent terminal harness's native light/dark captures at both window sizes.

The installed048fced source integrates49 of54 selected artworks. Current note-aids source adds the existing generated/SVG Studio Daily note and Templates marks to their working ribbon actions, bringing source coverage to51; their native click/hover checks await the new Actions candidate. Graph, Canvas and Recovery remain prepared only. Actions39596948260 verifies the earlier99d60be app's actual hover feedback, Openbox maximize/restore, minimize/reopen, title-bar drag, edge resize and protected Close. Release verification is recorded in each release’s BUILDINFO.json.

## Tab pin — 21 October

The upright pin was generated with the built-in image tool, then traced through the existing SVG Studio monochrome engine. The noisy transparent candidate and the first thin candidate were rejected; the selected broader outline preserves its counters at12–18px. Exact prompts, original, normalized source, unchanged trace and fill-only native variant are retained in the manifest. Reproduce it with `scripts/build-atlas-icons.mjs pin`; `scripts/prove-icons.mjs pin` writes a focused proof under proof/selected-pin without replacing the complete icon index. Source/vector pairs at24/48/128/512px and native tints at12/18/24/48px in both themes were inspected. Native pin integration is local and uncompiled; artwork verification alone does not prove tab behavior.

The draft Open link icon for page previews is generated separately from the
actual Obsidian1.14.4 control, then traced by SVG Studio's existing monochrome
pipeline. Its original, exact prompt and selected source/trace are recorded in
manifest.json under pagePreviewOpen. Proof: [source/SVG and native tints](proof/selected-open-link/source-vs-vector.html).
Both-theme proof inspection passed; actual optimized-app verification is pending.

## Plain toolbar marks — 22 October

The local Settings candidate reuses the generated new-tab and vault artwork.
`manifest.json` owns `toolbarViewports`: the plus and center gear are cropped
by changing only the native SVG viewBox, leaving SVG Studio paths unchanged.
Reproduce from the named traced file, replace its viewBox with the declared
value, and replace explicit fills with white as in the existing native pipeline.
The original rasters and traces remain intact. Native light/dark inspection
is retained in reports/paired-review/after-2; this candidate is not released.
