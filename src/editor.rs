//! Source-preserving Markdown decorations and character-indexed editing commands.
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

pub fn markdown_options() -> Options {
    Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
}

/// The Markdown paragraph containing a byte position, without its trailing line break.
/// A caret at the end of the paragraph's last visible character still counts as inside it.
pub fn paragraph_range_at(text: &str, byte: usize) -> Option<Range<usize>> {
    let at_line_start = byte == 0 || text.as_bytes().get(byte.wrapping_sub(1)) == Some(&b'\n');
    Parser::new_ext(text, markdown_options())
        .into_offset_iter()
        .find_map(|(event, range)| {
            if !matches!(event, Event::Start(Tag::Paragraph)) {
                return None;
            }
            let inside = range.contains(&byte) || (byte == range.end && !at_line_start);
            if !inside {
                return None;
            }
            let len = text[range.clone()].trim_end_matches(['\r', '\n']).len();
            (len > 0).then_some(range.start..range.start + len)
        })
}

/// Heading sections in byte ranges, ordered as they appear. A section ends before the
/// next heading of the same or a higher level; trailing line breaks stay unselected.
fn sections(text: &str) -> Vec<(usize, Range<usize>)> {
    let headings: Vec<_> = Parser::new_ext(text, markdown_options())
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Start(Tag::Heading { level, .. }) => Some((level as usize, range.start)),
            _ => None,
        })
        .collect();
    headings
        .iter()
        .enumerate()
        .map(|(index, (level, start))| {
            let end = headings[index + 1..]
                .iter()
                .find_map(|(next, start)| (*next <= *level).then_some(*start))
                .unwrap_or(text.len());
            let len = text[*start..end].trim_end_matches(['\r', '\n']).len();
            (*level, *start..*start + len)
        })
        .collect()
}

/// The paragraph selection for a byte position, expanded to its enclosing heading
/// section when the current selection already exactly matches the previous target.
pub fn expanding_paragraph_range_at(
    text: &str,
    byte: usize,
    selected: Option<Range<usize>>,
) -> Option<Range<usize>> {
    let paragraph = paragraph_range_at(text, byte)?;
    let sections = sections(text);
    let containing = |range: &Range<usize>| range.contains(&byte) || byte == range.end;
    if selected.as_ref() == Some(&paragraph) {
        return Some(
            sections
                .iter()
                .filter(|(_, range)| containing(range))
                .max_by_key(|(_, range)| range.start)
                .map_or(paragraph, |(_, range)| range.clone()),
        );
    }
    if let Some(index) = sections
        .iter()
        .position(|(_, range)| containing(range) && selected.as_ref() == Some(range))
    {
        let level = sections[index].0;
        return Some(
            sections[..index]
                .iter()
                .rev()
                .find(|(parent, _)| *parent < level)
                .map_or_else(|| sections[index].1.clone(), |(_, range)| range.clone()),
        );
    }
    Some(paragraph)
}

pub fn link_at(text: &str, caret: usize) -> Option<String> {
    let byte = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(i, _)| i);
    if let Some((_, target)) = crate::vault::wiki_spans(text)
        .into_iter()
        .find(|(range, _)| range.contains(&byte) || range.end == byte)
    {
        return Some(target);
    }
    Parser::new(text)
        .into_offset_iter()
        .find_map(|(event, range)| {
            if let Event::Start(Tag::Link { dest_url, .. }) = event
                && (range.contains(&byte) || range.end == byte)
            {
                Some(dest_url.into_string())
            } else {
                None
            }
        })
}

/// The target when the text is nothing but one link, such as a table cell
/// `[Sat · Nov 7](Journal/2026-11-07.md)`: a plain click there follows it.
pub fn sole_link(text: &str) -> Option<String> {
    let text = text.trim();
    let whole = 0..text.len();
    if text.is_empty() {
        return None;
    }
    if let Some((range, target)) = crate::vault::wiki_spans(text).into_iter().next() {
        return (range == whole).then_some(target);
    }
    Parser::new(text)
        .into_offset_iter()
        .find_map(|(event, range)| match event {
            Event::Start(Tag::Link { dest_url, .. }) if range == whole => {
                Some(dest_url.into_string())
            }
            _ => None,
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub heading: u8,
    pub strong: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub math: bool,
    pub link: bool,
    pub hidden: bool,
    pub quote: bool,
    pub bullet: bool,
    pub bullet_depth: u16,
    pub task_marker: bool,
    pub task_depth: u16,
    pub task_checked: bool,
    pub highlight: Option<crate::highlight::Rgba>,
    pub native_highlight: Option<crate::highlight::NativeColor>,
    /// A bare `==highlight==` or `<mark>` span with no explicit color.
    pub default_mark: bool,
    pub html: crate::inline_style::Style,
    pub property: bool,
    pub image: bool,
    pub marker: bool,
    pub color_marker: bool,
    pub quote_marker: bool,
    pub block_code: bool,
    pub fence: bool,
    pub callout_header: bool,
    pub html_break: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

#[derive(Default)]
pub struct Markdown {
    pub spans: Vec<Span>,
    pub heading_starts: Vec<usize>,
    pub item_starts: Vec<usize>,
    pub quotes: Vec<QuotePrefix>,
    pub setext_markers: Vec<Range<usize>>,
    pub code_blocks: Vec<CodeBlock>,
    pub tables: Vec<crate::tables::Table>,
    pub callouts: Vec<crate::callouts::Callout>,
    pub tasks: Vec<Task>,
    pub highlights: Vec<Range<usize>>,
    pub maths: Vec<crate::math::Span>,
    /// Byte ranges inside `align="center"` HTML.
    pub html_centered: Vec<Range<usize>>,
    pub html_right: Vec<Range<usize>>,
    /// Lines made only of HTML wrapper tags, each with its newline.
    pub html_tag_lines: Vec<Range<usize>>,
    pub html_blocks: Vec<crate::html_layout::Element>,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub marker_start: usize,
    pub prefix: Range<usize>,
    pub character: usize,
    pub checked: bool,
}

#[derive(Clone, Debug)]
pub struct CodeBlock {
    pub range: Range<usize>,
    pub opening: Range<usize>,
    pub closing: Option<Range<usize>>,
    pub language: String,
}

impl CodeBlock {
    /// The caller supplies a fenced-block range from the Markdown parser.
    pub fn fenced(text: &str, range: Range<usize>, language: String) -> Self {
        let opening_end = text[range.clone()]
            .find('\n')
            .map_or(range.end, |end| range.start + end);
        let opening = range.start..opening_end;
        let fence = text.as_bytes()[range.start];
        let fence_len = text[opening.clone()]
            .bytes()
            .take_while(|byte| *byte == fence)
            .count();
        let trimmed = text[range.clone()].trim_end_matches(['\r', '\n']);
        let closing = trimmed.rfind('\n').and_then(|line| {
            let last = &trimmed[line + 1..];
            let marker = last.trim_start_matches(' ');
            let count = marker.bytes().take_while(|byte| *byte == fence).count();
            (last.len() - marker.len() <= 3
                && count >= fence_len
                && marker[count..].trim_matches([' ', '\t']).is_empty())
            .then_some(range.start + line + 1..range.start + trimmed.len())
        });
        Self {
            range,
            opening,
            closing,
            language,
        }
    }

    /// Copy the original code bytes, excluding only its Markdown fences.
    pub fn content<'a>(&self, source: &'a str) -> Option<&'a str> {
        source.get(self.content_range(source)?)
    }

    pub fn content_range(&self, source: &str) -> Option<Range<usize>> {
        let start =
            self.opening.end + usize::from(source.as_bytes().get(self.opening.end) == Some(&b'\n'));
        let end = self
            .closing
            .as_ref()
            .map_or(self.range.end, |closing| closing.start);
        source.get(start..end)?;
        Some(start..end)
    }
}

#[derive(Clone, Debug)]
pub struct QuotePrefix {
    pub range: Range<usize>,
    pub depth: usize,
}

#[derive(Clone, Debug)]
pub struct LinkCompletion {
    pub query: String,
    pub range: Range<usize>,
}

pub fn link_completion(text: &str, caret: usize) -> Option<LinkCompletion> {
    let caret = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(i, _)| i);
    let line_start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..caret];
    let start = line_start + line.rfind("[[")?;
    let query = &text[start + 2..caret];
    if query.contains("]]")
        || query.contains('|')
        || text[..start]
            .chars()
            .rev()
            .take_while(|c| *c == '\\')
            .count()
            % 2
            == 1
    {
        return None;
    }
    if line[..start - line_start]
        .bytes()
        .filter(|b| *b == b'`')
        .count()
        % 2
        == 1
    {
        return None;
    }
    if Markdown::parse(text)
        .spans
        .iter()
        .any(|span| span.range.contains(&start) && span.style.code)
    {
        return None;
    }
    let line_end = text[caret..]
        .find('\n')
        .map_or(text.len(), |offset| caret + offset);
    let end = text[caret..line_end]
        .find("]]")
        .map_or(caret, |offset| caret + offset + 2);
    Some(LinkCompletion {
        query: query.into(),
        range: start..end,
    })
}

