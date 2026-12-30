# Rustidian palettes

Open **Settings → Appearance** and choose a palette. The same choice applies to every vault. **System** follows your desktop when it changes between light and dark.

The picker also includes Christmas, a red and green palette added after these screenshots, and Custom.

## Light

![Original teal, Love Space, Elpis Gold, Signature, Kanagawa, Midnight Ice and Forest in light mode](../../images/rustidian-palettes-light.png)

## Dark

![The same seven palettes in dark mode, with Signature selected](../../images/rustidian-palettes-dark.png)

Rustidian uses its own [palette definitions](../../../src/palette.rs) and [launcher icons](../../../assets/brand/). Elpis Gold and Kanagawa share a gold icon and have different backgrounds and accents.

## Custom colors

Choose **Custom** in the palette picker. A small CSS editor appears below it with Rustidian's default values. Change the values and choose **Apply colors**; the result applies immediately and is used the next time Rustidian opens. The exact file location is shown above the editor for people who prefer their own text editor; restart Rustidian after editing that file externally.

Use Rustidian's variables for the most predictable result:

| Variable | Controls |
| --- | --- |
| `--light-background`, `--dark-background` | Main window and document surface |
| `--light-sidebar`, `--dark-sidebar` | Sidebars and panels |
| `--light-accent`, `--dark-accent` | Links, focus and important controls |
| `--light-text`, `--dark-text` | Primary text |
| `--light-muted`, `--dark-muted` | Secondary text |

A variable without the `light-` or `dark-` prefix, such as `--background` or `--accent`, applies to both appearances. Values may be opaque hex, `rgb()` or `hsl()` colors. Simple `var()` references and fallbacks resolve when they refer to custom properties in the same file.

For CSS copied from an Obsidian theme, Rustidian recognizes these common aliases:

| Obsidian variable | Rustidian color |
| --- | --- |
| `--background-primary` | Background |
| `--background-secondary`, `--background-secondary-alt` | Sidebar |
| `--text-normal` | Primary text |
| `--text-muted`, `--text-faint` | Secondary text |
| `--text-accent`, `--link-color`, `--interactive-accent`, `--color-accent` | Accent |

Rustidian reads custom properties in `:root`, `body`, `html`, `.theme-light`, `.theme-dark` and light or dark `prefers-color-scheme` media queries. For example:

```css
.theme-dark {
  --page: #071622;
  --background-primary: var(--page);
  --text-normal: #e8f4ff;
  --text-accent: rgb(64, 180, 255);
}

@media (prefers-color-scheme: light) {
  :root {
    --page: #fff7df;
    --background-primary: var(--page);
    --text-accent: hsl(24, 80%, 34%);
  }
}
```

This is a color bridge, not a browser CSS engine. Rustidian does not load complete Obsidian themes or snippets, and it does not apply layout, typography, animation, pseudo-class or arbitrary selector CSS. Code syntax highlighting has its own fixed light and dark colors for now. Values with transparency, unresolved references or unsupported functions are rejected with an inline error instead of overwriting the saved theme.
