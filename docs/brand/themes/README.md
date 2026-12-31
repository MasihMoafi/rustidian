# Rustidian palettes

Open **Settings → Appearance** and choose a palette. The same choice applies to every vault. **System** follows your desktop when it changes between light and dark.

The picker also includes Christmas, a red and green palette added after these screenshots, and Custom.

## Light

![Original teal, Love Space, Elpis Gold, Signature, Kanagawa, Midnight Ice and Forest in light mode](../../images/rustidian-palettes-light.png)

## Dark

![The same seven palettes in dark mode, with Signature selected](../../images/rustidian-palettes-dark.png)

Rustidian uses its own [palette definitions](../../../src/palette.rs) and [launcher icons](../../../assets/brand/). Elpis Gold and Kanagawa share a gold icon and have different backgrounds and accents.

## Custom theme

Open **Settings → Appearance → Custom**, paste a stylesheet and choose **Apply theme**. The built-in starting point gives inline code its own colors and uses GitHub-style highlighting in fenced blocks. The editor shows the path to `theme.css` if you prefer to edit it in another application.

You can switch back to another palette without losing your stylesheet. Your saved font preferences return when you leave Custom.

### Fonts, spacing and width

Try this in a note with a heading and a paragraph.

```css
:root {
  --font-text-theme: "DejaVu Serif", "Liberation Serif";
  --font-monospace-theme: "DejaVu Sans Mono";
  --font-text-size: 20px;
  --line-height-normal: 1.7;
  --file-line-width: 42rem;
  --file-margins: 24px 32px;
}
```

The native editor and reader use the first available installed font from each list. Use `--font-interface-theme` for menus and controls. The native font picker uses Fontconfig to find installed families. If the system cannot find a family, Rustidian keeps your existing choice.