pub fn complete_link(text: &mut String, completion: &LinkCompletion, target: &str) -> usize {
    if text
        .get(completion.range.clone())
        .is_none_or(|source| !source.starts_with("[["))
    {
        return text.chars().count();
    }
    let prefix = text[..completion.range.start].chars().count();
    let suffix = text
        .get(completion.range.clone())
        .and_then(|source| source.strip_prefix("[[")?.strip_suffix("]]"))
        .and_then(|inner| {
            inner
                .char_indices()
                .find(|(offset, character)| {
                    *character == '|'
                        && inner[..*offset]
                            .chars()
                            .rev()
                            .take_while(|character| *character == '\\')
                            .count()
                            % 2
                            == 0
                })
                .map(|(offset, _)| &inner[offset..])
        })
        .unwrap_or("");
    let replacement = format!("[[{target}{suffix}]]");
    let caret = prefix + replacement.chars().count();
    text.replace_range(completion.range.clone(), &replacement);
    caret
}

#[derive(Clone, Copy, Debug)]
struct ItemMarker {
    line_start: usize,
    indent_start: usize,
    marker_start: usize,
    unordered: bool,
}

fn byte_line_start(bytes: &[u8], byte: usize) -> usize {
    bytes[..byte]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1)
}

fn list_prefix_start(bytes: &[u8], line_start: usize, marker: usize) -> Option<usize> {
    let mut cursor = line_start;
    loop {
        let indentation = cursor;
        while bytes
            .get(cursor)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
        {
            cursor += 1;
        }
        if bytes.get(cursor) == Some(&b'>') {
            cursor += 1;
            if bytes
                .get(cursor)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
            {
                cursor += 1;
            }
        } else {
            return (cursor == marker).then_some(indentation);
        }
    }
}

fn ordered_marker_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut end = start + 1;
    while end < bytes.len() && end - start < 10 && bytes[end].is_ascii_digit() {
        end += 1;
    }
    (matches!(bytes.get(end), Some(b'.' | b')'))).then_some(end + 1)
}

