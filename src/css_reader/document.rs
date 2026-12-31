//! Emit only the elements used by the reader. Note HTML is always text.
use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};
use rustidian::{callouts::Callout, editor::markdown_options};
use std::fmt::Write;

pub(super) const STYLE: &str = include_str!("base.css");

fn escape(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

fn internal(target: &str) -> bool {
    let Some(decoded) = rustidian::paths::decode(target) else {
        return false;
    };
    let path = decoded.trim();
    !path.is_empty()
        && !path.starts_with(['/', '~'])
        && !path.contains([':', '\\', '%', '|'])
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|part| part.trim() == "..")
}

// toggle_task counts parent Markdown only. Match on original byte positions
// so an escaped child layout cannot move a checkbox to another line.
fn task_offsets(source: &str) -> Vec<usize> {
    let (parent, fragments) = rustidian::html_layout::reading_source(source);
    let mut fragments = fragments.iter().peekable();
    let mut origin = (0, 0);
    Parser::new_ext(&parent, markdown_options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            if !matches!(event, Event::TaskListMarker(_)) {
                return None;
            }
            while let Some(fragment) = fragments.next_if(|item| item.placeholder_end <= range.start)
            {
                origin = (fragment.range.end, fragment.placeholder_end);
            }
            Some(origin.0 + (range.start - origin.1))
        })
        .collect()
}

fn marked(out: &mut String, mut text: &str) {
    while let Some((before, tail)) = text.split_once("==")
        && let Some((mark, after)) = tail.split_once("==")
    {
        escape(out, before);
        if mark.is_empty() {
            out.push_str("====");
        } else {
            out.push_str("<mark>");
            escape(out, mark);
            out.push_str("</mark>");
        }
        text = after;
    }
    escape(out, text);
}

fn heading(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "h1",
        HeadingLevel::H2 => "h2",
        HeadingLevel::H3 => "h3",
        HeadingLevel::H4 => "h4",
        HeadingLevel::H5 => "h5",
        HeadingLevel::H6 => "h6",
    }
}