The width sets a maximum while **Readable line length** is on. Native layout uses the top inset and equal side gutters, then centers the column. It accepts pixels, points, percentages and relative lengths. In native layout a character unit approximates half an em. Rustidian also recognizes common font and layout declarations on `.markdown-preview-view`, `.markdown-preview-sizer`, `.markdown-rendered`, `.cm-content` and `.cm-sizer`. See Obsidian’s [typography](https://docs.obsidian.md/css/typography) and [file variables](https://docs.obsidian.md/css/file).

### Full CSS in Reading view

Turn on **Full CSS in Reading view** below the theme editor and switch to Reading view. The optional renderer applies the stylesheet to the note inside Rustidian. It supports browser layout, selectors, pseudo-elements, media queries, embedded fonts, transitions and keyframes. Turn on **Reduce motion** to stop CSS animations and transitions.

For example, add `cssclasses: [journal]` to the frontmatter of a note. These rules style its headings and arrange its blocks in two columns on wide screens.

```css
.journal h2 {
  font-family: Georgia, serif;
  border-bottom: 2px solid currentColor;
  animation: arrive 300ms ease-out;
}

@media (min-width: 900px) {
  .journal .markdown-preview-sizer {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1rem 2rem;
  }
  .journal .mod-header, .journal .el-h1 { grid-column: 1 / -1; }
}

@keyframes arrive {
  from { opacity: 0; transform: translateY(6px); }
  to { opacity: 1; transform: translateY(0); }
}
```

- The note supports `.theme-light`, `.theme-dark`, `.markdown-reading-view`, `.markdown-rendered`, `.inline-title`, `.callout`, `.task-list-item` and other [reading styles](../../../src/css_reader/base.css). Selectors that depend on Obsidian’s workspace, plugins or editor internals have no corresponding elements. The editor and surrounding controls stay native.
- Full CSS uses a separate headless browser process with a temporary profile. It looks for a standard installation of Chrome, Chromium or Brave. It uses more memory than the native view. If the renderer is unavailable, you can continue in the native reader. Find, read-aloud playback and Markdown files larger than 2 MiB use the native view.
- Use trusted stylesheets. A theme can hide or reposition content inside a note. The reader blocks remote resources and local file URLs. Use installed fonts or embed font data in the stylesheet. Raw HTML and math appear as text, images show their descriptions and external links are inactive. Turn off the switch to restore the native reader for media, diagrams or other native features.
- The editor accepts up to 512 KiB. Invalid native color values produce a warning if other rules can still apply. A rejected edit leaves the last saved file intact.

### Rustidian variables

Use Rustidian's variables for the most predictable result. Prefix any of them with `light-` or `dark-` when the two appearances need different values.

| Variables | Control |
| --- | --- |
| `--background`, `--sidebar` | Main window/document surface and sidebars |
| `--accent` | Links, focus and important controls |
| `--text`, `--muted`, `--faint` | Primary, secondary and faint text |
| `--error`, `--selection`, `--caret` | Errors, selected text and the editing caret |
| `--code-background`, `--code-text` | Code surface and text, also used for inline code unless overridden |
| `--inline-code-text`, `--inline-code-background` | Text and background of inline code only |
| `--border`, `--hover`, `--pressed` | Control borders and interaction fills |
| `--scroll-handle`, `--scroll-track` | Scrollbar handle and track |
| `--h1` … `--h6` | Heading text |
| `--bold`, `--italic`, `--strikethrough`, `--highlight` | Emphasis and default `==highlight==` color |
| `--blockquote-text`, `--blockquote-background`, `--blockquote-border` | Quote text, fill and edge |
| `--table-text`, `--table-border`, `--table-header-background`, `--table-header-text`, `--table-row-alt`, `--table-row-hover` | Table colors |
| `--graph-text`, `--graph-line`, `--graph-node`, `--graph-focused`, `--graph-unresolved`, `--graph-tag`, `--graph-attachment` | Graph labels, edges and node kinds |
| `--syntax-normal`, `--syntax-comment`, `--syntax-function`, `--syntax-important`, `--syntax-keyword`, `--syntax-operator`, `--syntax-property`, `--syntax-punctuation`, `--syntax-string`, `--syntax-tag`, `--syntax-value` | Code-token colors |

For example:

```css
:root {
  --background: #f7f6f2;
  --accent: #0e757c;
  --bold: #7a3ea0;
}

:root {
  --dark-background: #171b1d;
  --dark-accent: #65b7b6;
  --dark-syntax-keyword: #ff4fd8;
}
```

### Obsidian color variables

Rustidian also recognizes the color variables commonly used by Obsidian themes. Rustidian's names win when both forms are present.

| Obsidian variables | Rustidian color |
| --- | --- |
| `--background-primary` | Background |
| `--background-secondary`, `--background-secondary-alt` | Sidebar |
| `--text-normal`, `--text-muted`, `--text-faint` | Text and secondary text |
| `--text-accent`, `--link-color`, `--interactive-accent`, `--color-accent` | Accent |
| `--text-error`, `--text-selection`, `--caret-color` | Error, selection and caret |
| `--code-background`, `--code-bg`, `--text-code` | Code surface or inline code text |
| `--code-normal`, `--code-comment`, `--code-function`, `--code-important`, `--code-keyword`, `--code-operator`, `--code-property`, `--code-punctuation`, `--code-string`, `--code-tag`, `--code-value` | Code-token colors |
| `--h1-color` … `--h6-color` | Heading text |
| `--bold-color`, `--text-bold`, `--italic-color`, `--text-italic`, `--strikethrough-color`, `--text-highlight-bg` | Emphasis and default highlight |
| `--blockquote-color`, `--text-blockquote`, `--blockquote-background-color`, `--blockquote-border-color` | Quote colors |
| `--table-text-color`, `--table-border-color`, `--table-header-background`, `--table-header-color`, `--background-table-rows`, `--table-row-alt-background`, `--table-row-background-hover` | Table colors |
| `--graph-text`, `--graph-line`, `--graph-node`, `--graph-node-focused`, `--graph-node-unresolved`, `--graph-node-tag`, `--graph-node-attachment` | Graph colors |
| `--background-modifier-border*`, `--divider-color` | Borders/dividers |
| `--background-modifier-hover`, `--background-modifier-active-hover` | Hover and pressed fills |
| `--scrollbar-thumb-bg`, `--scrollbar-active-thumb-bg`, `--scrollbar-bg` | Scrollbar colors |

### Scopes and values

Rustidian reads custom properties in `:root`, `html`, `body`, exact `.theme-light` and `.theme-dark` selectors, matching `html[data-theme="light"]`/`html[data-theme="dark"]` forms, `@layer` blocks, and light or dark `prefers-color-scheme` media queries. Optional theme-variant classes are not guessed: a compound such as `.theme-dark.minimal-dark-black` is skipped because Rustidian cannot know whether that class is active.

The cascade is flattened into light and dark values: a mode-specific declaration wins over an unconditional declaration for the same variable, and the later declaration wins within the same scope. Rustidian's native variable names win over Obsidian aliases. This is intentionally not browser specificity or inheritance.

Supported values include:

- hex colors with three, four, six or eight digits;
- `rgb()`/`rgba()` in comma or space-slash form;
- `hsl()`/`hsla()` with `deg`, `rad`, `turn` or `grad` hue units;
- `oklch()`;
- `transparent` and the CSS named colors;
- nested `var()` references and fallbacks;
- unit-aware `calc()` arithmetic inside color channels;
- `color-mix()` in `srgb`, `srgb-linear` or `oklch`;
- `light-dark()`.

For example:

```css
body {
  --accent-h: 174;
  --accent-s: 72%;
  --accent-l: 50%;
  --color-red-rgb: 255, 32, 96;
}

.theme-dark {
  --page: #071622;
  --background-primary: var(--page);
  --accent: hsl(var(--accent-h), var(--accent-s), calc(var(--accent-l) - 10%));
  --code-string: rgba(var(--color-red-rgb), .9);
  --h2-color: color-mix(in srgb, #0000ff 25%, #ff0000);
}

@media (prefers-color-scheme: light) {
  :root {
    --background-primary: #fff7df;
    --background-secondary: light-dark(#eee0b8, #031018);
  }
}
```

The native color parser skips unsupported values and reports them in Settings. Full CSS uses the installed browser’s color functions and cascade for the rendered note.