fn marker_has_body_separator(bytes: &[u8], end: usize) -> bool {
    bytes
        .get(end)
        .is_none_or(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}

fn item_marker_near(text: &str, start: usize) -> Option<ItemMarker> {
    let bytes = text.as_bytes();
    let stop = start.saturating_add(8).min(bytes.len());
    for marker_start in start.min(stop)..stop {
        let (marker_end, unordered) = if matches!(bytes[marker_start], b'-' | b'*' | b'+') {
            (marker_start + 1, true)
        } else if bytes[marker_start].is_ascii_digit()
            && let Some(end) = ordered_marker_end(bytes, marker_start)
        {
            (end, false)
        } else {
            continue;
        };
        if !marker_has_body_separator(bytes, marker_end) {
            continue;
        }
        let line_start = byte_line_start(bytes, marker_start);
        if let Some(indent_start) = list_prefix_start(bytes, line_start, marker_start) {
            return Some(ItemMarker {
                line_start,
                indent_start,
                marker_start,
                unordered,
            });
        }
    }
    None
}

impl Markdown {
    pub fn parse(text: &str) -> Self {
        let mut all_maths = Vec::new();
        let mut styles = Styles::new(text.len());
        let mut heading_starts = Vec::new();
        let mut item_starts = Vec::new();
        let mut setext_markers = Vec::new();
        let mut code_blocks = Vec::new();
        let mut tables = Vec::new();
        let mut callouts = Vec::new();
        let mut tasks = Vec::new();
        let mut mark_stack = Vec::new();
        let mut marks = Vec::new();
        let mut current_item = 0;
        let mut list_depth = 0u16;
        let mut task_positions = text.char_indices().enumerate().peekable();
        let mut table = None;
        for (event, range) in Parser::new_ext(text, markdown_options()).into_offset_iter() {
            all_maths.extend(crate::math::span(text, &event, range.clone()));
            match event {
                Event::Start(Tag::Table(alignments)) => {
                    table = Some((range, alignments, Vec::new()));
                }
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    if let Some((_, _, rows)) = &mut table {
                        rows.push(range);
                    }
                }
                Event::End(TagEnd::Table) => {
                    if let Some((range, alignments, rows)) = table.take()
                        && let Some(table) =
                            crate::tables::Table::from_ranges(text, range, alignments, rows)
                    {
                        tables.push(table);
                    }
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    heading_starts.push(text[..range.start].rfind('\n').map_or(0, |i| i + 1));
                    styles.patch(range.clone(), |s| {
                        s.heading = level as u8;
                        s.strong = true;
                    });
                    let heading = &text[range.clone()];
                    if heading.starts_with('#') {
                        let prefix = heading.bytes().take_while(|b| *b == b'#').count();
                        let space = usize::from(heading.as_bytes().get(prefix) == Some(&b' '));
                        let markers = range.start..range.start + prefix + space;
                        styles.hide(markers.clone());
                        styles.patch(markers, |style| style.marker = true);
                    } else {
                        let trimmed = heading.trim_end();
                        if let Some(underline) = trimmed.rfind('\n') {
                            let markers = range.start + underline + 1..range.start + trimmed.len();
                            setext_markers.push(markers.clone());
                            styles.patch(markers, |style| {
                                *style = Style {
                                    marker: true,
                                    ..Default::default()
                                };
                            });
                        }
                    }
                }
                Event::Start(Tag::Strong) => {
                    styles.patch(range.clone(), |s| s.strong = true);
                    styles.delimit(range, 2);
                }
                Event::Start(Tag::Emphasis) => {
                    styles.patch(range.clone(), |s| s.italic = true);
                    styles.delimit(range, 1);
                }
                Event::Start(Tag::Strikethrough) => {
                    styles.patch(range.clone(), |s| s.strike = true);
                    styles.delimit(range, 2);
                }
                Event::Start(Tag::Link { .. }) => {
                    styles.patch(range.clone(), |s| s.link = true);
                    if let Some(end_label) = text[range.clone()].find("](") {
                        styles.hide(range.start..range.start + 1);
                        styles.hide(range.start + end_label..range.end);
                    }
                }
                Event::Code(_) => {
                    styles.patch(range.clone(), |s| s.code = true);
                    let ticks = text[range.clone()]
                        .bytes()
                        .take_while(|b| *b == b'`')
                        .count();
                    styles.delimit(range, ticks);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
                    let root = text[line_start..range.start].trim().is_empty()
                        && !styles[range.start].quote;
                    styles.patch(range.clone(), |s| {
                        *s = Style {
                            code: true,
                            block_code: true,
                            quote: s.quote,
                            ..Style::default()
                        };
                    });
                    if let CodeBlockKind::Fenced(language) = kind
                        && root
                    {
                        let block = CodeBlock::fenced(text, range, language.into_string());
                        styles.patch(block.opening.clone(), |style| style.fence = true);
                        if let Some(closing) = &block.closing {
                            styles.patch(closing.clone(), |style| style.fence = true);
                        }
                        code_blocks.push(block);
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    if let Some(callout) = crate::callouts::Callout::from_range(text, range.clone())
                    {
                        callouts.push(callout);
                    }
                    styles.patch(range, |s| s.quote = true);
                }
                Event::Start(Tag::List(_)) => list_depth += 1,
                Event::End(TagEnd::List(_)) => list_depth -= 1,
                Event::TaskListMarker(checked) => {
                    // A tab spans several indentation columns but only one byte.
                    // The parser's Item range can start on the preceding line.
                    // Anchor to the actual checkbox line, keeping quote markers.
                    let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
                    let start = text[..current_item.max(line)]
                        .trim_end_matches([' ', '\t'])
                        .len();
                    if let Some(item) = item_starts.last_mut() {
                        *item = line;
                    }
                    let prefix = start..range.end;
                    styles.patch(prefix.clone(), |style| style.task_marker = true);
                    styles.patch(start..start + 1, |style| style.task_depth = list_depth);
                    if checked {
                        let end = text[range.end..]
                            .find('\n')
                            .map_or(text.len(), |offset| range.end + offset);
                        styles.patch(range.end..end, |style| style.task_checked = true);
                    }
                    while task_positions
                        .peek()
                        .is_some_and(|(_, (byte, _))| *byte < start)
                    {
                        task_positions.next();
                    }
                    let character = task_positions.peek().unwrap().0;
                    tasks.push(Task {
                        marker_start: range.start,
                        prefix,
                        character,
                        checked,
                    });
                }
                Event::Start(Tag::Item) => {
                    let approximate = text.ceil_char_boundary(range.start);
                    let item_marker = item_marker_near(text, approximate);
                    current_item = item_marker.map_or(approximate, |marker| marker.marker_start);
                    let line_start = item_marker.map_or_else(
                        || text[..current_item].rfind('\n').map_or(0, |i| i + 1),
                        |marker| marker.line_start,
                    );
                    item_starts.push(line_start);
                    if let Some(marker) = item_marker.filter(|marker| marker.unordered) {
                        if marker.indent_start < marker.marker_start {
                            styles.patch(marker.indent_start..marker.marker_start, |style| {
                                style.hidden = true;
                                style.marker = true;
                            });
                        }
                        styles.patch(marker.marker_start..marker.marker_start + 1, |style| {
                            style.bullet = true;
                            style.bullet_depth = list_depth;
                            style.marker = true;
                        });
                    } else {
                        let item = &text[current_item..range.end.max(current_item)];
                        if item.starts_with("- ")
                            || item.starts_with("* ")
                            || item.starts_with("+ ")
                        {
                            styles.patch(current_item..current_item + 1, |style| {
                                style.bullet = true;
                                style.bullet_depth = list_depth;
                                style.marker = true;
                            });
                        }
                    }
                }
                Event::InlineHtml(tag) | Event::Html(tag)
                    if crate::inline_style::is_line_break(&tag) =>
                {
                    let start = range.start + tag.find('<').unwrap();
                    let end = range.start + tag.rfind('>').unwrap() + 1;
                    let end = if text[end..].starts_with('\n') {
                        end + 1
                    } else {
                        end
                    };
                    styles.patch(start..end, |style| {
                        style.hidden = true;
                        style.marker = true;
                        style.html_break = true;
                    });
                }
                Event::InlineHtml(tag) => match crate::inline_style::parse(&tag) {
                    Some(crate::inline_style::Tag::Open(element, style)) => {
                        let default_mark = element == crate::inline_style::Element::Mark
                            && !tag.to_ascii_lowercase().contains("background");
                        mark_stack.push((element, range, style, default_mark));
                    }
                    Some(crate::inline_style::Tag::Close(element))
                        if mark_stack
                            .last()
                            .is_some_and(|(open, _, _, _)| *open == element) =>
                    {
                        let (_, opening, style, default_mark) = mark_stack.pop().unwrap();
                        marks.push((opening, range, style, default_mark));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        let mut maths = all_maths.clone();
        if let Ok(Some(properties)) = crate::metadata::frontmatter(text) {
            maths.retain(|math| !properties.range.contains(&math.range.start));
            heading_starts.retain(|start| !properties.range.contains(start));
            item_starts.retain(|start| !properties.range.contains(start));
            setext_markers.retain(|range| !properties.range.contains(&range.start));
            code_blocks.retain(|block| !properties.range.contains(&block.range.start));
            tables.retain(|table| !properties.range.contains(&table.range.start));
            callouts.retain(|callout| !properties.range.contains(&callout.range.start));
            tasks.retain(|task| !properties.range.contains(&task.prefix.start));
            styles.patch(properties.range, |style| {
                *style = Style {
                    property: true,
                    ..Default::default()
                }
            });
        }
        let mut highlights = Vec::new();
        let mut opening = None;
        let mut next = 0;
        while let Some(found) = text[next..].find("==") {
            let run = next + found;
            let count = text.as_bytes()[run..]
                .iter()
                .take_while(|byte| **byte == b'=')
                .count();
            next = run + count;
            let escaped = text.as_bytes()[..run]
                .iter()
                .rev()
                .take_while(|byte| **byte == b'\\')
                .count()
                % 2
                == 1;
            if escaped || !matches!(count, 2 | 4) || (count == 4 && opening.is_none()) {
                continue;
            }
            for index in (run..next).step_by(2) {
                if styles[index].code
                    || styles[index].hidden
                    || styles[index].property
                    || maths.iter().any(|math| math.range.contains(&index))
                {
                    continue;
                }
                if let Some(start) = opening.take() {
                    let content = &text[start + 2..index];
                    let native = crate::highlight::NativeColor::prefix(content);
                    let marker_end = start + 2 + native.map_or(0, |(_, size)| size);
                    let content = &text[marker_end..index];
                    if (native.is_some() || !content.trim().is_empty())
                        && !content.contains("\n\n")
                        && !content.contains("\r\n\r\n")
                    {
                        styles.patch(marker_end..index, |style| {
                            style.native_highlight = native.map(|(color, _)| color);
                            style.default_mark = native.is_none();
                            style.highlight = native
                                .is_none()
                                .then_some(crate::highlight::Color::Yellow.rgba());
                        });
                        for marker in [start..marker_end, index..index + 2] {
                            styles.hide(marker.clone());
                            styles.patch(marker, |style| {
                                style.marker = true;
                                style.color_marker = native.is_some();
                            });
                        }
                        highlights.push(start..index + 2);
                    } else {
                        opening = Some(index);
                    }
                } else {
                    opening = Some(index);
                }
            }
        }
        marks.sort_by_key(|(opening, _, _, _)| opening.start);
        for (opening, closing, html, default_mark) in marks {
            if styles[opening.start].property || styles[closing.start].property {
                continue;
            }
            styles.patch(opening.end..closing.start, |style| {
                style.html.overlay(html);
                style.default_mark = default_mark;
                if let Some(background) = html.background {
                    style.highlight = Some(background);
                }
            });
            for marker in [opening, closing] {
                styles.hide(marker.clone());
                styles.patch(marker, |style| {
                    style.marker = true;
                    style.color_marker = html.background.is_some() || html.color.is_some();
                });
            }
        }
        for callout in &callouts {
            styles.patch(callout.header.clone(), |style| {
                style.callout_header = true;
            });
        }
        for (range, _) in crate::vault::wiki_spans_outside(text, &all_maths) {
            if maths
                .iter()
                .any(|math| math.range.start < range.end && math.range.end > range.start)
            {
                continue;
            }
            styles.patch(range.clone(), |s| s.link = true);
            let prefix = text[range.start + 2..range.end - 2]
                .find('|')
                .map(|i| i + 3)
                .unwrap_or(2);
            styles.hide(range.start..range.start + prefix);
            styles.hide(range.end - 2..range.end);
            styles.patch(range.start..range.start + 2, |style| style.marker = true);
            styles.patch(range.end - 2..range.end, |style| style.marker = true);
        }
        if text.contains("![") || crate::html_layout::has_image_tag(text) {
            for image in crate::assets::embedded_images(text) {
                if maths.iter().any(|math| {
                    math.range.start < image.range.end && math.range.end > image.range.start
                }) {
                    continue;
                }
                styles.patch(image.range, |style| style.image = true);
            }
        }
        let html = crate::html_layout::scan(text);
        let html_blocks = crate::html_layout::live_blocks(text);
        for block in &html_blocks {
            styles.patch(block.range.clone(), |style| style.image = true);
        }
        for range in &html.hidden {
            styles.patch(range.clone(), |style| {
                style.hidden = true;
                style.marker = true;
            });
        }
        for range in &html.bold {
            styles.patch(range.clone(), |style| style.strong = true);
        }
        for range in &html.italic {
            styles.patch(range.clone(), |style| style.italic = true);
        }
        for (range, script) in &html.scripts {
            styles.patch(range.clone(), |style| style.html.script = Some(*script));
        }
        for range in &html.breaks {
            styles.patch(range.clone(), |style| {
                style.hidden = true;
                style.marker = true;
                style.html_break = true;
            });
        }
        let mut quotes = Vec::new();
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let bytes = line.as_bytes();
            let mut cursor = 0;
            while bytes
                .get(cursor)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
            {
                cursor += 1;
            }
            let start = cursor;
            let mut depth = 0;
            while bytes.get(cursor) == Some(&b'>')
                && styles.get(offset + cursor).is_some_and(|style| style.quote)
            {
                depth += 1;
                cursor += 1;
                if bytes
                    .get(cursor)
                    .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
                {
                    cursor += 1;
                }
                let mut nested = cursor;
                while bytes.get(nested) == Some(&b' ') {
                    nested += 1;
                }
                if bytes.get(nested) == Some(&b'>')
                    && styles.get(offset + nested).is_some_and(|style| !style.code)
                {
                    cursor = nested;
                } else {
                    break;
                }
            }
            if depth > 0 {
                let range = offset + start..offset + cursor;
                styles.patch(range.clone(), |style| {
                    style.quote_marker = true;
                    style.marker = true;
                    style.code = false;
                });
                quotes.push(QuotePrefix { range, depth });
            }
            offset += line.len();
        }
        heading_starts.dedup();
        item_starts.dedup();
        for math in &maths {
            styles.patch(math.range.clone(), |style| {
                style.math = true;
                style.code = false;
                style.marker = false;
                style.hidden = false;
            });
        }
        Self {
            spans: styles.spans(text, &maths),
            heading_starts,
            item_starts,
            quotes,
            setext_markers,
            code_blocks,
            tables,
            callouts,
            tasks,
            highlights,
            maths,
            html_centered: html.centered,
            html_right: html.right,
            html_tag_lines: html.tag_lines,
            html_blocks,
        }
    }
}

/// One style per byte, plus every offset where a patch began or ended: a span
/// can only change there, so building spans compares styles at those offsets
/// instead of at every character.
struct Styles {
    bytes: Vec<Style>,
    edge: Vec<bool>,
}

impl Styles {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![Style::default(); len],
            edge: vec![false; len + 1],
        }
    }

    fn get(&self, index: usize) -> Option<&Style> {
        self.bytes.get(index)
    }

    fn patch(&mut self, range: Range<usize>, mut f: impl FnMut(&mut Style)) {
        self.edge[range.start] = true;
        self.edge[range.end] = true;
        for style in &mut self.bytes[range] {
            f(style);
        }
    }

    fn hide(&mut self, range: Range<usize>) {
        self.patch(range, |s| s.hidden = true);
    }

    fn delimit(&mut self, range: Range<usize>, size: usize) {
        if range.len() >= size * 2 {
            self.hide(range.start..range.start + size);
            self.hide(range.end - size..range.end);
        }
    }

    /// Maximal runs of one style, also split at math boundaries. Identical to
    /// comparing every character (`spans_per_char`): between two edges no patch
    /// touched any byte, so the style is constant there.
    fn spans(&self, text: &str, maths: &[crate::math::Span]) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut start = 0;
        let mut math_boundaries = maths
            .iter()
            .flat_map(|math| [math.range.start, math.range.end])
            .peekable();
        let mut pending = false;
        for index in 1..text.len() {
            pending |= self.edge[index];
            if !pending || !text.is_char_boundary(index) {
                continue;
            }
            pending = false;
            while math_boundaries
                .peek()
                .is_some_and(|boundary| *boundary < index)
            {
                math_boundaries.next();
            }
            if self.bytes[index] != self.bytes[start] || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self.bytes[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self.bytes[start],
            });
        }
        #[cfg(test)]
        assert_eq!(spans, self.spans_per_char(text, maths));
        spans
    }

    /// The original per-character span builder, kept as the oracle for `spans`.
    #[cfg(test)]
    fn spans_per_char(&self, text: &str, maths: &[crate::math::Span]) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut start = 0;
        let mut math_boundaries = maths
            .iter()
            .flat_map(|math| [math.range.start, math.range.end])
            .peekable();
        for (index, _) in text.char_indices().skip(1) {
            while math_boundaries
                .peek()
                .is_some_and(|boundary| *boundary < index)
            {
                math_boundaries.next();
            }
            if self.bytes[index] != self.bytes[start] || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self.bytes[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self.bytes[start],
            });
        }
        spans
    }
}