fn open(out: &mut String, tag: &'static str) -> &'static str {
    write!(out, "<{tag}>").unwrap();
    tag
}

fn add_classes(out: &mut String, value: &serde_yaml_ng::Value) {
    if let Some(names) = value.as_str() {
        for name in names.split(|c: char| c == ',' || c.is_whitespace()) {
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            {
                out.push(' ');
                out.push_str(name);
            }
        }
    }
}

pub(super) fn color_css(color: egui::Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn code(
    out: &mut String,
    body: &str,
    language: &str,
    dark: bool,
    colors: crate::theme::custom::SyntaxColors,
) {
    let mut previous = 0;
    for token in crate::syntax::reading_tokens(body, language, dark, colors) {
        escape(out, &body[previous..token.range.start]);
        write!(
            out,
            r#"<span class="token" style="--rustidian-token:{}">"#,
            color_css(token.color)
        )
        .unwrap();
        previous = token.range.end;
        escape(out, &body[token.range]);
        out.push_str("</span>");
    }
    escape(out, &body[previous..]);
}

pub(super) fn markup(
    title: &str,
    source: &str,
    inline_title: bool,
    dark: bool,
    colors: crate::theme::custom::SyntaxColors,
) -> String {
    let properties = rustidian::metadata::frontmatter(source).ok().flatten();
    let mut out = String::with_capacity(source.len() + 512);
    out.push_str(r#"<div class="workspace-leaf-content" data-type="markdown" data-mode="preview"><div class="view-content"><div class="markdown-reading-view"><div class="markdown-preview-view markdown-rendered is-readable-line-width"#);
    let source = if let Some(properties) = properties {
        for (key, value) in &properties.values {
            if matches!(key.as_str(), Some("cssclasses" | "cssclass")) {
                if let Some(classes) = value.as_sequence() {
                    for class in classes {
                        add_classes(&mut out, class);
                    }
                } else {
                    add_classes(&mut out, value);
                }
            }
        }
        &source[properties.range.end..]
    } else {
        source
    };
    out.push_str(r#""><div class="markdown-preview-sizer markdown-preview-section">"#);
    if inline_title {
        out.push_str(r#"<div class="mod-header"><div class="inline-title" dir="auto">"#);
        escape(&mut out, title);
        out.push_str("</div></div>");
    }
    let tasks = if source.contains("[ ]") || source.contains("[x]") || source.contains("[X]") {
        task_offsets(source)
    } else {
        Vec::new()
    };
    let mut stack = Vec::new();
    let mut header_end = 0;
    let mut alignments = Vec::new();
    let mut column = 0;
    let mut in_head = false;
    let mut in_code = false;
    let mut language = String::new();
    let mut code_body = String::new();
    let options = markdown_options() | Options::ENABLE_WIKILINKS;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if range.end <= header_end
            && matches!(
                event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::InlineHtml(_)
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
                    | Event::SoftBreak
                    | Event::HardBreak
                    | Event::Start(
                        Tag::Link { .. }
                            | Tag::Image { .. }
                            | Tag::Strong
                            | Tag::Emphasis
                            | Tag::Strikethrough
                    )
                    | Event::End(
                        TagEnd::Link
                            | TagEnd::Image
                            | TagEnd::Strong
                            | TagEnd::Emphasis
                            | TagEnd::Strikethrough
                    )
            )
        {
            continue;
        }
        match event {
            Event::Start(tag) => {
                if stack.is_empty() {
                    let block = match &tag {
                        Tag::Heading { level, .. } => heading(*level),
                        Tag::BlockQuote(_) => "blockquote",
                        Tag::List(Some(_)) => "ol",
                        Tag::List(None) => "ul",
                        Tag::Table(_) => "table",
                        Tag::CodeBlock(_) => "pre",
                        Tag::HtmlBlock => "html",
                        _ => "p",
                    };
                    write!(out, "<div class=\"el-{block}\" dir=\"auto\">").unwrap();
                }
                let close = match tag {
                    Tag::Paragraph => open(&mut out, "p"),
                    Tag::Heading { level, .. } => open(&mut out, heading(level)),
                    Tag::Strong => open(&mut out, "strong"),
                    Tag::Emphasis => open(&mut out, "em"),
                    Tag::Strikethrough => open(&mut out, "del"),
                    Tag::BlockQuote(_) => {
                        if let Some(model) = Callout::from_range(source, range) {
                            header_end = model.header.end;
                            let (tag, head, state) = match model.folded {
                                Some(true) => ("details", "summary", ""),
                                Some(false) => ("details", "summary", " open"),
                                None => ("div", "div", ""),
                            };
                            write!(out, "<{tag} class=\"callout\" data-callout=\"{}\"{state}><{head} class=\"callout-title\"><span class=\"callout-title-inner\">", model.identifier).unwrap();
                            escape(&mut out, &model.title);
                            write!(out, "</span></{head}><div class=\"callout-content\">").unwrap();
                            if model.folded.is_some() {
                                "</div></details>"
                            } else {
                                "</div></div>"
                            }
                        } else {
                            open(&mut out, "blockquote")
                        }
                    }
                    Tag::List(Some(n)) => {
                        write!(out, "<ol start=\"{n}\">").unwrap();
                        "ol"
                    }
                    Tag::List(None) => open(&mut out, "ul"),
                    Tag::Item => {
                        let marker = tasks.partition_point(|&offset| offset < range.start);
                        if let Some(&offset) = tasks.get(marker)
                            && offset < range.end
                            && !source.as_bytes()[range.start..offset].contains(&b'\n')
                        {
                            let (class, state) = if source[offset..].starts_with("[ ]") {
                                ("", " ")
                            } else {
                                (" is-checked", "x")
                            };
                            write!(
                                out,
                                "<li class=\"task-list-item{class}\" data-task=\"{state}\">"
                            )
                            .unwrap();
                            "li"
                        } else {
                            open(&mut out, "li")
                        }
                    }
                    Tag::CodeBlock(kind) => {
                        in_code = true;
                        language.clear();
                        code_body.clear();
                        out.push_str("<pre><code");
                        if let CodeBlockKind::Fenced(info) = kind
                            && let Some(lang) = info.split_whitespace().next()
                            && lang
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b"-_+".contains(&c))
                        {
                            language.push_str(lang);
                            write!(out, " class=\"language-{lang}\"").unwrap();
                        }
                        out.push('>');
                        "</code></pre>"
                    }
                    Tag::Link {
                        dest_url,
                        link_type,
                        ..
                    } => {
                        let target = dest_url.trim();
                        if link_type != LinkType::Email && internal(target) {
                            out.push_str(
                                r#"<a class="internal-link" role="link" tabindex="0" data-href=""#,
                            );
                            escape(&mut out, target);
                            out.push_str("\">");
                            "a"
                        } else {
                            out.push_str(r#"<span class="external-link">"#);
                            "span"
                        }
                    }
                    Tag::Image { .. } => {
                        out.push_str(r#"<span class="image-embed">"#);
                        "span"
                    }
                    Tag::Table(cols) => {
                        alignments = cols;
                        open(&mut out, "table");
                        "</tbody></table>"
                    }
                    Tag::TableHead => {
                        in_head = true;
                        column = 0;
                        out.push_str("<thead><tr>");
                        "</tr></thead><tbody>"
                    }
                    Tag::TableRow => {
                        column = 0;
                        open(&mut out, "tr")
                    }
                    Tag::TableCell => {
                        let tag = if in_head { "th" } else { "td" };
                        let align = match alignments.get(column) {
                            Some(Alignment::Center) => "center",
                            Some(Alignment::Right) => "right",
                            Some(Alignment::Left) => "left",
                            _ => "start",
                        };
                        column += 1;
                        write!(out, "<{tag} class=\"align-{align}\">").unwrap();
                        tag
                    }
                    Tag::HtmlBlock => open(&mut out, "pre"),
                    _ => open(&mut out, "span"),
                };
                stack.push(close);
            }
            Event::End(tag) => {
                match tag {
                    TagEnd::TableHead => in_head = false,
                    TagEnd::CodeBlock => {
                        in_code = false;
                        code(&mut out, &code_body, &language, dark, colors);
                    }
                    _ => {}
                }
                if let Some(name) = stack.pop() {
                    if name.starts_with('<') {
                        out.push_str(name);
                    } else {
                        write!(out, "</{name}>").unwrap();
                    }
                    if stack.is_empty() {
                        out.push_str("</div>");
                    }
                }
            }
            Event::TaskListMarker(checked) => {
                if let Ok(index) = tasks.binary_search(&range.start) {
                    let state = if checked { " checked" } else { "" };
                    write!(out, "<input class=\"task-list-item-checkbox\" type=\"checkbox\" aria-label=\"Toggle task\" data-task-index=\"{index}\"{state}> ").unwrap();
                } else {
                    escape(&mut out, &source[range]);
                }
            }
            Event::Code(code) => {
                out.push_str("<code>");
                escape(&mut out, &code);
                out.push_str("</code>");
            }
            Event::Text(text) if in_code => code_body.push_str(&text),
            Event::Text(text) => marked(&mut out, &text),
            Event::Html(text) | Event::InlineHtml(text) => escape(&mut out, &text),
            Event::InlineMath(math) | Event::DisplayMath(math) => {
                out.push_str("<span class=\"math\">");
                escape(&mut out, &math);
                out.push_str("</span>");
            }
            Event::SoftBreak | Event::HardBreak => out.push_str("<br>"),
            Event::Rule => out.push_str("<hr>"),
            _ => {}
        }
    }
    out.push_str("</div></div></div></div></div>");
    out
}

#[cfg(test)]
mod tests {
    fn markup(title: &str, source: &str, inline_title: bool) -> String {
        super::markup(title, source, inline_title, false, Default::default())
    }

    #[test]
    fn note_classes_are_data_and_code_keeps_its_syntax_tokens() {
        let html = markup(
            "Field",
            "---\ncssclasses: [wide, journal, 'bad\"name']\n---\n~~~rust\nlet name = \"<text>\";\n~~~",
            false,
        );
        assert!(html.contains("is-readable-line-width wide journal\""));
        assert!(!html.contains("bad\"name"));
        assert!(html.contains("class=\"token\""));
        assert!(html.contains("&lt;text&gt;"));
    }

    #[test]
    fn note_content_cannot_add_elements_or_actions() {
        let html = markup(
            "<script>",
            r#"<iframe src="file:///etc/passwd"></iframe>

<img onerror="x"> [x](javascript:alert) [x](%2Fetc/passwd) [x](//example.org) ![alt](https://example.org/a.png) [x](../outside) <user@example.org>"#,
            true,
        );
        assert!(html.contains("&lt;script&gt;") && html.contains("&lt;iframe"));
        assert!(html.contains("alt"));
        for forbidden in [
            "<script",
            "<iframe",
            "<img",
            "data-href",
            " href=",
            "<input",
        ] {
            assert!(!html.contains(forbidden), "{html}");
        }
    }

    #[test]
    fn task_indexes_match_native_edits_after_child_layouts() {
        let source = "---\ntags: [a]\n---\n- [ ] first\n\n<details>\n\n- [ ] hidden\n\n</details>\n\n- [x] last\n";
        let html = markup("Note", source, false);
        assert_eq!(html.matches("data-task-index=").count(), 2, "{html}");
        assert!(html.contains("data-task-index=\"1\" checked"));
        let mut edited = source.to_owned();
        assert!(rustidian::editor::toggle_task(&mut edited, 1));
        assert_eq!(edited, source.replace("[x] last", "[ ] last"));
    }

    #[test]
    fn themes_can_select_note_blocks_and_safe_links() {
        let html = markup(
            "A & B",
            "> [!note]- Fold\n\n# Title\n\n> [!tip] Try\n> [[Note|Alias]]\n\n|A|B|\n|---|---:|\n|1|2|\n\n~~~rust\nplain\n~~~\n\n~~~text\n==literal==\n~~~",
            true,
        );
        for expected in [
            "A &amp; B",
            "</details>",
            "el-h1",
            "data-callout=\"tip\"",
            "data-href=\"Note\">Alias</a>",
            "<thead><tr>",
            "</thead><tbody>",
            "align-right",
            "language-rust",
            "plain",
            "==literal==",
        ] {
            assert!(html.contains(expected), "{expected} in {html}");
        }
    }
}
