# Rustidian palettes

Open **Settings → Appearance** and choose a palette. The same choice applies to every vault. **System** follows your desktop when it changes between light and dark.

The picker also includes Christmas, a red and green palette added after these screenshots, and Custom.

## Light

![Original teal, Love Space, Elpis Gold, Signature, Kanagawa, Midnight Ice and Forest in light mode](../../images/rustidian-palettes-light.png)

## Dark

![The same seven palettes in dark mode, with Signature selected](../../images/rustidian-palettes-dark.png)

Rustidian uses its own [palette definitions](../../../src/palette.rs) and [launcher icons](../../../assets/brand/). Elpis Gold and Kanagawa share a gold icon and have different backgrounds and accents.

## Custom colors

Choose **Custom** in the palette picker. A CSS color editor appears below it with GitHub-style code highlighting for light and dark modes. Change `--inline-code-text` and `--inline-code-background` to style backtick spans separately from fenced code. Change the values and choose **Apply colors**; the result applies immediately and is used the next time Rustidian opens. The exact file location is shown above the editor for people who prefer their own text editor; restart Rustidian after editing that file externally.

The editor accepts color custom properties up to 512 KB. If some recognized variables are invalid but others resolve, Rustidian applies the valid colors and explains what it skipped. A file is rejected only when no recognized color variable resolves.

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

This is Obsidian-style color support, not a browser CSS engine. Rustidian does not apply layout, typography, animation, pseudo-class behavior, external resources or element-specific selectors. `hwb()`, `lab()`, `lch()`, `currentColor`, system colors, `min()`/`max()`/`clamp()` and additional interpolation spaces are outside the supported color subset. Unsupported non-color CSS is ignored; unsupported values for recognized color variables are reported in Settings.