impl std::ops::Index<usize> for Styles {
    type Output = Style;
    fn index(&self, index: usize) -> &Style {
        &self.bytes[index]
    }
}

/// Both input and output selections use Unicode scalar indices, as egui does.
pub fn wrap(
    text: &mut String,
    selection: Range<usize>,
    opening: &str,
    closing: &str,
) -> Range<usize> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let Some((&start, &end)) = offsets.get(selection.start).zip(offsets.get(selection.end)) else {
        return selection;
    };
    let size = opening.chars().count();
    // A bold delimiter also starts and ends with `*`. Italic needs an odd
    // number of adjacent stars, so toggling it preserves any bold wrapper.
    let italic = opening == "*" && closing == "*";
    let italic_present = !italic
        || (text[..start]
            .bytes()
            .rev()
            .take_while(|b| *b == b'*')
            .count()
            % 2
            == 1
            && text[end..].bytes().take_while(|b| *b == b'*').count() % 2 == 1);
    if text[..start].ends_with(opening) && text[end..].starts_with(closing) && italic_present {
        text.replace_range(end..end + closing.len(), "");
        text.replace_range(start - opening.len()..start, "");
        selection.start - size..selection.end - size
    } else {
        text.insert_str(end, closing);
        text.insert_str(start, opening);
        selection.start + size..selection.end + size
    }
}

/// Characters that wrap a selection when typed over it, as in Obsidian: `*` and `_` for
/// emphasis, a backtick for code, `~` for strikethrough and `=` for highlights. Typing the
/// same character again wraps again, so `**` makes bold and `==` a highlight.
pub const WRAP_ON_TYPE: [char; 5] = ['*', '_', '`', '~', '='];

/// Put `marker` on both sides of a selection and return the selection of the same text.
/// Both selections use Unicode scalar indices, as egui does.
pub fn surround(text: &mut String, selection: Range<usize>, marker: char) -> Range<usize> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let Some((&start, &end)) = offsets.get(selection.start).zip(offsets.get(selection.end)) else {
        return selection;
    };
    text.insert(end, marker);
    text.insert(start, marker);
    selection.start + 1..selection.end + 1
}

/// The link covering `caret` (a Unicode scalar index): its full byte range in
/// the source, the byte range of its visible text and its target. Wiki links
/// (`[[note]]`, `[[note|alias]]`) and Markdown links (`[text](url)`) count;
/// images, embeds and autolinks do not.
pub fn link_span_at(text: &str, caret: usize) -> Option<(Range<usize>, Range<usize>, String)> {
    let byte = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(i, _)| i);
    link_spans(text)
        .into_iter()
        .find(|(range, _, _)| range.contains(&byte) || range.end == byte)
}

/// Strip the markup of the link covering `caret`, keeping its visible text, the
/// way Notion's unlink does. Returns the plain-text range in characters, or
/// None when the caret is not inside a link.
pub fn unlink_at(text: &mut String, caret: usize) -> Option<Range<usize>> {
    let (whole, visible, _) = link_span_at(text, caret)?;
    let kept = text[visible].to_string();
    text.replace_range(whole.clone(), &kept);
    let start = text[..whole.start].chars().count();
    let end = start + kept.chars().count();
    Some(start..end)
}

/// Every wiki and Markdown link in `text`, in byte order: full span, visible
/// text span and target. Reading view numbers its links in this order.
pub fn link_spans(text: &str) -> Vec<(Range<usize>, Range<usize>, String)> {
    let mut spans = Vec::new();
    // Reading view rewrites wiki links with the same math exclusion, so both
    // sides count the same links in the same order.
    let maths = crate::math::spans(text);
    for (range, target) in crate::vault::wiki_spans(text) {
        if maths
            .iter()
            .any(|math| range.start < math.range.end && math.range.start < range.end)
        {
            continue;
        }
        let inner = range.start + 2..range.end - 2;
        let content = &text[inner.clone()];
        let visible = if let Some(pipe) = content.find('|') {
            inner.start + pipe + 1..inner.end
        } else {
            inner.clone()
        };
        spans.push((range, visible, target));
    }
    let mut whole: Option<(Range<usize>, String)> = None;
    let mut first: Option<Range<usize>> = None;
    let mut last: Option<Range<usize>> = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                whole = Some((range, dest_url.into_string()));
                first = None;
                last = None;
            }
            Event::End(TagEnd::Link) => {
                if let Some((whole, target)) = whole.take()
                    && let (Some(start), Some(end)) = (first.take(), last.take())
                {
                    spans.push((whole.clone(), start.start..end.end, target));
                }
            }
            Event::Text(_) | Event::Code(_) if whole.is_some() => {
                if first.is_none() {
                    first = Some(range.clone());
                }
                last = Some(range);
            }
            _ => {}
        }
    }
    spans.sort_by_key(|(range, _, _)| range.start);
    spans
}

/// Strip the markup of the `ordinal`th link in document order, keeping its
/// visible text. Returns the plain-text range in characters. Reading view uses
/// this because its links render in the same order `link_spans` enumerates.
pub fn unlink_ordinal(text: &mut String, ordinal: usize) -> Option<Range<usize>> {
    let (whole, visible, _) = link_spans(text).into_iter().nth(ordinal)?;
    let kept = text[visible].to_string();
    text.replace_range(whole.clone(), &kept);
    let start = text[..whole.start].chars().count();
    let end = start + kept.chars().count();
    Some(start..end)
}

/// Move the lines touching `selection` one line up or down, as VS Code's
/// Alt+Up/Down does. Returns the selection shifted along with the moved lines,
/// or None when the lines already sit at the document boundary. Selections use
/// Unicode scalar indices, as egui does.
pub fn move_lines(text: &mut String, selection: Range<usize>, up: bool) -> Option<Range<usize>> {
    // Keep each separator outside the content ranges, including both bytes of CRLF.
    let mut offset = 0;
    let lines: Vec<_> = text
        .split_inclusive('\n')
        .map(|line| {
            let start = offset;
            offset += line.len();
            let content = line
                .strip_suffix("\r\n")
                .or_else(|| line.strip_suffix('\n'))
                .unwrap_or(line);
            start..start + content.len()
        })
        .collect();
    if lines.is_empty() || selection.start > selection.end {
        return None;
    }
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let (&sel_start, &sel_end) = offsets
        .get(selection.start)
        .zip(offsets.get(selection.end))?;
    let first = lines.partition_point(|line| line.start <= sel_start) - 1;
    let last = lines.partition_point(|line| line.start <= sel_end) - 1;
    let block = lines[first].start..lines[last].end;
    let (left, right) = if up {
        (lines.get(first.checked_sub(1)?)?, &block)
    } else {
        (&block, lines.get(last + 1)?)
    };
    // Swap only the two contents. The separator between them and the ending
    // after them stay intact, even when the last line has no newline.
    let separator = &text[left.end..right.start];
    let mut swapped = String::with_capacity(right.end - left.start);
    swapped.push_str(&text[right.clone()]);
    swapped.push_str(separator);
    let new_line_start = if up {
        left.start
    } else {
        left.start + swapped.len()
    };
    swapped.push_str(&text[left.clone()]);
    let new_start = new_line_start + (sel_start - block.start).min(block.len());
    let new_end = new_line_start + (sel_end - block.start).min(block.len());
    text.replace_range(left.start..right.end, &swapped);
    Some(chars_in(text, new_start)..chars_in(text, new_end))
}

fn chars_in(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Toggle the marker at its parsed byte offset, leaving all other bytes intact.
pub fn toggle_task_at(text: &mut String, start: usize) -> bool {
    let replacement = match text.get(start..).and_then(|tail| tail.get(..3)) {
        Some("[ ]") => "x",
        Some("[x]" | "[X]") => " ",
        _ => return false,
    };
    text.replace_range(start + 1..start + 2, replacement);
    true
}

/// Toggle one task in the parent Reading view, excluding child HTML layouts.
pub fn toggle_task(text: &mut String, ordinal: usize) -> bool {
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let (markdown, fragments) = crate::html_layout::reading_source(&text[body..]);
    let Some(start) = Parser::new_ext(&markdown, markdown_options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::TaskListMarker(_)).then_some(range.start)
        })
        .nth(ordinal)
    else {
        return false;
    };
    let offset = fragments
        .iter()
        .rev()
        .find(|fragment| fragment.placeholder_end <= start)
        .map_or(start, |fragment| {
            fragment.range.end + (start - fragment.placeholder_end)
        });
    toggle_task_at(text, body + offset)
}

/// Indent touched lines without replacing their contents. Selections use characters.
/// A plain caret keeps TextEdit's literal Tab, except inside a Markdown list.
pub fn markdown_indent(
    text: &mut String,
    selection: Range<usize>,
    outdent: bool,
) -> Option<Range<usize>> {
    let byte = |character| {
        text.char_indices()
            .map(|(index, _)| index)
            .chain([text.len()])
            .nth(character)
    };
    let (start, end) = (byte(selection.start)?, byte(selection.end)?);
    if start > end {
        return None;
    }
    let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let markdown = Markdown::parse(text);
    if selection.is_empty() && !outdent && !markdown.item_starts.contains(&first) {
        return None;
    }
    // A selection ending at the next line's start does not include that line.
    let end = if end > start && text.as_bytes()[end - 1] == b'\n' {
        end - 1
    } else {
        end
    };
    let last = text[end..]
        .find('\n')
        .map_or(text.len(), |index| end + index);
    let mut edits = Vec::new();
    let mut line_start = first;
    let mut quotes = markdown.quotes.iter().peekable();
    for line in text[first..last].split_inclusive('\n') {
        // Real quote prefixes stay outside the indent; > inside code is ordinary text.
        while quotes
            .peek()
            .is_some_and(|quote| quote.range.start < line_start)
        {
            quotes.next();
        }
        let prefix = quotes
            .peek()
            .filter(|quote| quote.range.start < line_start + line.len())
            .map_or(0, |quote| quote.range.end - line_start);
        let remove = if !outdent {
            0
        } else if line.as_bytes().get(prefix) == Some(&b'\t') {
            1
        } else {
            line[prefix..]
                .bytes()
                .take(4)
                .take_while(|byte| *byte == b' ')
                .count()
        };
        if !outdent || remove > 0 {
            edits.push((line_start + prefix, remove));
        }
        line_start += line.len();
    }
    let mut result = selection;
    for (position, remove) in edits.into_iter().rev() {
        let character = text[..position].chars().count();
        for end in [&mut result.start, &mut result.end] {
            if *end >= character {
                *end =
                    character + (*end - character).saturating_sub(remove) + usize::from(!outdent);
            }
        }
        text.replace_range(position..position + remove, if outdent { "" } else { "\t" });
    }
    Some(result)
}

/// Continue Markdown structure on Enter. Character ranges match the native editor.
pub fn markdown_enter(text: &mut String, selection: Range<usize>) -> Option<Range<usize>> {
    let start = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .nth(selection.start)?;
    let end = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .nth(selection.end)?;
    if start > end || text[start..end].contains('\n') {
        return None;
    }
    let line_start = text[..start].rfind('\n').map_or(0, |byte| byte + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |byte| end + byte);
    if Markdown::parse(text)
        .spans
        .iter()
        .any(|span| span.style.code && span.range.contains(&start.saturating_sub(1)))
    {
        return None;
    }
    static PREFIX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let prefix = PREFIX.get_or_init(|| {
        regex::Regex::new(
            r"^([ \t]*)((?:> ?)*)(?:(?:([-+*])|([0-9]+)([.)]))[ \t]+)?(\[[ xX]\][ \t]+)?",
        )
        .unwrap()
    });
    let line = &text[line_start..line_end];
    let captures = prefix.captures(line)?;
    let prefix_end = captures.get(0)?.end();
    let indent = &captures[1];
    let quote = &captures[2];
    let marker = captures.get(3).or_else(|| captures.get(4));
    if (marker.is_none() && quote.is_empty()) || start < line_start + prefix_end {
        return None;
    }
    if line[prefix_end..].trim().is_empty() {
        let remaining = if marker.is_some() {
            format!("{indent}{quote}")
        } else {
            format!(
                "{indent}{}",
                quote
                    .strip_suffix("> ")
                    .or_else(|| quote.strip_suffix('>'))
                    .unwrap_or("")
            )
        };
        let remaining = if marker.is_none() && !quote.is_empty() && !remaining.contains('>') {
            format!("{remaining}\n")
        } else {
            remaining
        };
        let cursor = text[..line_start].chars().count() + remaining.chars().count();
        text.replace_range(line_start..line_end, &remaining);
        return Some(cursor..cursor);
    }
    let mut continuation = format!("\n{indent}{quote}");
    let mut renumber = None;
    if let Some(number) = captures.get(4) {
        let number: u64 = number.as_str().parse().ok()?;
        continuation.push_str(&format!("{}{} ", number.checked_add(1)?, &captures[5]));
        renumber = Some((number, format!("{indent}{quote}"), captures[5].to_owned()));
    } else if let Some(bullet) = captures.get(3) {
        continuation.push_str(bullet.as_str());
        continuation.push(' ');
    }
    if marker.is_some() && captures.get(6).is_some() {
        continuation.push_str("[ ] ");
    }
    let cursor = selection.start + continuation.chars().count();
    text.replace_range(start..end, &continuation);
    if let Some((number, lead, delimiter)) = renumber {
        let tail = line_end + continuation.len() - (end - start);
        let shifted = renumber_after(&text[tail..], &lead, &delimiter, number);
        text.replace_range(tail.., &shifted);
    }
    Some(cursor..cursor)
}

/// After an item is inserted, the items below that continued the old sequence
/// (`old + 1`, `old + 2`, ...) move up by one, so the list never shows two 13s.
/// Nested lines, headings and prose between items are left alone; the first
/// item that broke the sequence ends the shift, as does a shorter-indented item.
fn renumber_after(tail: &str, indent: &str, delimiter: &str, inserted_after: u64) -> String {
    static ITEM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let item = ITEM.get_or_init(|| {
        regex::Regex::new(r"^([ \t]*(?:> ?)*)(?:([0-9]+)([.)])|[-+*])[ \t]").unwrap()
    });
    let mut expected = inserted_after.saturating_add(1);
    let mut in_fence = false;
    let mut shifting = true;
    let mut result = String::with_capacity(tail.len() + 8);
    for line in tail.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if shifting
            && !in_fence
            && let Some(found) = item.captures(line)
        {
            let lead = &found[1];
            if lead == indent {
                match (found.get(2), found.get(3)) {
                    (Some(old), Some(mark))
                        if mark.as_str() == delimiter
                            && old.as_str().parse::<u64>().ok() == Some(expected) =>
                    {
                        let rest = &line[old.end()..];
                        result.push_str(lead);
                        result.push_str(&expected.saturating_add(1).to_string());
                        result.push_str(rest);
                        expected = expected.saturating_add(1);
                        continue;
                    }
                    _ => shifting = false,
                }
            } else if lead.len() < indent.len() {
                shifting = false;
            }
        }
        result.push_str(line);
    }
    result
}

pub fn find_matches(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    // Scalar-to-byte mapping avoids Unicode lowercase expansion corrupting selections.
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = needle.chars().collect();
    if needle.len() > haystack.len() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut start = 0;
    while start + needle.len() <= haystack.len() {
        let hit = haystack[start..start + needle.len()]
            .iter()
            .zip(&needle)
            .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
        if hit {
            matches.push(start..start + needle.len());
            start += needle.len();
        } else {
            start += 1;
        }
    }
    matches
}

/// Replace the ordered, non-overlapping character ranges from `find_matches`.
/// Consume the original once, so replacement text is never searched again.
pub fn replace_matches(text: &mut String, matches: &[Range<usize>], replacement: &str) -> bool {
    if matches.is_empty() {
        return false;
    }
    let mut output = String::with_capacity(text.len());
    let mut remaining = text.chars();
    let mut consumed = 0;
    for range in matches {
        if range.start < consumed || range.is_empty() {
            return false;
        }
        output.extend(remaining.by_ref().take(range.start - consumed));
        if remaining.nth(range.len() - 1).is_none() {
            return false;
        }
        output.push_str(replacement);
        consumed = range.end;
    }
    output.push_str(remaining.as_str());
    *text = output;
    true
}

/// Pixels a document should scroll this frame while a selection drag rests at a
/// viewport edge. `top`/`bottom` are the viewport's vertical bounds, `pointer` the
/// drag's vertical position and `dt` the frame length in seconds. The speed ramps
/// up across a margin inside the edge and keeps growing as the pointer travels
/// past it, capped at full speed a range beyond. Positive scrolls down, negative up.
pub fn edge_scroll(top: f32, bottom: f32, pointer: f32, dt: f32) -> f32 {
    const MARGIN: f32 = 28.0;
    const RANGE: f32 = 96.0;
    const SPEED: f32 = 640.0;
    if dt <= 0.0 || bottom - top <= 2.0 * MARGIN {
        return 0.0;
    }
    let (depth, sign) = if pointer < top + MARGIN {
        (top + MARGIN - pointer, -1.0)
    } else if pointer > bottom - MARGIN {
        (pointer - bottom + MARGIN, 1.0)
    } else {
        return 0.0;
    };
    sign * SPEED * dt * (depth / RANGE).clamp(0.0, 1.0)
}

#[cfg(test)]
mod span_tests {
    use super::*;

    #[test]
    fn paragraph_range_covers_the_markdown_block_at_the_caret() {
        let source = "# A
foo
## B
bar
# C
baz
";
        for needle in ["foo", "bar", "baz"] {
            let byte = source.find(needle).unwrap();
            for caret in [byte, byte + needle.len()] {
                let range = paragraph_range_at(source, caret)
                    .unwrap_or_else(|| panic!("no paragraph at {needle:?} caret {caret}"));
                assert_eq!(&source[range], needle);
            }
        }
        assert_eq!(
            paragraph_range_at(source, source.find("## B").unwrap()),
            None
        );
        assert_eq!(
            paragraph_range_at(source, source.find("# C").unwrap()),
            None
        );
    }

    #[test]
    fn bare_highlights_are_distinguished_from_explicit_mark_colors() {
        let source =
            "==plain== <mark>html</mark> <mark style=\"background:#123456\">explicit</mark>";
        let parsed = Markdown::parse(source);
        let style_at = |needle: &str| {
            let byte = source.find(needle).unwrap();
            parsed
                .spans
                .iter()
                .find(|span| span.range.contains(&byte))
                .unwrap_or_else(|| panic!("no span for {needle}"))
                .style
        };
        assert!(style_at("plain").default_mark);
        assert!(style_at("html").default_mark);
        let explicit = style_at("explicit");
        assert!(!explicit.default_mark);
        assert_eq!(explicit.highlight, Some([0x12, 0x34, 0x56, 255]));
    }

    #[test]
    fn tab_nested_unordered_items_get_depth_and_hidden_source_indentation() {
        let source = "- test\n\t- test\n\t- test";
        let parsed = Markdown::parse(source);
        let markers: Vec<_> = source.match_indices('-').map(|(byte, _)| byte).collect();
        assert_eq!(markers, [0, 8, 16]);
        assert_eq!(parsed.item_starts, [0, 7, 15]);
        let style_at = |byte: usize| {
            parsed
                .spans
                .iter()
                .find(|span| span.range.contains(&byte))
                .unwrap_or_else(|| panic!("no span at byte {byte}"))
                .style
        };
        assert_eq!(
            markers
                .iter()
                .map(|byte| style_at(*byte).bullet_depth)
                .collect::<Vec<_>>(),
            [1, 2, 2]
        );
        assert!(markers.iter().all(|byte| style_at(*byte).bullet));
        for byte in [7, 15] {
            let indentation = style_at(byte);
            assert!(indentation.hidden && indentation.marker);
        }
    }

    #[test]
    fn ordered_items_do_not_absorb_a_nested_unordered_marker() {
        let source = "1. a\n   - nested";
        let parsed = Markdown::parse(source);
        let style_at = |byte: usize| {
            parsed
                .spans
                .iter()
                .find(|span| span.range.contains(&byte))
                .unwrap_or_else(|| panic!("no span at byte {byte}"))
                .style
        };
        assert!(!style_at(0).bullet);
        let nested = source.rfind('-').unwrap();
        assert!(style_at(nested).bullet);
        assert_eq!(style_at(nested).bullet_depth, 2);
        assert_eq!(parsed.item_starts, [0, 5]);
    }

    #[test]
    fn paragraph_selection_expands_through_parent_sections() {
        let source = "# A
foo
## B
bar
# C
baz
";
        let range_of = |needle: &str| {
            let start = source.find(needle).unwrap();
            start..start + needle.len()
        };
        let caret = source.find("bar").unwrap() + 1;
        let paragraph = expanding_paragraph_range_at(source, caret, None).unwrap();
        assert_eq!(&source[paragraph.clone()], "bar");
        let section = expanding_paragraph_range_at(source, caret, Some(paragraph)).unwrap();
        assert_eq!(
            &source[section.clone()],
            "## B
bar"
        );
        let parent = expanding_paragraph_range_at(source, caret, Some(section)).unwrap();
        assert_eq!(
            &source[parent.clone()],
            "# A
foo
## B
bar"
        );
        assert_eq!(
            expanding_paragraph_range_at(source, caret, Some(parent.clone())).unwrap(),
            parent
        );

        let foo = range_of("foo");
        let caret = foo.start + 1;
        let whole_a = range_of(
            "# A
foo
## B
bar",
        );
        assert_eq!(
            expanding_paragraph_range_at(source, caret, Some(foo)).unwrap(),
            whole_a
        );
    }

    /// Random notes built from every construct the parser decorates, then
    /// damaged by random single-byte edits; `Styles::spans` checks itself
    /// against the per-character builder on each parse.
    #[test]
    fn edge_spans_match_per_character_spans_on_random_notes() {
        let fragments = [
            "# Heading π\n",
            "## Second **bold** _italic_ ~~gone~~\n",
            "Setext\n===\n",
            "- item [[Note|alias]] and [link](http://x.y)\n",
            "- [x] done `code` and ==mark== and ==red text==\n",
            "* [ ] open <b>html</b> <span style=\"color:#ff0000\">red</span>\n",
            "> quote > nested\n> > deeper\n",
            "> [!note]- Title\n> body\n",
            "```rust\nfn main() { let **not** = \"[[x]]\"; }\n```\n",
            "~~~\nplain\n~~~\n",
            "Inline $a^2 + ==b==$ math and $$\n\\sum_i x_i\n$$\n",
            "![alt](image.png) ![[embed.png|200]]\n",
            "| a | b |\n| - | - |\n| 1 | **2** |\n",
            "متن فارسی با *تاکید* و [[پیوند]]\n",
            "\n",
            "plain line with trailing spaces  \n",
            "line with a \\== escaped marker\n",
        ];
        let mut rng = fastrand::Rng::with_seed(20261027);
        let alphabet: Vec<char> = "ab*_`~=[]()<>|#-$\\!\n π".chars().collect();
        for round in 0..200 {
            let mut text = String::new();
            if round % 3 == 0 {
                text.push_str("---\ntitle: x\ntags: [a, b]\n---\n");
            }
            for _ in 0..rng.usize(1..12) {
                text.push_str(fragments[rng.usize(..fragments.len())]);
            }
            for _ in 0..rng.usize(0..6) {
                let offsets: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
                if offsets.is_empty() {
                    break;
                }
                let at = offsets[rng.usize(..offsets.len())];
                if rng.bool() {
                    text.insert(at, alphabet[rng.usize(..alphabet.len())]);
                } else {
                    let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                    text.replace_range(at..end, "");
                }
            }
            let spans = Markdown::parse(&text).spans;
            let mut expected_start = 0;
            for span in &spans {
                assert_eq!(span.range.start, expected_start, "{text:?}");
                assert!(text.is_char_boundary(span.range.end), "{text:?}");
                expected_start = span.range.end;
            }
            assert_eq!(expected_start, text.len(), "{text:?}");
        }
    }
}

#[cfg(test)]
mod math_decoration_tests {
    use super::*;

    #[test]
    fn formula_contents_do_not_become_markdown_controls_or_hidden_properties() {
        let source =
            "---\nvalue: '$private$'\n---\n\n$![x](sample.png) [[note]] a==b$\n\n==outside==";
        let parsed = Markdown::parse(source);
        assert_eq!(parsed.maths.len(), 1);
        let math = &parsed.maths[0];
        assert!(source[math.range.clone()].starts_with("$![x]"));
        for span in parsed
            .spans
            .iter()
            .filter(|span| math.range.contains(&span.range.start))
        {
            assert!(span.style.math);
            assert!(
                !span.style.image && !span.style.link && !span.style.marker && !span.style.hidden
            );
        }
        assert_eq!(parsed.highlights.len(), 1);
        assert_eq!(&source[parsed.highlights[0].clone()], "==outside==");
    }

    #[test]
    fn typing_a_marker_over_a_selection_wraps_it_and_keeps_the_selection() {
        let mut text = "a word here".to_string();
        let selection = surround(&mut text, 2..6, '*');
        assert_eq!((text.as_str(), selection.clone()), ("a *word* here", 3..7));
        // A second `*` over the kept selection makes bold; a third, bold italic.
        let selection = surround(&mut text, selection, '*');
        assert_eq!(
            (text.as_str(), selection.clone()),
            ("a **word** here", 4..8)
        );
        surround(&mut text, selection, '*');
        assert_eq!(text, "a ***word*** here");
    }

    #[test]
    fn wrapping_on_type_counts_characters_not_bytes() {
        let mut text = "π یادداشت x".to_string();
        let selection = surround(&mut text, 2..9, '`');
        assert_eq!(text, "π `یادداشت` x");
        assert_eq!(selection, 3..10);
        let mut text = "abc".to_string();
        assert_eq!(surround(&mut text, 1..1, '='), 2..2);
        assert_eq!(text, "a==bc");
    }

    #[test]
    fn only_markdown_markers_wrap_on_type() {
        for marker in ['*', '_', '`', '~', '='] {
            assert!(WRAP_ON_TYPE.contains(&marker));
        }
        assert!(!WRAP_ON_TYPE.contains(&'a') && !WRAP_ON_TYPE.contains(&'['));
    }

    #[test]
    fn unlink_keeps_the_visible_wiki_text() {
        let mut text = "see [[Notes/Home]] here".to_string();
        let range = unlink_at(&mut text, 8).expect("caret inside the wiki link");
        assert_eq!(text, "see Notes/Home here");
        assert_eq!(&text[range.start..range.end], "Notes/Home");
    }

    #[test]
    fn unlink_prefers_the_wiki_alias() {
        let mut text = "see [[Notes/Home|the start]] here".to_string();
        let range = unlink_at(&mut text, 10).expect("caret inside the aliased link");
        assert_eq!(text, "see the start here");
        assert_eq!(&text[range.start..range.end], "the start");
    }

    #[test]
    fn unlink_keeps_the_markdown_link_text() {
        let mut text = "an [example](https://example.com) link".to_string();
        let range = unlink_at(&mut text, 6).expect("caret inside the markdown link");
        assert_eq!(text, "an example link");
        assert_eq!(&text[range.start..range.end], "example");
    }

    #[test]
    fn unlink_outside_links_does_nothing() {
        let mut text = "plain [[target]] text".to_string();
        assert_eq!(unlink_at(&mut text, 2), None);
        assert_eq!(text, "plain [[target]] text");
    }

    #[test]
    fn link_spans_follow_document_order_across_kinds() {
        let text = "a [[first]] and [mid](https://x) then [[second|alias]]";
        let spans = link_spans(text);
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].2, "first");
        assert_eq!(spans[1].2, "https://x");
        assert_eq!(spans[2].2, "second|alias");
    }

    #[test]
    fn unlink_ordinal_picks_the_nth_link() {
        let mut text = "[[one]] middle [[two]] end".to_string();
        let range = unlink_ordinal(&mut text, 1).expect("second link exists");
        assert_eq!(text, "[[one]] middle two end");
        assert_eq!(&text[range.start..range.end], "two");
        let mut text = "see [a](https://x) and [b](https://y)".to_string();
        assert!(unlink_ordinal(&mut text, 0).is_some());
        assert_eq!(text, "see a and [b](https://y)");
        assert_eq!(unlink_ordinal(&mut text, 5), None);
    }

    #[test]
    fn move_lines_swaps_with_the_neighbouring_line() {
        let mut text = "aaa\nbbb\nccc".to_string();
        // Caret inside "bbb" (chars 5..5): moving up swaps with "aaa".
        let moved = move_lines(&mut text, 5..5, true).expect("room above");
        assert_eq!(text, "bbb\naaa\nccc");
        assert_eq!(moved, 1..1);
        // Moving the same caret down again restores the order.
        let moved = move_lines(&mut text, moved, false).expect("room below");
        assert_eq!(text, "aaa\nbbb\nccc");
        assert_eq!(moved, 5..5);
    }

    #[test]
    fn move_lines_stops_at_document_edges() {
        let mut first = "aaa\nbbb".to_string();
        assert_eq!(move_lines(&mut first, 1..1, true), None);
        assert_eq!(first, "aaa\nbbb");
        let mut last = "aaa\nbbb".to_string();
        assert_eq!(move_lines(&mut last, 5..5, false), None);
        assert_eq!(last, "aaa\nbbb");
    }

    #[test]
    fn move_lines_carries_a_multi_line_selection() {
        let mut text = "one\ntwo\nthree\nfour".to_string();
        // Select from inside "two" to inside "three" (chars 5..11).
        let moved = move_lines(&mut text, 5..11, false).expect("room below");
        assert_eq!(text, "one\nfour\ntwo\nthree");
        assert!(text[moved.start..].starts_with("wo"));
    }

    #[test]
    fn move_lines_preserves_the_trailing_newline() {
        let mut text = "aaa\nbbb\n".to_string();
        let moved = move_lines(&mut text, 5..5, true).expect("room above");
        assert_eq!(text, "bbb\naaa\n");
        assert_eq!(moved, 1..1);
        // The last content line does not move into the phantom empty line.
        let mut text = "aaa\nbbb\n".to_string();
        assert_eq!(move_lines(&mut text, 5..5, false), None);
        assert_eq!(text, "aaa\nbbb\n");
    }

    #[test]
    fn move_lines_handles_the_unterminated_last_line() {
        let mut text = "aaa\nbbb".to_string();
        let moved = move_lines(&mut text, 5..5, true).expect("room above");
        assert_eq!(text, "bbb\naaa");
        assert_eq!(moved, 1..1);
    }

    #[test]
    fn edge_scroll_is_still_in_the_middle_and_ramps_at_both_edges() {
        let (top, bottom) = (100.0, 500.0);
        assert_eq!(edge_scroll(top, bottom, 300.0, 0.016), 0.0);
        assert_eq!(edge_scroll(top, bottom, 129.0, 0.016), 0.0);
        assert_eq!(edge_scroll(top, bottom, 471.0, 0.016), 0.0);
        // Inside the bottom band: gentle start, faster deeper in.
        let shallow = edge_scroll(top, bottom, 480.0, 0.016);
        let deep = edge_scroll(top, bottom, 500.0, 0.016);
        assert!(0.0 < shallow && shallow < deep);
        // Past the edge the speed keeps growing toward the cap.
        let past = edge_scroll(top, bottom, 590.0, 0.016);
        assert!(deep < past && past <= 640.0 * 0.016 + f32::EPSILON);
        assert_eq!(edge_scroll(top, bottom, 700.0, 0.016), 640.0 * 0.016);
        // The top edge mirrors it, negative.
        assert!(edge_scroll(top, bottom, 120.0, 0.016) < 0.0);
        assert_eq!(edge_scroll(top, bottom, -40.0, 0.016), -640.0 * 0.016);
        // No frame time or a viewport too short for both bands: no scroll.
        assert_eq!(edge_scroll(top, bottom, 590.0, 0.0), 0.0);
        assert_eq!(edge_scroll(0.0, 50.0, 60.0, 0.016), 0.0);
    }
}
