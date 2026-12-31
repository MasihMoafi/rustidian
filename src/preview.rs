use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

#[path = "preview_html.rs"]
mod html;

#[derive(Clone, Default)]
struct Inline {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    highlight: Option<rustidian::highlight::Rgba>,
    native_highlight: Option<rustidian::highlight::NativeColor>,
    /// `==x==` or a bare `<mark>`: the document's default highlight, which a
    /// custom theme's `--text-highlight-bg` recolors. Explicit
    /// `style="background:…"` and native emoji colors keep their own paint.
    default_mark: bool,
    html: rustidian::inline_style::Style,
    link: Option<String>,
    /// The link's index in document order, shared with `editor::link_spans`, so
    /// reading view can rewrite exactly this link in the source.
    link_ordinal: Option<usize>,
    math: Option<rustidian::math::Span>,
}
#[derive(Clone, Default)]
struct Block {
    parts: Vec<Inline>,
    heading: u8,
    quote: bool,
    code: Option<Code>,
    math: Option<Inline>,
    table: Option<Table>,
    rule: bool,
    image: Option<String>,
    task: Option<(usize, bool)>,
    list_depth: usize,
    loose_item: bool,
    callout: Option<CalloutBlock>,
    ordinal: usize,
    /// Inside `align="center"` HTML.
    center: bool,
    right: bool,
    /// Where a linked image leads.
    image_link: Option<String>,
    /// Images that follow this one in the same paragraph, shown beside it (a row of badges).
    row: Vec<RowImage>,
    /// While parsing: this image joins the previous block's row.
    joins_row: bool,
    /// An HTML table, themed picture, video or disclosure, laid out by both views.
    html: Option<String>,
}
#[derive(Clone, Default)]
struct RowImage {
    uri: String,
    alt: String,
    link: Option<String>,
}
#[derive(Clone)]
struct CalloutBlock {
    model: rustidian::callouts::Callout,
    children: Vec<Block>,
    ordinal: usize,
}
struct CalloutFrame {
    model: rustidian::callouts::Callout,
    parents: Vec<Block>,
    ordinal: usize,
}
#[derive(Clone, Default)]
struct Code {
    language: String,
    body: String,
}
#[derive(Clone, Default)]
struct Table {
    alignments: Vec<pulldown_cmark::Alignment>,
    /// A spanning first row, included in reading order for Find and Copy.
    has_title: bool,
    rows: Vec<Vec<Vec<Inline>>>,
}

/// Share the reading renderer's inline styles with editable table cells.
pub(crate) struct TableCell {
    parts: Vec<Inline>,
    /// True for real Markdown table cells; callout titles share this painter
    /// but must not pick up `--table-header-*` colors.
    in_table: bool,
    painted: RefCell<Option<(Weak<egui::Galley>, Vec<crate::math_inline::Placement>)>>,
}

impl TableCell {
    pub fn new(source: &str) -> Self {
        let (prepared, _) = prepare(source);
        let parsed = Parsed::new(&prepared);
        Self {
            parts: parsed
                .blocks
                .into_iter()
                .flat_map(|block| block.math.into_iter().chain(block.parts))
                .collect(),
            in_table: false,
            painted: RefCell::new(None),
        }
    }

    /// A cell owned by a Markdown table, so a custom theme's table header
    /// roles apply where the caller marks a row as the header.
    pub fn in_table(mut self) -> Self {
        self.in_table = true;
        self
    }

    pub fn plain_text(&self) -> String {
        self.parts.iter().map(|part| part.text.as_str()).collect()
    }

    pub fn layout(&self, ui: &egui::Ui, header: bool, width: f32) -> Arc<egui::Galley> {
        self.layout_color(ui, header, width, None)
    }

    pub fn layout_color(
        &self,
        ui: &egui::Ui,
        header: bool,
        width: f32,
        color: Option<egui::Color32>,
    ) -> Arc<egui::Galley> {
        self.layout_color_with_find(ui, header, width, color, &[])
    }

    pub fn layout_color_with_find(
        &self,
        ui: &egui::Ui,
        header: bool,
        width: f32,
        color: Option<egui::Color32>,
        matches: &[(std::ops::Range<usize>, bool)],
    ) -> Arc<egui::Galley> {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width;
        job.first_row_min_height = crate::theme::document_size(ui, 23.4);
        let mut math = Vec::new();
        let mut character = 0;
        let header_role = (header && self.in_table)
            .then(|| crate::theme::table_header_text(ui))
            .flatten();
        for part in &self.parts {
            let mut format = inline_format(ui, part, 0, Some(header), false, header_role);
            if let Some(color) = color {
                format.color = color;
            }
            if let Some(formula) = &part.math {
                if let Some(placement) = crate::math_inline::append(
                    ui,
                    &mut job,
                    &part.text,
                    &formula.formula,
                    formula.display,
                    format,
                    0.0,
                ) {
                    math.push(placement);
                }
            } else if matches.is_empty() {
                job.append(&part.text, 0.0, format);
            } else {
                append_highlighted_text(&mut job, &part.text, character, 0.0, format, matches);
            }
            character += part.text.chars().count();
        }
        if job.sections.is_empty() {
            job.append(
                "",
                0.0,
                inline_format(ui, &Inline::default(), 0, Some(header), false, header_role),
            );
        }
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        *self.painted.borrow_mut() = Some((Arc::downgrade(&galley), math));
        galley
    }

    pub fn paint(&self, ui: &egui::Ui, galley: &Arc<egui::Galley>, origin: egui::Pos2) {
        if let Some((owner, placements)) = &*self.painted.borrow()
            && owner.ptr_eq(&Arc::downgrade(galley))
        {
            for placement in placements {
                crate::math_inline::paint(ui, galley, origin, placement);
            }
        }
    }

    pub fn link_at(&self, character: usize) -> Option<&str> {
        let mut offset = 0;
        self.parts.iter().find_map(|part| {
            let end = offset + part.text.chars().count();
            let hit = (offset..end).contains(&character);
            offset = end;
            hit.then_some(part.link.as_deref()).flatten()
        })
    }
}
#[derive(Clone, Default)]
struct Parsed {
    source: String,
    blocks: Vec<Block>,
    fallback: bool,
}

/// Only suppress title markup when the Markdown parser actually found its table.
fn table_titles(source: &str) -> std::collections::VecDeque<(usize, usize, String)> {
    if !source.contains(rustidian::tables::TITLE_MARKER) {
        return Default::default();
    }
    Parser::new_ext(source, rustidian::editor::markdown_options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            if !matches!(event, Event::Start(Tag::Table(_))) {
                return None;
            }
            let (start, title) = rustidian::tables::title_before(source, range.start)?;
            Some((start, range.start, title))
        })
        .collect()
}

impl Parsed {
    fn new(source: &str) -> Self {
        let mut parsed = Self {
            source: source.into(),
            ..Self::default()
        };
        let mut marked = source.to_owned();
        let math = rustidian::math::spans(source);
        if source.contains("==") {
            for range in rustidian::editor::Markdown::parse(source)
                .highlights
                .into_iter()
                .filter(|range| !math.iter().any(|math| ranges_overlap(range, &math.range)))
                .rev()
            {
                let native = rustidian::highlight::NativeColor::prefix(
                    &source[range.start + 2..range.end - 2],
                );
                marked.replace_range(range.end - 2..range.end, "</mark>");
                marked.replace_range(
                    range.start..range.start + 2 + native.map_or(0, |(_, size)| size),
                    native.map_or("<mark>", |(color, _)| color.tag()),
                );
            }
        }
        let (expanded, html) = rustidian::html_layout::reading_source(&marked);
        let source = expanded.as_str();
        let math = rustidian::math::spans(source);
        let mut block = Block::default();
        let mut style = Inline::default();
        let mut highlights = Vec::new();
        let mut list: Vec<Option<u64>> = Vec::new();
        let mut task_count = 0;
        let mut quote = 0;
        let mut plain_quotes = 0;
        let mut quote_frames: Vec<Option<CalloutFrame>> = Vec::new();
        let mut callout_ordinal = 0;
        let mut code_ordinal = 0;
        let mut link_count = 0;
        let mut table_ordinal = 0;
        let mut original_code = None;
        let mut table_row = Vec::new();
        let mut row_columns = 0;
        let mut titles = table_titles(source);
        // Open HTML wrapper elements and whether each centres its content.
        let mut html_stack: Vec<(String, Option<rustidian::html_layout::Alignment>)> = Vec::new();
        // An image just ended in this paragraph, so a following one joins its row.
        let mut image_row = false;
        let flush = |block: &mut Block, blocks: &mut Vec<Block>| {
            if !block.parts.is_empty()
                || block.rule
                || block.image.is_some()
                || block.task.is_some()
                || block.code.is_some()
                || block.math.is_some()
                || block.table.is_some()
                || block.callout.is_some()
                || block.html.is_some()
            {
                blocks.push(std::mem::take(block));
            }
        };
        for (event, range) in
            Parser::new_ext(source, rustidian::editor::markdown_options()).into_offset_iter()
        {
            let block_html = matches!(event, Event::Html(_));
            if let Some(&(start, header, _)) = titles.front()
                && range.start < header
                && range.end <= header
                && (range.start >= start
                    || (range.end == start && matches!(event, Event::SoftBreak | Event::HardBreak)))
                && !matches!(event, Event::End(TagEnd::Paragraph))
            {
                continue;
            }
            if quote_frames
                .iter()
                .rev()
                .flatten()
                .next()
                .is_some_and(|frame| {
                    range.start >= frame.model.marker.start && range.end <= frame.model.header.end
                })
                && matches!(
                    event,
                    Event::Text(_)
                        | Event::Code(_)
                        | Event::InlineMath(_)
                        | Event::DisplayMath(_)
                        | Event::SoftBreak
                        | Event::HardBreak
                        | Event::Start(
                            Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. }
                        )
                        | Event::End(
                            TagEnd::Strong
                                | TagEnd::Emphasis
                                | TagEnd::Strikethrough
                                | TagEnd::Link
                        )
                )
            {
                continue;
            }
            match event {
                Event::TaskListMarker(checked) => {
                    block.task = Some((task_count, checked));
                    task_count += 1;
                    block.parts.pop();
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    if block.table.is_some() {
                        parsed.fallback = true;
                    }
                    let joins = image_row
                        && block.table.is_none()
                        && block.parts.iter().all(|part| part.text.trim().is_empty());
                    if joins {
                        block.parts.clear();
                    } else {
                        flush(&mut block, &mut parsed.blocks);
                    }
                    block.image = Some(dest_url.into_string());
                    block.image_link = style.link.clone();
                    block.joins_row = joins;
                }
                Event::End(TagEnd::Image) => {
                    join_or_flush(&mut block, &mut parsed.blocks);
                    image_row = true;
                }
                Event::Start(Tag::Heading { level, .. }) => block.heading = level as u8,
                Event::Start(Tag::CodeBlock(kind)) => {
                    flush(&mut block, &mut parsed.blocks);
                    block.ordinal = code_ordinal;
                    code_ordinal += 1;
                    let language = match kind {
                        CodeBlockKind::Fenced(language) => {
                            if quote == 0 && list.is_empty() {
                                original_code = rustidian::editor::CodeBlock::fenced(
                                    source,
                                    range,
                                    language.to_string(),
                                )
                                .content(source)
                                .map(str::to_owned);
                            }
                            language.into_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    block.quote = plain_quotes > 0;
                    block.list_depth = list.len();
                    block.code = Some(Code {
                        language,
                        body: String::new(),
                    });
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    flush(&mut block, &mut parsed.blocks);
                    if let Some(callout) = rustidian::callouts::Callout::from_range(source, range) {
                        quote_frames.push(Some(CalloutFrame {
                            model: callout,
                            parents: std::mem::take(&mut parsed.blocks),
                            ordinal: callout_ordinal,
                        }));
                        callout_ordinal += 1;
                    } else {
                        quote_frames.push(None);
                        plain_quotes += 1;
                    }
                    quote += 1;
                    block.quote = plain_quotes > 0;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    flush(&mut block, &mut parsed.blocks);
                    if let Some(CalloutFrame {
                        model,
                        parents,
                        ordinal,
                    }) = quote_frames.pop().flatten()
                    {
                        let children = std::mem::replace(&mut parsed.blocks, parents);
                        parsed.blocks.push(Block {
                            callout: Some(CalloutBlock {
                                model,
                                children,
                                ordinal,
                            }),
                            ..Default::default()
                        });
                    } else {
                        plain_quotes -= 1;
                    }
                    quote -= 1;
                }
                Event::Start(Tag::Paragraph) => {
                    block.quote = plain_quotes > 0;
                    block.list_depth = list.len();
                    block.loose_item = !list.is_empty();
                }
                Event::Start(Tag::List(start)) => {
                    flush(&mut block, &mut parsed.blocks);
                    list.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    list.pop();
                }
                Event::Start(Tag::Item) => {
                    block.list_depth = list.len();
                    block.quote = plain_quotes > 0;
                    let marker = match list.last_mut() {
                        Some(Some(number)) => {
                            let marker = format!("{number}. ");
                            *number += 1;
                            marker
                        }
                        _ => "•  ".into(),
                    };
                    block.parts.push(Inline {
                        text: format!("{}{}", "  ".repeat(list.len().saturating_sub(1)), marker),
                        ..Default::default()
                    });
                }
                Event::Start(Tag::Strong) => style.bold = true,
                Event::End(TagEnd::Strong) => style.bold = false,
                Event::Start(Tag::Emphasis) => style.italic = true,
                Event::End(TagEnd::Emphasis) => style.italic = false,
                Event::Start(Tag::Strikethrough) => style.strike = true,
                Event::End(TagEnd::Strikethrough) => style.strike = false,
                Event::Start(Tag::Link { dest_url, .. }) => {
                    style.link = Some(dest_url.into_string());
                    style.link_ordinal = Some(link_count);
                    link_count += 1;
                }
                Event::End(TagEnd::Link) => {
                    style.link = None;
                    style.link_ordinal = None;
                }
                Event::Text(text) => {
                    if !text.trim().is_empty() && block.image.is_none() {
                        image_row = false;
                    }
                    if let Some(code) = &mut block.code {
                        code.body.push_str(&text);
                    } else {
                        block.parts.push(Inline {
                            text: text.into_string(),
                            ..style.clone()
                        });
                    }
                }
                Event::InlineMath(_) | Event::DisplayMath(_) => {
                    let part = Inline {
                        text: source[range.clone()].into(),
                        math: math.iter().find(|math| math.range == range).cloned(),
                        ..style.clone()
                    };
                    if part.math.as_ref().is_some_and(|math| math.display) && block.table.is_none()
                    {
                        let quote = block.quote;
                        let list_depth = block.list_depth;
                        flush(&mut block, &mut parsed.blocks);
                        parsed.blocks.push(Block {
                            math: Some(part),
                            quote,
                            list_depth,
                            ..Default::default()
                        });
                        block.quote = quote;
                        block.list_depth = list_depth;
                    } else {
                        block.parts.push(part);
                    }
                }
                Event::Code(text) => block.parts.push(Inline {
                    text: text.into_string(),
                    code: true,
                    ..style.clone()
                }),
                Event::SoftBreak => block.parts.push(Inline {
                    text: "\n".into(),
                    ..style.clone()
                }),
                Event::HardBreak => block.parts.push(Inline {
                    text: "\n".into(),
                    ..style.clone()
                }),
                Event::End(TagEnd::CodeBlock) => {
                    if let Some(body) = original_code.take()
                        && let Some(code) = &mut block.code
                    {
                        code.body = body;
                    }
                    flush(&mut block, &mut parsed.blocks);
                }
                Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => {
                    flush(&mut block, &mut parsed.blocks);
                    image_row = false;
                }
                Event::End(TagEnd::HtmlBlock) => {
                    flush(&mut block, &mut parsed.blocks);
                    image_row = false;
                }
                Event::Html(fragment) | Event::InlineHtml(fragment) => {
                    for token in rustidian::html_layout::tokens(&fragment) {
                        match token {
                            rustidian::html_layout::Token::Comment(_) => {}
                            rustidian::html_layout::Token::Text(text) => {
                                let mut text = rustidian::html_layout::decode(&fragment[text]);
                                if block_html {
                                    text = collapse_whitespace(&text);
                                    if block.parts.is_empty() {
                                        text = text.trim_start().to_owned();
                                    }
                                }
                                if text.trim().is_empty()
                                    && (block.parts.is_empty() || block_html && image_row)
                                {
                                    continue;
                                }
                                image_row = false;
                                block.parts.push(Inline {
                                    text,
                                    ..style.clone()
                                });
                            }
                            rustidian::html_layout::Token::Tag(tag) => match tag.name.as_str() {
                                "rustidianfragment" => {
                                    if !tag.closing
                                        && let Some(source) = tag
                                            .attribute("index")
                                            .and_then(|index| index.parse::<usize>().ok())
                                            .and_then(|index| html.get(index))
                                    {
                                        flush(&mut block, &mut parsed.blocks);
                                        parsed.blocks.push(Block {
                                            html: Some(marked[source.range.clone()].to_owned()),
                                            center: html_alignment(&html_stack)
                                                == Some(rustidian::html_layout::Alignment::Center),
                                            ..Default::default()
                                        });
                                        image_row = false;
                                    }
                                }
                                "img" => {
                                    let Some(src) = tag.attribute("src") else {
                                        continue;
                                    };
                                    let joins = image_row
                                        && block
                                            .parts
                                            .iter()
                                            .all(|part| part.text.trim().is_empty());
                                    if joins {
                                        block.parts.clear();
                                    } else {
                                        flush(&mut block, &mut parsed.blocks);
                                    }
                                    let alt = tag.attribute("alt").unwrap_or_default();
                                    block.image = Some(src.into());
                                    block.image_link = style.link.clone();
                                    block.joins_row = joins;
                                    block.center = html_alignment(&html_stack)
                                        == Some(rustidian::html_layout::Alignment::Center);
                                    block.right = html_alignment(&html_stack)
                                        == Some(rustidian::html_layout::Alignment::Right);
                                    block.parts.push(Inline {
                                        text: match (
                                            tag.attribute("width")
                                                .filter(|_| tag.length("width", 1.0).is_some()),
                                            tag.pixels("height"),
                                        ) {
                                            (Some(width), Some(height)) => {
                                                format!("{alt}|{width}x{height}")
                                            }
                                            (Some(width), None) => format!("{alt}|{width}"),
                                            (None, Some(height)) => format!("{alt}|x{height}"),
                                            _ => alt.into(),
                                        },
                                        ..Default::default()
                                    });
                                    join_or_flush(&mut block, &mut parsed.blocks);
                                    image_row = true;
                                }
                                "br" => block.parts.push(Inline {
                                    text: "\n".into(),
                                    ..style.clone()
                                }),
                                "b" | "strong" => style.bold = !tag.closing,
                                "i" | "em" => style.italic = !tag.closing,
                                "s" | "del" | "strike" => style.strike = !tag.closing,
                                "u" | "ins" => {
                                    style.html.underline = (!tag.closing).then_some(true)
                                }
                                "sub" | "sup" => {
                                    style.html.script = if tag.closing {
                                        None
                                    } else {
                                        Some(if tag.name == "sup" { 1 } else { -1 })
                                    }
                                }
                                "mark" | "span" => {
                                    let raw = &fragment[tag.range.clone()];
                                    if let Some(color) =
                                        rustidian::highlight::NativeColor::from_tag(raw)
                                    {
                                        highlights.push((
                                            rustidian::inline_style::Element::Mark,
                                            style.html,
                                            style.highlight,
                                            style.native_highlight,
                                            style.default_mark,
                                        ));
                                        style.highlight = None;
                                        style.native_highlight = Some(color);
                                        style.default_mark = false;
                                    } else {
                                        match rustidian::inline_style::parse(raw) {
                                            Some(rustidian::inline_style::Tag::Open(
                                                element,
                                                value,
                                            )) => {
                                                highlights.push((
                                                    element,
                                                    style.html,
                                                    style.highlight,
                                                    style.native_highlight,
                                                    style.default_mark,
                                                ));
                                                style.html.overlay(value);
                                                if let Some(background) = value.background {
                                                    style.highlight = Some(background);
                                                    style.native_highlight = None;
                                                }
                                                // A <mark> whose style names no
                                                // background keeps the default
                                                // document highlight.
                                                style.default_mark = element
                                                    == rustidian::inline_style::Element::Mark
                                                    && !tag.attribute("style").is_some_and(|css| {
                                                        css.to_ascii_lowercase()
                                                            .contains("background")
                                                    });
                                            }
                                            Some(rustidian::inline_style::Tag::Close(element))
                                                if highlights.last().is_some_and(
                                                    |(open, _, _, _, _)| *open == element,
                                                ) =>
                                            {
                                                let (_, value, highlight, native, marked) =
                                                    highlights.pop().unwrap();
                                                style.html = value;
                                                style.highlight = highlight;
                                                style.native_highlight = native;
                                                style.default_mark = marked;
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                "a" => {
                                    style.link = if tag.closing {
                                        None
                                    } else {
                                        tag.attribute("href").map(str::to_owned)
                                    }
                                }
                                "picture" | "source" => {}
                                "div" | "p" | "center" | "summary" => {
                                    flush(&mut block, &mut parsed.blocks);
                                    image_row = false;
                                    if tag.closing {
                                        if let Some(index) = html_stack
                                            .iter()
                                            .rposition(|(name, _)| *name == tag.name)
                                        {
                                            html_stack.truncate(index);
                                        }
                                    } else {
                                        html_stack.push((tag.name.clone(), tag.alignment()));
                                    }
                                    if tag.name == "summary" {
                                        style.bold = !tag.closing;
                                    }
                                    block.center = html_alignment(&html_stack)
                                        == Some(rustidian::html_layout::Alignment::Center);
                                    block.right = html_alignment(&html_stack)
                                        == Some(rustidian::html_layout::Alignment::Right);
                                }
                                // Unknown tags are inert containers; their text remains visible.
                                _ => {}
                            },
                        }
                    }
                }
                Event::Rule => {
                    flush(&mut block, &mut parsed.blocks);
                    parsed.blocks.push(Block {
                        rule: true,
                        ..Default::default()
                    });
                }
                Event::Start(Tag::Table(alignments)) => {
                    flush(&mut block, &mut parsed.blocks);
                    block.ordinal = table_ordinal;
                    table_ordinal += 1;
                    let mut table = Table {
                        alignments,
                        ..Default::default()
                    };
                    if titles.front().is_some_and(|title| title.1 == range.start)
                        && let Some((_, _, text)) = titles.pop_front()
                    {
                        table.has_title = true;
                        table.rows.push(vec![vec![Inline {
                            text,
                            bold: true,
                            ..Default::default()
                        }]]);
                    }
                    block.table = Some(table);
                    table_row.clear();
                }
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    if let Some(table) = &block.table {
                        let line = source[range].lines().next().unwrap_or_default();
                        row_columns =
                            rustidian::tables::parse_row_columns(line, table.alignments.len());
                    }
                }
                Event::End(TagEnd::TableCell) => {
                    table_row.push(std::mem::take(&mut block.parts));
                }
                Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                    if let Some(table) = &mut block.table {
                        table_row.truncate(row_columns);
                        table.rows.push(std::mem::take(&mut table_row));
                    }
                }
                Event::End(TagEnd::Table) => flush(&mut block, &mut parsed.blocks),
                _ => {}
            }
            block.center =
                html_alignment(&html_stack) == Some(rustidian::html_layout::Alignment::Center);
            block.right =
                html_alignment(&html_stack) == Some(rustidian::html_layout::Alignment::Right);
        }
        flush(&mut block, &mut parsed.blocks);
        parsed
    }
}

fn html_alignment(
    stack: &[(String, Option<rustidian::html_layout::Alignment>)],
) -> Option<rustidian::html_layout::Alignment> {
    stack.iter().rev().find_map(|(_, alignment)| *alignment)
}

/// Centre each row of a paragraph within its widest row (`align="center"`).
fn center_rows(galley: &mut Arc<egui::Galley>, fraction: f32) {
    let width = galley
        .rows
        .iter()
        .map(|row| row.row.size.x)
        .fold(0.0, f32::max);
    let galley = Arc::make_mut(galley);
    let mut bounds = egui::Rect::NOTHING;
    for row in &mut galley.rows {
        row.pos.x += ((width - row.row.size.x) * fraction).max(0.0);
        bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
    }
    galley.rect.min.x = 0.0;
    galley.rect.max.x = width;
    galley.mesh_bounds = bounds;
}

/// One image of a paragraph, at its original size up to its `|width` hint and the page width.
fn show_image(ui: &mut egui::Ui, item: &RowImage) -> egui::Response {
    let (alt, hint) = item.alt.rsplit_once('|').unwrap_or((&item.alt, &item.alt));
    let (width, height) = hint.split_once('x').unwrap_or((hint, ""));
    let dimension = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let width = width
        .strip_suffix('%')
        .and_then(dimension)
        .map(|percent| ui.available_width() * percent / 100.0)
        .or_else(|| dimension(width));
    crate::media_ui::image(
        ui,
        &item.uri,
        alt,
        width,
        dimension(height),
        item.link.is_some(),
    )
}

/// HTML shows any run of spaces and line breaks as one space.
fn collapse_whitespace(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() && ch != '\u{a0}' {
            if !space {
                output.push(' ');
            }
            space = true;
        } else {
            output.push(ch);
            space = false;
        }
    }
    output
}

/// An image that follows another in the same paragraph joins its row; any other block stands alone.
fn join_or_flush(block: &mut Block, blocks: &mut Vec<Block>) {
    if block.joins_row
        && let Some(last) = blocks.last_mut().filter(|last| last.image.is_some())
    {
        let joined = std::mem::take(block);
        last.row.push(RowImage {
            uri: joined.image.unwrap_or_default(),
            alt: joined.parts.iter().map(|part| part.text.as_str()).collect(),
            link: joined.image_link,
        });
    } else if block.image.is_some() || !block.parts.is_empty() {
        block.joins_row = false;
        blocks.push(std::mem::take(block));
    }
}

/// Translate wiki links to intercepted native actions, retaining fenced code verbatim.
pub fn prepare(text: &str) -> (String, Vec<(String, String)>) {
    let mut output = String::new();
    let mut links = Vec::new();
    let mut previous = 0;
    let math = rustidian::math::spans(text);
    for (span, target) in rustidian::vault::wiki_spans(text) {
        if math.iter().any(|math| ranges_overlap(&span, &math.range)) {
            continue;
        }
        let destination = format!("rust-note-{}", links.len());
        let label = target
            .split_once('|')
            .map(|(_, label)| label)
            .unwrap_or(&target);
        output.push_str(&text[previous..span.start]);
        output.push_str(&format!("[{label}]({destination})"));
        previous = span.end;
        links.push((destination, target));
    }
    output.push_str(&text[previous..]);
    (output, links)
}

fn ranges_overlap(first: &std::ops::Range<usize>, second: &std::ops::Range<usize>) -> bool {
    first.start < second.end && second.start < first.end
}

fn prepare_images(markdown: &str, resolve: impl Fn(&str) -> Option<String>) -> String {
    let mut prepared = String::new();
    let mut previous = 0;
    for math in rustidian::math::spans(markdown) {
        prepared.push_str(&rustidian::assets::prepare_images(
            &markdown[previous..math.range.start],
            &resolve,
        ));
        prepared.push_str(&markdown[math.range.clone()]);
        previous = math.range.end;
    }
    prepared.push_str(&rustidian::assets::prepare_images(
        &markdown[previous..],
        resolve,
    ));
    prepared
}

#[derive(Clone, Copy)]
pub struct FindState<'a> {
    pub query: &'a str,
    pub selected: usize,
    pub scroll_to_selected: bool,
}

struct ActiveFind<'a> {
    query: &'a str,
    target: usize,
    next_match: usize,
    scroll_to_selected: bool,
}

impl<'a> ActiveFind<'a> {
    fn next_matches(&mut self, text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
        let found = rustidian::editor::find_matches(text, self.query);
        let mut tagged = Vec::with_capacity(found.len());
        for range in found {
            let active = self.next_match == self.target;
            self.next_match += 1;
            tagged.push((range, active));
        }
        tagged
    }

    fn skip(&mut self, count: usize) {
        self.next_match += count;
    }

    fn record_active(&self, ui: &egui::Ui, rect: egui::Rect) {
        if self.scroll_to_selected {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        if crate::ui_probe::enabled() {
            crate::ui_probe::record(ui.ctx(), "find-match", rect);
        }
    }
}

pub(crate) fn find_match_bg(active: bool) -> egui::Color32 {
    if active {
        egui::Color32::from_rgba_unmultiplied(170, 135, 20, 115)
    } else {
        egui::Color32::from_rgba_unmultiplied(170, 135, 20, 45)
    }
}

fn parts_text(parts: &[Inline]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

fn count_matches_in_block(block: &Block, query: &str) -> usize {
    if let Some(callout) = &block.callout {
        let title = TableCell::new(&callout.model.title).plain_text();
        rustidian::editor::find_matches(&title, query).len()
            + count_matches_in_blocks(&callout.children, query)
    } else if let Some(part) = &block.math {
        rustidian::editor::find_matches(&part.text, query).len()
    } else if let Some(table) = &block.table {
        table
            .rows
            .iter()
            .flat_map(|row| row.iter())
            .map(|cell| rustidian::editor::find_matches(&parts_text(cell), query).len())
            .sum()
    } else if let Some(code) = &block.code {
        if code.language.eq_ignore_ascii_case("mermaid") {
            0
        } else {
            rustidian::editor::find_matches(&crate::code_ui::display_text(&code.body), query).len()
        }
    } else if block.image.is_some() || block.rule {
        0
    } else {
        rustidian::editor::find_matches(&parts_text(&block.parts), query).len()
    }
}

fn count_matches_in_blocks(blocks: &[Block], query: &str) -> usize {
    blocks
        .iter()
        .map(|block| count_matches_in_block(block, query))
        .sum()
}

fn append_highlighted_text(
    job: &mut egui::text::LayoutJob,
    text: &str,
    part_char_start: usize,
    mut leading: f32,
    format: egui::TextFormat,
    matches: &[(std::ops::Range<usize>, bool)],
) {
    let char_count = text.chars().count();
    let part_char_end = part_char_start + char_count;
    if !matches
        .iter()
        .any(|(range, _)| range.start < part_char_end && range.end > part_char_start)
    {
        job.append(text, leading, format);
        return;
    }
    let offsets: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let mut cursor = 0usize;
    for (range, is_active) in matches {
        let overlap_start = range
            .start
            .max(part_char_start)
            .saturating_sub(part_char_start);
        let overlap_end = range.end.min(part_char_end).saturating_sub(part_char_start);
        if overlap_start >= overlap_end {
            continue;
        }
        if cursor < overlap_start {
            job.append(
                &text[offsets[cursor]..offsets[overlap_start]],
                leading,
                format.clone(),
            );
            leading = 0.0;
        }
        let mut hit = format.clone();
        hit.background = find_match_bg(*is_active);
        job.append(
            &text[offsets[overlap_start]..offsets[overlap_end]],
            leading,
            hit,
        );
        leading = 0.0;
        cursor = overlap_end;
    }
    if cursor < char_count {
        job.append(&text[offsets[cursor]..], leading, format);
    }
}

pub fn show(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    tab: &mut rustidian::tab::Tab,
    anchor: Option<&str>,
    vault: Option<&rustidian::vault::Vault>,
) -> Option<String> {
    show_with_find(ui, cache, tab, anchor, vault, None)
}

pub fn step_heading(ctx: &egui::Context, tab: &rustidian::tab::Tab, forward: bool) {
    let id = egui::Id::unique((tab.id(), tab.editor_path()));
    ctx.data_mut(|d| d.insert_temp(id.with("step-heading"), forward));
    ctx.request_repaint();
}

pub fn show_with_find(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    tab: &mut rustidian::tab::Tab,
    anchor: Option<&str>,
    vault: Option<&rustidian::vault::Vault>,
    find: Option<FindState<'_>>,
) -> Option<String> {
    let id = egui::Id::unique((tab.id(), tab.editor_path()));
    render(ui, cache, tab, anchor, vault, id, None, find)
}

pub fn show_embedded(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &mut String,
    from: &std::path::Path,
    id: egui::Id,
    context: &mut crate::note_embed_ui::Context<'_>,
) -> Option<String> {
    let mut document = rustidian::vault::Document::new(from.to_owned());
    document.text.clone_from(text);
    let mut tab = rustidian::tab::Tab::new(document);
    let vault = context.vault;
    let follow = render(
        ui,
        cache,
        &mut tab,
        None,
        Some(vault),
        id,
        Some(context),
        None,
    );
    *text = tab.document.text;
    follow
}

/// Render an inactive HTML region in Live preview without editing its source.
pub(crate) fn show_fragment(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    source: &str,
    from: &std::path::Path,
    id: egui::Id,
    vault: Option<&rustidian::vault::Vault>,
) -> Option<String> {
    let (markdown, links) = prepare(source);
    let markdown = prepare_images(&markdown, |target| {
        let target = links
            .iter()
            .find(|(key, _)| key == target)
            .map_or(target, |(_, target)| target);
        rustidian::assets::image_uri(vault, from, target)
            .or_else(|| rustidian::assets::video_uri(vault, from, target))
    });
    let parsed = ui.ctx().data_mut(|data| {
        let key = id.with("html-parse");
        if let Some(parsed) = data.get_temp::<Arc<Parsed>>(key)
            && parsed.source == markdown
        {
            return parsed;
        }
        let parsed = Arc::new(Parsed::new(&markdown));
        data.insert_temp(key, parsed.clone());
        parsed
    });
    let top = ui.cursor().top();
    let clicked = show_blocks(
        ui,
        &parsed.blocks,
        &links,
        None,
        &mut None,
        from,
        id,
        None,
        cache,
        vault,
        None,
    );
    let height = (ui.cursor().top() - top).max(24.0);
    let changed = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<f32>(id.with("html-height"));
        data.insert_temp(id.with("html-height"), height);
        previous.is_none_or(|previous| (previous - height).abs() > 0.5)
    });
    if changed {
        ui.ctx().request_repaint();
    }
    clicked
}

pub(crate) fn fragment_height(ctx: &egui::Context, id: egui::Id) -> f32 {
    ctx.data(|data| data.get_temp::<f32>(id.with("html-height")))
        .unwrap_or(120.0)
}

#[allow(clippy::too_many_arguments)]
fn render(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    tab: &mut rustidian::tab::Tab,
    anchor: Option<&str>,
    vault: Option<&rustidian::vault::Vault>,
    document_id: egui::Id,
    embedding: Option<&mut crate::note_embed_ui::Context<'_>>,
    find: Option<FindState<'_>>,
) -> Option<String> {
    let embedded = embedding.is_some();
    let text = &tab.document.text;
    let from = &tab.document.path;
    let body = rustidian::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let text = &text[body..];
    let (markdown, links) = prepare(text);
    let markdown = prepare_images(&markdown, |destination| {
        let target = links
            .iter()
            .find(|(id, _)| id == destination)
            .map_or(destination, |(_, target)| target);
        rustidian::assets::image_uri(vault, from, target)
            .or_else(|| rustidian::assets::video_uri(vault, from, target))
            .or_else(|| {
                (embedded
                    && links.iter().any(|(id, _)| id == destination)
                    && crate::note_embed_ui::is_note(target))
                .then(|| format!("rust-note-embed:{destination}"))
            })
    });
    let id = ui.scope_id().with("reading-blocks");
    let parsed = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<Arc<Parsed>>(id);
        if let Some(previous) = previous
            && previous.source == markdown
        {
            return previous;
        }
        let parsed = Arc::new(Parsed::new(&markdown));
        data.insert_temp(id, parsed.clone());
        parsed
    });
    if !parsed.fallback {
        let mut task = None;
        let select_all_id = document_id.with("select-all");
        let mut select_all = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(select_all_id))
            .unwrap_or(false);
        // Select all lasts until Escape or a press on the note; Ctrl+A starts it.
        if ui.input(|input| input.key_pressed(egui::Key::Escape))
            || ui.input(|input| input.pointer.any_pressed())
                && ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|pos| ui.ctx().layer_id_at(pos) == Some(ui.layer_id()))
        {
            select_all = false;
        }
        // Buttons can retain keyboard focus after a pointer press. They must not
        // disable the note's Select all shortcut; an actual text editor owns it.
        if !embedded && ui.is_enabled() && !ui.ctx().text_edit_focused() && take_select_all_key(ui)
        {
            select_all = true;
            clear_label_selection(ui.ctx());
        }
        // Pressing the menu's Copy ends egui's text selection when this pass ends,
        // and egui gathers selected text only while a copy is pending, so ask for
        // the copy before this pass draws the text.
        let menu = document_id.with("reading-menu");
        if !select_all
            && egui::Popup::is_id_open(ui.ctx(), menu)
            && ui
                .ctx()
                .data(|data| data.get_temp::<egui::Rect>(menu.with("copy")))
                .is_some_and(|copy| {
                    // A click within one frame leaves no press origin; use its position.
                    ui.input(|input| {
                        input.pointer.primary_pressed()
                            && input
                                .pointer
                                .interact_pos()
                                .is_some_and(|pos| copy.contains(pos))
                    })
                })
        {
            ui.ctx()
                .input_mut(|input| input.events.push(egui::Event::Copy));
        }
        let top = ui.cursor().top();
        let mut active_find = find.filter(|find| !find.query.is_empty()).and_then(|find| {
            let total = count_matches_in_blocks(&parsed.blocks, find.query);
            (total > 0).then(|| ActiveFind {
                query: find.query,
                target: find.selected.min(total - 1),
                next_match: 0,
                scroll_to_selected: find.scroll_to_selected,
            })
        });
        let mut follow = show_blocks(
            ui,
            &parsed.blocks,
            &links,
            anchor,
            &mut task,
            from,
            document_id,
            embedding,
            cache,
            vault,
            active_find.as_mut(),
        );
        // The reading-view unlink strip: hovering a link stashes its target,
        // rect and document-order ordinal; the strip offers an x that strips
        // the markup while keeping the visible text, like Notion's unlink.
        let strip_key = document_id.with("reading-link-strip");
        let strip = ui
            .ctx()
            .data_mut(|data| data.get_temp::<(String, egui::Rect, usize)>(strip_key));
        if let Some((target, anchor_rect, ordinal)) = strip {
            let screen = ui.ctx().content_rect();
            let position = egui::pos2(
                anchor_rect
                    .left()
                    .min(screen.right() - 210.0)
                    .max(screen.left()),
                if anchor_rect.top() - screen.top() >= 48.0 {
                    anchor_rect.top() - 48.0
                } else {
                    anchor_rect.bottom() + 4.0
                },
            );
            let mut unlink_clicked = false;
            let strip_id = document_id.with("reading-unlink-strip");
            let popup = egui::Area::new(strip_id)
                .order(egui::Order::Foreground)
                .fixed_pos(position)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::theme::space::S;
                            let mut label =
                                rustidian::paths::decode(&target).unwrap_or_else(|| target.clone());
                            if label.chars().count() > 30 {
                                label = label.chars().take(29).collect::<String>() + "…";
                            }
                            ui.label(egui::RichText::new(label).size(12.5).weak());
                            let (open, unlink) = crate::theme::link_actions(ui);
                            crate::ui_probe::record(ui.ctx(), "reading-link-open", open.rect);
                            if crate::theme::link_clicked(&open) {
                                follow = Some(target.clone());
                            }
                            crate::ui_probe::record(ui.ctx(), "reading-link-unlink", unlink.rect);
                            crate::ui_probe::record(ui.ctx(), "reading-link-popup", ui.min_rect());
                            if unlink.clicked() {
                                unlink_clicked = true;
                            }
                        });
                    });
                });
            crate::page_preview::reserve_link_controls(ui.ctx(), anchor_rect, popup.response.rect);
            if unlink_clicked {
                let before = tab.document.clone();
                if rustidian::editor::unlink_ordinal(&mut tab.document.text, ordinal).is_some() {
                    if let Some(vault) = vault {
                        crate::editor_ui::record_document_edit(
                            ui.ctx(),
                            &vault.root,
                            &before,
                            &tab.document,
                        );
                    }
                    tab.edited();
                }
                ui.memory_mut(|memory| {
                    if let Some(focused) = memory.focused() {
                        memory.surrender_focus(focused);
                    }
                });
                ui.ctx().data_mut(|data| {
                    data.remove::<(String, egui::Rect, usize)>(strip_key);
                });
            } else {
                let pointer = ui.input(|input| input.pointer.interact_pos());
                let over_link = pointer.is_some_and(|pos| anchor_rect.expand(4.0).contains(pos));
                let over_popup =
                    pointer.is_some_and(|pos| popup.response.rect.expand(8.0).contains(pos));
                if !over_link && !over_popup {
                    ui.ctx().data_mut(|data| {
                        data.remove::<(String, egui::Rect, usize)>(strip_key);
                    });
                }
            }
        }
        let area = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        if !embedded {
            let speech = ui
                .ctx()
                .data_mut(|data| data.remove_temp::<Arc<Speech>>(document_id.with("read-aloud")))
                .unwrap_or_default();
            let mut read = speech.requested();
            reading_menu(
                ui,
                area,
                menu,
                &parsed.blocks,
                &mut select_all,
                &speech,
                &mut read,
            );
            read_selection(ui, area, document_id, select_all, &speech, &mut read);
            if let Some(text) = read {
                crate::read_aloud_service::speak(ui.ctx(), rustidian::speech_text::chunks(&text));
            }
        }
        if select_all {
            ui.painter()
                .rect_filled(area, 0.0, ui.visuals().selection.bg_fill);
            if ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Copy))
            }) {
                ui.ctx().copy_text(plain_text(&parsed.blocks));
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(select_all_id, select_all));
        if let Some(ordinal) = task
            && rustidian::editor::toggle_task(&mut tab.document.text, ordinal)
        {
            tab.edited();
        }
        return follow;
    }
    cache.link_hooks_clear();
    for (destination, _) in &links {
        cache.add_link_hook(destination);
    }
    CommonMarkViewer::new()
        .max_image_width(Some(ui.available_width() as usize))
        .show(ui, cache, &markdown);
    links.into_iter().find_map(|(destination, target)| {
        if cache.get_link_hook(&destination) == Some(true) {
            Some(target)
        } else {
            None
        }
    })
}

/// Obsidian's reading-view menu: Copy and Select all.
fn reading_menu(
    ui: &mut egui::Ui,
    area: egui::Rect,
    menu: egui::Id,
    blocks: &[Block],
    select_all: &mut bool,
    speech: &Speech,
    read: &mut Option<String>,
) {
    use crate::editor_ui::{MenuArea, menu_target, take_menu_click};
    menu_target(ui, area, MenuArea::Reading);
    let opened = take_menu_click(ui.ctx(), MenuArea::Reading).is_some();
    let selected = *select_all
        || ui
            .ctx()
            .plugin_opt::<egui::text_selection::LabelSelectionState>()
            .is_some_and(|plugin| plugin.lock().has_selection());
    let shown = egui::Popup::new(
        menu,
        ui.ctx().clone(),
        egui::PopupAnchor::PointerFixed,
        ui.layer_id(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .style(egui::menu::menu_style)
    .open_memory(opened.then_some(egui::SetOpenCommand::Bool(true)))
    .show(|ui| {
        crate::theme::menu_style(ui);
        ui.set_min_width(240.0);
        let copy = ui.add_enabled(selected, egui::Button::new("Copy").shortcut_text("Ctrl+C"));
        crate::ui_probe::record(ui.ctx(), "reading-menu:Copy", copy.rect);
        ui.ctx()
            .data_mut(|data| data.insert_temp(menu.with("copy"), copy.rect));
        // Text selected by dragging was copied when the press began (see `show`).
        if copy.is_pointer_button_down_on() || copy.clicked() {
            if *select_all {
                ui.ctx().copy_text(plain_text(blocks));
            }
            ui.close();
        }
        let all = ui.add(egui::Button::new("Select all").shortcut_text("Ctrl+A"));
        crate::ui_probe::record(ui.ctx(), "reading-menu:Select all", all.rect);
        if all.clicked() {
            *select_all = true;
            clear_label_selection(ui.ctx());
            ui.close();
        }
        ui.separator();
        // The selection widened to whole sentences, everything shown under Select all, else
        // the whole note as shown.
        let aloud = ui.button(if selected {
            "Read selection aloud"
        } else {
            "Read note aloud"
        });
        crate::ui_probe::record(ui.ctx(), "reading-menu:Read aloud", aloud.rect);
        if aloud.clicked() {
            let all = speech.all();
            *read = Some(match crate::read_aloud_service::selection(ui.ctx()) {
                Some(selected) if !*select_all => rustidian::speech_text::snap(&all, &selected),
                _ => all,
            });
            ui.close();
        }
        if crate::read_aloud_service::status().active {
            let stop = ui.button("Stop reading");
            crate::ui_probe::record(ui.ctx(), "reading-menu:Stop reading", stop.rect);
            if stop.clicked() {
                crate::read_aloud_service::stop(ui.ctx());
                ui.close();
            }
        }
    });
    if let Some(shown) = shown {
        crate::ui_probe::record(ui.ctx(), "reading-menu", shown.response.rect);
    }
}

/// A speaker beside a text selection, where the drag ended; pressing it reads the selection,
/// widened to whole sentences. Under Select all it sits at the top of the note.
fn read_selection(
    ui: &mut egui::Ui,
    area: egui::Rect,
    document_id: egui::Id,
    select_all: bool,
    speech: &Speech,
    read: &mut Option<String>,
) {
    let release = document_id.with("read-aloud-release");
    let shown = document_id.with("read-aloud-shown");
    if let Some(pos) = ui.input(|input| {
        input
            .pointer
            .any_released()
            .then(|| input.pointer.latest_pos())
            .flatten()
    }) && area.contains(pos)
    {
        ui.ctx().data_mut(|data| data.insert_temp(release, pos));
    }
    // A press clears the selection in this pass, so use the text saved when the speaker was drawn.
    if let Some(text) = crate::read_aloud_service::selection_speaker_pressed(
        ui,
        shown,
        document_id.with("read-aloud-selection"),
    ) {
        *read = Some(text);
        return;
    }
    let all = speech.all();
    let (anchor, text) = match crate::read_aloud_service::selection(ui.ctx()) {
        _ if select_all => (
            Some(egui::pos2(
                area.right() - 40.0,
                ui.clip_rect().top().max(area.top()) + 8.0,
            )),
            all.clone(),
        ),
        Some(selected) => (
            ui.ctx()
                .data(|data| data.get_temp::<egui::Pos2>(release))
                .map(|pos| pos + egui::vec2(10.0, 6.0)),
            rustidian::speech_text::snap(&all, &selected),
        ),
        None => (None, String::new()),
    };
    let clip = ui.clip_rect();
    let rect = crate::read_aloud_service::floating_button_rect(clip, anchor);
    let Some(rect) = rect else {
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(shown));
        return;
    };
    let text = if anchor.is_none() { all } else { text };
    crate::ui_probe::record(ui.ctx(), "read-aloud-selection", rect);
    crate::read_aloud_service::floating_speaker_button(
        ui,
        rect,
        clip,
        document_id.with("read-aloud-selection"),
        "Read aloud",
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(shown, (rect, text)));
}

/// Consume exactly Ctrl+A, leaving Ctrl+Shift+A to the agent shortcut.
fn take_select_all_key(ui: &egui::Ui) -> bool {
    ui.input_mut(|input| {
        let index = input.events.iter().position(|event| {
            matches!(
                event,
                egui::Event::Key { key: egui::Key::A, pressed: true, modifiers, .. }
                    if modifiers.matches_exact(egui::Modifiers::COMMAND)
            )
        });
        index.map(|index| input.events.remove(index)).is_some()
    })
}

fn clear_label_selection(ctx: &egui::Context) {
    if let Some(plugin) = ctx.plugin_opt::<egui::text_selection::LabelSelectionState>() {
        plugin.lock().clear_selection();
    }
}

/// The note's reading text, one block per line, as Select all copies it.
fn plain_text(blocks: &[Block]) -> String {
    fn collect(blocks: &[Block], lines: &mut Vec<String>) {
        let text =
            |parts: &[Inline]| -> String { parts.iter().map(|part| part.text.as_str()).collect() };
        for block in blocks {
            if let Some(callout) = &block.callout {
                if !callout.model.title.is_empty() {
                    lines.push(callout.model.title.clone());
                }
                collect(&callout.children, lines);
            } else if let Some(math) = &block.math {
                lines.push(math.text.clone());
            } else if let Some(table) = &block.table {
                for row in &table.rows {
                    let cells: Vec<String> = row.iter().map(|cell| text(cell.as_slice())).collect();
                    lines.push(cells.join("\t"));
                }
            } else if let Some(code) = &block.code {
                lines.push(code.body.trim_end_matches('\n').to_owned());
            } else if let Some(source) = &block.html {
                lines.push(html::plain(source));
            } else if block.image.is_none() && !block.rule {
                lines.push(text(block.parts.as_slice()));
            }
        }
    }
    let mut lines = Vec::new();
    collect(blocks, &mut lines);
    lines.join("\n")
}

fn matches_anchor(block: &Block, anchor: &str) -> bool {
    if let Some(callout) = &block.callout {
        return callout
            .children
            .iter()
            .any(|block| matches_anchor(block, anchor));
    }
    if anchor.starts_with('^') {
        return parts_text(&block.parts).split_whitespace().last() == Some(anchor);
    }
    block.heading > 0 && rustidian::structure::heading_matches(&parts_text(&block.parts), anchor)
}

#[allow(clippy::too_many_arguments)]
fn show_blocks(
    ui: &mut egui::Ui,
    blocks: &[Block],
    native_links: &[(String, String)],
    anchor: Option<&str>,
    task: &mut Option<usize>,
    from: &std::path::Path,
    document_id: egui::Id,
    mut embedding: Option<&mut crate::note_embed_ui::Context<'_>>,
    cache: &mut CommonMarkCache,
    vault: Option<&rustidian::vault::Vault>,
    mut active_find: Option<&mut ActiveFind<'_>>,
) -> Option<String> {
    let mut clicked = None;
    ui.style_mut().spacing.item_spacing.y = 0.0;
    let mut occurrences = std::collections::HashMap::new();
    let headings: Vec<_> = blocks
        .iter()
        .map(|block| {
            if block.heading == 0 {
                return None;
            }
            let title: String = block.parts.iter().map(|part| part.text.as_str()).collect();
            let occurrence = occurrences.entry(title.clone()).or_insert(0usize);
            let id = ui.make_persistent_id(("reading-fold", &title, *occurrence));
            *occurrence += 1;
            Some(id)
        })
        .collect();
    let unfold_for_find = active_find
        .as_deref()
        .filter(|find| find.scroll_to_selected)
        .map(|find| (find.query, find.target, find.next_match));
    // Choose once, before skipping folds. A later duplicate must not steal the scroll.
    let mut anchor_index = None;
    if anchor.is_some() || unfold_for_find.is_some() {
        let mut ancestors: Vec<(u8, usize)> = Vec::new();
        let mut find_cursor = unfold_for_find.map_or(0, |(_, _, start)| start);
        let mut find_done = unfold_for_find.is_none();
        for (index, block) in blocks.iter().enumerate() {
            if block.heading > 0 {
                while ancestors
                    .last()
                    .is_some_and(|&(level, _)| level >= block.heading)
                {
                    ancestors.pop();
                }
                ancestors.push((block.heading, index));
            }
            if anchor_index.is_none() && anchor.is_some_and(|a| matches_anchor(block, a)) {
                ui.ctx().data_mut(|data| {
                    for &(_, index) in &ancestors {
                        data.insert_temp(headings[index].unwrap(), false);
                    }
                });
                anchor_index = Some(index);
            }
            if let Some((query, target, _)) = unfold_for_find
                && !find_done
            {
                let count = count_matches_in_block(block, query);
                if (find_cursor..find_cursor + count).contains(&target) {
                    ui.ctx().data_mut(|data| {
                        for &(_, index) in &ancestors {
                            data.insert_temp(headings[index].unwrap(), false);
                        }
                    });
                    find_done = true;
                }
                find_cursor += count;
            }
            if (anchor.is_none() || anchor_index.is_some()) && find_done {
                break;
            }
        }
    }
    let step = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(document_id.with("step-heading")));
    let mut target = None;
    let mut folded_level = None;
    let mut speech = Speech::default();
    let heard = embedding.is_none().then(|| {
        crate::read_aloud_service::heard_block(ui, document_id, blocks.len(), || {
            blocks
                .iter()
                .map(|block| block.parts.iter().map(|part| part.text.as_str()).collect())
                .collect()
        })
    });
    for (index, block) in blocks.iter().enumerate() {
        let ordinal = block.ordinal;
        let table_index = block.ordinal;
        if let Some(level) = folded_level {
            if block.heading == 0 || block.heading > level {
                if let Some(find) = active_find.as_deref_mut() {
                    find.skip(count_matches_in_block(block, find.query));
                }
                continue;
            }
            folded_level = None;
        }
        if let Some(source) = &block.html {
            ui.add_space(crate::theme::space::S);
            let align = if block.right {
                egui::Align::Max
            } else if block.center {
                egui::Align::Center
            } else {
                egui::Align::Min
            };
            let response = ui.with_layout(egui::Layout::top_down(align), |ui| {
                html::show(
                    ui,
                    source,
                    &mut html::Context {
                        links: native_links,
                        from,
                        id: document_id.with(("html", index)),
                        vault,
                        cache: &mut *cache,
                    },
                )
            });
            if let Some(link) = response.inner {
                clicked = Some(link);
            }
            ui.add_space(crate::theme::space::S);
            continue;
        }
        if let Some(callout) = &block.callout {
            let id = ui.make_persistent_id(("reading-callout", document_id, callout.ordinal));
            let mut folded = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(id))
                .unwrap_or(callout.model.folded.unwrap_or(false));
            let title_matches = active_find
                .as_deref_mut()
                .map(|find| {
                    let title = TableCell::new(&callout.model.title).plain_text();
                    find.next_matches(&title)
                })
                .unwrap_or_default();
            let children_count = active_find.as_deref().map_or(0, |find| {
                count_matches_in_blocks(&callout.children, find.query)
            });
            let target_in_children = active_find.as_deref().is_some_and(|find| {
                (find.next_match..find.next_match + children_count).contains(&find.target)
            });
            if anchor_index == Some(index)
                || (active_find
                    .as_deref()
                    .is_some_and(|find| find.scroll_to_selected)
                    && (title_matches.iter().any(|(_, active)| *active) || target_in_children))
            {
                folded = false;
            }
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(crate::callout_ui::background(ui, callout.model.kind))
                .inner_margin(egui::Margin {
                    left: 24,
                    right: 12,
                    top: 12,
                    bottom: 12,
                })
                .corner_radius(7)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.push_id(("callout", callout.ordinal), |ui| {
                        let (header, link, header_match_rect) = crate::callout_ui::header_with_find(
                            ui,
                            &callout.model,
                            callout.ordinal,
                            folded,
                            &title_matches,
                        );
                        if let Some(rect) = header_match_rect
                            && let Some(find) = active_find.as_deref()
                        {
                            find.record_active(ui, rect);
                        }
                        if let Some(link) = link {
                            clicked = follow_destination(&link, native_links);
                        } else if header.clicked() && callout.model.folded.is_some() {
                            folded = !folded;
                        }
                        if !folded && !callout.children.is_empty() {
                            ui.add_space(10.0);
                            let content = ui.scope(|ui| {
                                show_blocks(
                                    ui,
                                    &callout.children,
                                    native_links,
                                    anchor.filter(|_| anchor_index == Some(index)),
                                    task,
                                    from,
                                    document_id,
                                    embedding.as_deref_mut(),
                                    cache,
                                    vault,
                                    active_find.as_deref_mut(),
                                )
                            });
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("callout-body:{}", callout.ordinal),
                                content.response.rect,
                            );
                            if let Some(link) = content.inner {
                                clicked = Some(link);
                            }
                        } else if let Some(find) = active_find.as_deref_mut() {
                            find.skip(children_count);
                        }
                    });
                });
            ui.ctx().data_mut(|data| data.insert_temp(id, folded));
            ui.add_space(8.0);
            continue;
        }
        if let Some(part) = &block.math {
            let formula = part.math.as_ref().unwrap();
            let math_matches = active_find
                .as_deref_mut()
                .map(|find| find.next_matches(&part.text))
                .unwrap_or_default();
            ui.add_space(12.0);
            let response = ui
                .vertical(|ui| {
                    match crate::math_ui::image(
                        ui,
                        &formula.formula,
                        true,
                        crate::theme::document_size(ui, 18.0),
                        ui.visuals().text_color(),
                    ) {
                        Ok(Some(mut rendered)) => {
                            rendered.size *=
                                (ui.available_width().max(1.0) / rendered.size.x).min(1.0);
                            let response = ui.add(
                                egui::Image::new(&rendered.uri).fit_to_exact_size(rendered.size),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("math-display:{index}"),
                                response.rect,
                            );
                            crate::editor_ui::menu_target(
                                ui,
                                response.rect,
                                crate::editor_ui::MenuArea::Native,
                            );
                            response.context_menu(|ui| {
                                crate::theme::menu_style(ui);
                                if ui.button("Copy LaTeX").clicked() {
                                    ui.ctx().copy_text(part.text.clone());
                                    ui.close();
                                }
                            });
                        }
                        Ok(None) => {
                            ui.label(egui::RichText::new(&part.text).monospace());
                        }
                        Err(error) => {
                            let response = ui
                                .label(egui::RichText::new(&part.text).monospace())
                                .on_hover_text(error);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("math-error:{index}"),
                                response.rect,
                            );
                        }
                    }
                })
                .response;
            if math_matches.iter().any(|(_, active)| *active)
                && let Some(find) = active_find.as_deref()
            {
                find.record_active(ui, response.rect);
            }
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            ui.add_space(12.0);
            continue;
        }
        if let Some(table) = &block.table {
            ui.add_space(16.0);
            if let Some(link) = show_table(
                ui,
                table,
                native_links,
                table_index,
                from,
                active_find.as_deref_mut(),
            ) {
                clicked = Some(link);
            }
            ui.add_space(16.0);
            continue;
        }
        if let Some(code) = &block.code {
            if index == 0 || blocks[index - 1].heading > 0 {
                ui.add_space(2.0);
            }
            let is_mermaid = code.language.eq_ignore_ascii_case("mermaid");
            let code_matches = if is_mermaid {
                Vec::new()
            } else {
                active_find
                    .as_deref_mut()
                    .map(|find| find.next_matches(&crate::code_ui::display_text(&code.body)))
                    .unwrap_or_default()
            };
            let mut active_rect = None;
            let response = egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if block.quote { 26 } else { 0 }
                        + if block.list_depth > 0 {
                            (20.0 + 31.5 * block.list_depth.saturating_sub(1) as f32) as i8
                        } else {
                            0
                        },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    if is_mermaid {
                        crate::diagrams::show(ui, &code.body, ordinal)
                    } else if code.language.eq_ignore_ascii_case("query")
                        && let Some(vault) = vault
                    {
                        let (response, link) = query_results(ui, vault, &code.body, ordinal);
                        if let Some(link) = link {
                            clicked = Some(link);
                        }
                        response
                    } else if (code.language.eq_ignore_ascii_case("dataview")
                        || code.language.eq_ignore_ascii_case("dataviewjs"))
                        && let Some(vault) = vault
                    {
                        let (response, link) = dataview_results(
                            ui,
                            vault,
                            &code.language,
                            &code.body,
                            ordinal,
                            native_links,
                            from,
                            active_find.as_deref_mut(),
                        );
                        if let Some(link) = link {
                            clicked = Some(link);
                        }
                        response
                    } else {
                        let (response, matched_rect) = crate::code_ui::reading_with_find(
                            ui,
                            &code.body,
                            &code.language,
                            ordinal,
                            &code_matches,
                        );
                        active_rect = matched_rect;
                        response
                    }
                })
                .inner;
            if let Some(rect) = active_rect
                && let Some(find) = active_find.as_deref()
            {
                find.record_active(ui, rect);
            }
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            if block.quote {
                ui.painter().line_segment(
                    [
                        response.rect.left_top() - egui::vec2(25.0, 0.0),
                        response.rect.left_bottom() - egui::vec2(25.0, 0.0),
                    ],
                    egui::Stroke::new(2.0, crate::theme::blockquote_border(ui).color),
                );
            }
            ui.add_space(18.0);
            continue;
        }
        if let Some(uri) = &block.image {
            let target = uri.strip_prefix("rust-missing-image:").unwrap_or(uri);
            if rustidian::assets::is_video(std::path::Path::new(
                target.split(['?', '#']).next().unwrap_or(target),
            )) {
                if let Some(link) = crate::media_ui::video(
                    ui,
                    target,
                    (!uri.starts_with("rust-missing-image:")).then_some(uri.as_str()),
                ) {
                    clicked = Some(link);
                }
                ui.add_space(crate::theme::space::L);
                continue;
            }
            if let Some(destination) = uri.strip_prefix("rust-note-embed:")
                && let Some(context) = embedding.as_deref_mut()
                && let Some((_, target)) = native_links.iter().find(|(id, _)| id == destination)
            {
                context.nested(
                    ui,
                    cache,
                    from,
                    target,
                    document_id.with(("nested-embed", index)),
                );
                ui.add_space(16.0);
                continue;
            }
            let items: Vec<RowImage> = std::iter::once(RowImage {
                uri: uri.clone(),
                alt: block.parts.iter().map(|part| part.text.as_str()).collect(),
                link: block.image_link.clone(),
            })
            .chain(block.row.iter().cloned())
            .collect();
            // A centred row is padded by its width from the previous frame; images load late.
            let row_id = document_id.with(("image-row", index));
            let measured = ui.ctx().data(|data| data.get_temp::<f32>(row_id));
            let pad = if block.center {
                measured.map_or(0.0, |width| ((ui.available_width() - width) / 2.0).max(0.0))
            } else {
                0.0
            };
            let mut extent = egui::Rangef::NOTHING;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                if pad > 0.0 {
                    ui.add_space(pad - 4.0);
                }
                for (number, item) in items.iter().enumerate() {
                    let image = show_image(ui, item);
                    extent = extent.union(image.rect.x_range());
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("reading-image:{index}:{number}"),
                        image.rect,
                    );
                    if embedding.is_some() && number == 0 {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("note-embed-image:{}:{}", from.display(), item.uri),
                            image.rect,
                        );
                    }
                    if let Some(link) = &item.link {
                        if image.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if crate::theme::link_clicked(&image) {
                            clicked = follow_destination(link, native_links);
                        }
                    }
                }
            });
            if block.center && extent.span().is_finite() {
                let width = extent.span();
                if measured.is_none_or(|previous| (previous - width).abs() > 0.5) {
                    ui.ctx().data_mut(|data| data.insert_temp(row_id, width));
                    ui.ctx().request_repaint();
                }
            }
            ui.add_space(16.0);
            continue;
        }
        if block.rule {
            ui.separator();
            ui.add_space(20.0);
            continue;
        }
        if block.heading > 0 && index > 0 {
            ui.add_space(if block.heading == 2 { 40.0 } else { 24.0 });
        }
        let mut job = egui::text::LayoutJob::default();
        let task_indent = if block.task.is_some() {
            13.5 + 40.5 * block.list_depth.saturating_sub(1) as f32
        } else {
            0.0
        };
        job.wrap.max_width = (ui.available_width()
            - if block.quote { 26.0 } else { 0.0 }
            - if block.task.is_some() {
                20.5 + task_indent
            } else {
                0.0
            })
        .max(1.0);
        let mut destinations = Vec::new();
        let mut math = Vec::new();
        let mut character = 0;
        let block_matches = active_find
            .as_deref_mut()
            .map(|find| find.next_matches(&parts_text(&block.parts)))
            .unwrap_or_default();
        for (part_index, part) in block.parts.iter().enumerate() {
            let mut format = inline_format(ui, part, block.heading, None, block.quote, None);
            if block.task.is_some_and(|(_, checked)| checked) {
                format.color = ui.visuals().weak_text_color();
                format.strikethrough = egui::Stroke::new(1.0, format.color);
            }
            let leading = if part_index == 0 && block.list_depth > 0 && block.task.is_none() {
                20.0 + 31.5 * block.list_depth.saturating_sub(1) as f32
            } else {
                0.0
            };
            if let Some(formula) = &part.math {
                if let Some(placement) = crate::math_inline::append(
                    ui,
                    &mut job,
                    &part.text,
                    &formula.formula,
                    formula.display,
                    format,
                    leading,
                ) {
                    math.push(placement);
                }
            } else if block_matches.is_empty() {
                job.append(&part.text, leading, format);
            } else {
                append_highlighted_text(
                    &mut job,
                    &part.text,
                    character,
                    leading,
                    format,
                    &block_matches,
                );
            }
            let end = character + part.text.chars().count();
            if let Some(link) = &part.link {
                destinations.push((character..end, link, part.link_ordinal));
            }
            character = end;
        }
        let heading_line_height = (block.heading > 0).then(|| {
            job.sections
                .iter()
                .filter_map(|section| section.format.line_height)
                .fold(0.0, f32::max)
        });
        let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        if let Some(height) = heading_line_height {
            crate::theme::set_line_height(&mut galley, height);
        }
        if block.center || block.right {
            center_rows(&mut galley, if block.right { 1.0 } else { 0.5 });
        }
        let mut task_checkbox = None;
        let mut draw = |ui: &mut egui::Ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if block.quote { 26 } else { 0 },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    let label = egui::Label::new(galley.clone())
                        .sense(egui::Sense::click())
                        .selectable(true);
                    if let Some((ordinal, mut checked)) = block.task {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            ui.add_space(task_indent);
                            let line_height = galley.rows.first().map_or(29.16, |row| row.height());
                            let size = crate::theme::document_size(ui, 18.0);
                            let checkbox = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(size, line_height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.add_space(((line_height - size) / 2.0).max(0.0));
                                        crate::theme::checkbox(ui, &mut checked)
                                    },
                                )
                                .inner;
                            task_checkbox = Some(checkbox.rect);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("task:{ordinal}"),
                                checkbox.rect,
                            );
                            if embedding.is_some() {
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("note-embed-task:{}:{ordinal}", from.display()),
                                    checkbox.rect,
                                );
                            }
                            if checkbox.clicked() {
                                *task = Some(ordinal);
                            }
                            ui.add(label)
                        })
                        .inner
                    } else {
                        ui.add(label)
                    }
                })
                .inner
        };
        // A real block background behind quote text, painted under the label
        // through a reserved paint slot so it stays behind the glyphs.
        let quote_background = block
            .quote
            .then(|| crate::theme::blockquote_background(ui))
            .flatten()
            .map(|color| (ui.painter().add(egui::Shape::Noop), color));
        let response = if block.center {
            ui.vertical_centered(draw).inner
        } else if block.right {
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), draw)
                .inner
        } else {
            draw(ui)
        };
        if let Some((slot, color)) = quote_background {
            let rect = egui::Rect::from_min_max(
                egui::pos2(response.rect.left() - 26.0, response.rect.top()),
                egui::pos2(ui.max_rect().right(), response.rect.bottom()),
            );
            ui.painter()
                .set(slot, egui::Shape::rect_filled(rect, 0.0, color));
        }
        if embedding.is_some() {
            crate::ui_probe::record(
                ui.ctx(),
                format!(
                    "note-embed-text:{}:{}",
                    from.display(),
                    galley.job.text.trim()
                ),
                response.rect,
            );
        }
        for placement in &math {
            let rect = crate::math_inline::paint(ui, &galley, response.rect.min, placement);
            crate::ui_probe::record(
                ui.ctx(),
                format!("math-inline:{}", placement.character),
                rect,
            );
        }
        crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
        if heard == Some(Some(index)) {
            crate::read_aloud_service::mark_heard_in(ui, &galley, response.rect.min);
        }
        if crate::ui_probe::enabled() {
            crate::ui_probe::record(
                ui.ctx(),
                format!("reading-text:{}", galley.job.text.trim()),
                response.rect,
            );
        }
        if embedding.is_none() {
            let text: String = block.parts.iter().map(|part| part.text.as_str()).collect();
            if !text.trim().is_empty() {
                // A speaker in the margin while the pointer is on the block: a paragraph reads
                // itself, a heading its section (folded parts stay silent).
                let row = galley.rows.first().map_or(18.0, |row| row.height());
                let clip = ui.clip_rect();
                let x = if let Some(checkbox) = task_checkbox {
                    if checkbox.left() - 25.0 >= clip.left() {
                        checkbox.left() - 16.0
                    } else {
                        let first_width = galley.rows.first().map_or(0.0, |row| row.size.x);
                        (response.rect.left() + first_width + 14.0).min(clip.right() - 12.0)
                    }
                } else if block.heading > 0 {
                    if response.rect.left() - 44.0 >= clip.left() {
                        response.rect.left() - 34.0
                    } else {
                        let first_width = galley.rows.first().map_or(0.0, |row| row.size.x);
                        (response.rect.left() + first_width + 14.0).min(clip.right() - 12.0)
                    }
                } else if response.rect.left() - 25.0 >= clip.left() {
                    response.rect.left() - 16.0
                } else {
                    let first_width = galley.rows.first().map_or(0.0, |row| row.size.x);
                    (response.rect.left() + first_width + 14.0).min(clip.right() - 12.0)
                };
                let rect = egui::Rect::from_center_size(
                    egui::pos2(x, response.rect.top() + row / 2.0),
                    egui::vec2(18.0, 18.0),
                );
                // A speaker never covers text: when neither the gutter nor the
                // end of the first row has room, a packed paragraph shows none.
                let first_width = galley.rows.first().map_or(0.0, |row| row.size.x);
                let text_start = task_checkbox.map_or(response.rect.left(), |checkbox| {
                    checkbox.left().min(response.rect.left())
                });
                let covers_text =
                    rect.left() < response.rect.left() + first_width && rect.right() > text_start;
                let pressing = ui.input(|input| input.pointer.primary_pressed());
                if !crate::read_aloud::text_speakers_hidden()
                    && !covers_text
                    && ui.rect_contains_pointer(
                        response.rect.union(rect).expand2(egui::vec2(6.0, 2.0)),
                    )
                    && (pressing || !ui.input(|input| input.pointer.any_down()))
                {
                    crate::ui_probe::record(ui.ctx(), format!("read-aloud-block:{index}"), rect);
                    let hint = if block.heading > 0 {
                        "Read this section aloud"
                    } else {
                        "Read this paragraph aloud"
                    };
                    if crate::read_aloud_service::speaker_button(
                        ui,
                        rect,
                        document_id.with(("read-aloud-block", index)),
                        hint,
                    ) {
                        speech.request = Some(index);
                    }
                }
                // A folded section is silent, its heading included.
                let folded = headings[index].is_some_and(|id| {
                    ui.ctx()
                        .data(|data| data.get_temp::<bool>(id))
                        .unwrap_or(false)
                });
                if !folded {
                    speech.spoken.push((index, block.heading, text));
                }
            }
        }
        if let Some(id) = headings[index] {
            let mut collapsed = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(id).unwrap_or(false));
            let rect = egui::Rect::from_center_size(
                egui::pos2(
                    response.rect.left() - 16.0,
                    response.rect.top()
                        + galley.rows.first().map_or(18.0, |row| row.height()) / 2.0,
                ),
                egui::vec2(16.0, 18.0),
            );
            let toggle = ui.interact(rect, id, egui::Sense::click());
            let title: String = block.parts.iter().map(|part| part.text.as_str()).collect();
            toggle.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("{} {title}", if collapsed { "Expand" } else { "Collapse" }),
                )
            });
            crate::ui_probe::record(ui.ctx(), format!("fold:{index}"), rect);
            if toggle.clicked() {
                collapsed = !collapsed;
                ui.ctx().data_mut(|data| data.insert_temp(id, collapsed));
                ui.ctx().request_repaint();
            }
            if collapsed || response.hovered() || toggle.hovered() || toggle.has_focus() {
                crate::theme::disclosure(ui, if collapsed { 0.0 } else { 1.0 }, &toggle);
            }
            toggle.on_hover_text(if collapsed {
                "Expand section"
            } else {
                "Collapse section"
            });
            if collapsed {
                folded_level = Some(block.heading);
            }
        }
        if block.heading > 0
            && let Some(forward) = step
        {
            let offset = response.rect.top() - ui.clip_rect().top();
            if (forward && target.is_none() && offset > 5.0) || (!forward && offset < -5.0) {
                target = Some(response.rect);
            }
        }
        if anchor_index == Some(index) {
            // Leave room above the destination even when the scroll offset is
            // rounded to a device pixel and the heading has a fractional top.
            let mut destination = response.rect;
            destination.min.y -= 8.0;
            ui.scroll_to_rect(destination, Some(egui::Align::Min));
        }
        if let Some((range, _)) = block_matches.iter().find(|(_, active)| *active)
            && let Some(find) = active_find.as_deref()
        {
            let first = galley.pos_from_cursor(egui::text::CCursor::new(range.start));
            let last = galley.pos_from_cursor(egui::text::CCursor::new(range.end));
            let rect = if (first.min.y - last.min.y).abs() < 1.0 {
                first.union(last)
            } else {
                first
            };
            find.record_active(
                ui,
                rect.translate(response.rect.min.to_vec2())
                    .expand2(egui::vec2(1.0, 0.0)),
            );
        }
        if block.quote {
            ui.painter().line_segment(
                [
                    response.rect.left_top() - egui::vec2(25.0, 0.0),
                    response.rect.left_bottom() - egui::vec2(25.0, 0.0),
                ],
                egui::Stroke::new(2.0, crate::theme::blockquote_border(ui).color),
            );
        }
        if block.heading == 2 {
            ui.add_space(8.6508);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().hline(
                rect.x_range(),
                rect.center().y,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
        if let Some(pointer) = response.hover_pos() {
            let cursor = galley.cursor_from_pos(pointer - response.rect.min).index.0;
            if let Some((range, destination, ordinal)) = destinations
                .iter()
                .find(|(range, _, _)| range.contains(&cursor))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                let first = galley.pos_from_cursor(egui::text::CCursor::new(range.start));
                let last = galley.pos_from_cursor(egui::text::CCursor::new(range.end));
                let anchor_rect = first.union(last).translate(response.rect.min.to_vec2());
                if let Some(target) = follow_destination(destination, native_links) {
                    crate::page_preview::offer(ui, from, &target, anchor_rect);
                }
                if crate::theme::link_clicked(&response) {
                    clicked = follow_destination(destination, native_links);
                }
                // Shared link and delete icons open the target or remove only
                // its markup, keeping the visible text.
                if let Some(ordinal) = ordinal {
                    let target = follow_destination(destination, native_links)
                        .unwrap_or_else(|| destination.to_string());
                    let strip_key = document_id.with("reading-link-strip");
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(strip_key, (target, anchor_rect, *ordinal));
                    });
                }
            }
        }
        ui.add_space(if block.list_depth > 0 && !block.loose_item {
            3.0
        } else {
            16.0
        });
    }
    if embedding.is_none() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(document_id.with("read-aloud"), Arc::new(speech)));
    }
    if let Some(rect) = target {
        ui.scroll_to_rect(rect, Some(egui::Align::Min));
    }
    clicked
}

/// What read aloud can say on this pass: each shown text block (index, heading level, text),
/// and the block whose margin speaker was pressed.
#[derive(Default)]
struct Speech {
    spoken: Vec<(usize, u8, String)>,
    request: Option<usize>,
}

impl Speech {
    /// Everything shown, one block per line; folded sections are not shown, so not said.
    fn all(&self) -> String {
        self.spoken
            .iter()
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The pressed block: a paragraph alone, or a heading with its section.
    fn requested(&self) -> Option<String> {
        let index = self.request?;
        let start = self.spoken.iter().position(|(at, _, _)| *at == index)?;
        let level = self.spoken[start].1;
        let end = if level == 0 {
            start + 1
        } else {
            self.spoken[start + 1..]
                .iter()
                .position(|(_, heading, _)| *heading > 0 && *heading <= level)
                .map_or(self.spoken.len(), |offset| start + 1 + offset)
        };
        Some(
            self.spoken[start..end]
                .iter()
                .map(|(_, _, text)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

fn inline_format(
    ui: &egui::Ui,
    part: &Inline,
    heading: u8,
    table_header: Option<bool>,
    quote: bool,
    header_role: Option<egui::Color32>,
) -> egui::TextFormat {
    let mut size = if heading > 0 || !part.code {
        crate::theme::prose_size(ui, heading)
    } else {
        crate::theme::document_size(
            ui,
            if table_header.is_some() {
                crate::code_ui::FONT_SIZE
            } else {
                16.0
            },
        )
    };
    if part.html.script.is_some() {
        size *= 0.75;
    }
    let want_bold = part.html.bold.unwrap_or(part.bold || heading > 0);
    let want_italic = part.html.italic.unwrap_or(part.italic);
    let family = if part.code {
        egui::FontFamily::Monospace
    } else if heading == 1 || part.html.bold == Some(true) {
        crate::theme::fonts::text("bold")
    } else if want_bold {
        crate::theme::fonts::text("semibold")
    } else if want_italic {
        crate::theme::fonts::text("italic")
    } else {
        crate::theme::fonts::text("regular")
    };
    let uses_italic_family = !part.code && heading != 1 && !want_bold && want_italic;
    // An explicit highlight background: native emoji colors first, then an
    // explicit span/mark background. A default `==mark==` takes the theme's
    // `--text-highlight-bg` when it declares one, keeping its alpha.
    let theme_mark = part
        .default_mark
        .then(|| crate::theme::highlight(ui))
        .flatten()
        .map(|color| color.to_srgba_unmultiplied());
    let highlighted = part
        .native_highlight
        .map(|color| color.rgba(ui.visuals().dark_mode))
        .or(theme_mark.or(part.highlight));
    let color = if let Some([red, green, blue, alpha]) = part.html.color {
        egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha)
    } else if part.link.is_some() {
        crate::theme::accent(ui)
    } else if heading > 0 {
        crate::theme::heading(ui, heading)
    } else if part.code && table_header.is_some() {
        ui.visuals().weak_text_color()
    } else if part.code {
        crate::theme::inline_code_text(ui)
    } else if want_bold {
        // Bold wins over italic when both are set on the same text.
        crate::theme::bold_text(ui)
    } else if want_italic {
        crate::theme::italic_text(ui)
    } else if let Some(role) = header_role {
        role
    } else if table_header.is_some()
        && let Some(role) = crate::theme::table_text(ui)
    {
        role
    } else if quote {
        crate::theme::blockquote_text(ui)
    } else {
        ui.visuals().text_color()
    };
    let color = if part.html.color.is_none() {
        highlighted.map_or(color, |highlight| {
            crate::theme::highlight_text(ui, color, highlight)
        })
    } else {
        color
    };
    egui::TextFormat {
        font_id: egui::FontId::new(size, family),
        color,
        valign: match part.html.script {
            Some(1) => egui::Align::Min,
            Some(-1) => egui::Align::Max,
            _ => egui::Align::Center,
        },
        italics: want_italic
            && (!uses_italic_family || !crate::theme::fonts::text_has_true_italic(ui.ctx())),
        extra_letter_spacing: if heading > 0 { -0.025 * size } else { 0.0 },
        line_height: Some(
            size * if table_header.is_some() {
                1.45
            } else if heading > 0 {
                1.2
            } else {
                1.62
            },
        ),
        background: if let Some([red, green, blue, alpha]) = highlighted {
            egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha)
        } else if part.code && table_header.is_none() {
            crate::theme::inline_code_background(ui)
        } else {
            egui::Color32::TRANSPARENT
        },
        // `--strikethrough-color` paints only the line, not the crossed text.
        strikethrough: if part.html.strike.unwrap_or(part.strike) {
            crate::theme::strikethrough(ui, color)
        } else {
            egui::Stroke::NONE
        },
        underline: if part
            .html
            .underline
            .unwrap_or(part.link.is_some() && table_header.is_some())
        {
            egui::Stroke::new(1.0, color)
        } else {
            egui::Stroke::NONE
        },
        ..Default::default()
    }
}

type QueryResults = (u64, Result<Vec<(std::path::PathBuf, String)>, String>);

fn query_results(
    ui: &mut egui::Ui,
    vault: &rustidian::vault::Vault,
    source: &str,
    ordinal: usize,
) -> (egui::Response, Option<String>) {
    let query = source.trim();
    let id = ui.make_persistent_id(("query-block", ordinal, query));
    let results = ui
        .ctx()
        .data_mut(|data| data.get_persisted::<QueryResults>(id))
        .filter(|(revision, _)| *revision == vault.revision())
        .unwrap_or_else(|| {
            let results = vault.query(query).map(|notes| {
                notes
                    .into_iter()
                    .map(|note| (note.path.clone(), note.title()))
                    .collect()
            });
            let results = (vault.revision(), results);
            ui.ctx()
                .data_mut(|data| data.insert_persisted(id, results.clone()));
            results
        });
    let (_, results) = results;
    let content = ui.vertical(|ui| match results {
        Err(error) => {
            let response = ui.label(
                egui::RichText::new(format!("Query error: {error}"))
                    .color(ui.visuals().error_fg_color),
            );
            crate::ui_probe::record(ui.ctx(), format!("query-error:{ordinal}"), response.rect);
            None
        }
        Ok(results) if results.is_empty() => {
            let response = ui.label(egui::RichText::new("No matching notes").weak());
            crate::ui_probe::record(ui.ctx(), format!("query-empty:{ordinal}"), response.rect);
            None
        }
        Ok(results) => {
            let mut clicked = None;
            ui.label(
                egui::RichText::new(format!("{} matching notes", results.len()))
                    .small()
                    .weak(),
            );
            ui.add_space(4.0);
            for (index, (path, title)) in results.iter().enumerate() {
                let response = ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new(title)
                                .color(crate::theme::interactive(ui))
                                .underline(),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_text(path.to_string_lossy());
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("query-result:{ordinal}:{index}"),
                    response.rect,
                );
                if response.clicked() {
                    clicked = Some(path.to_string_lossy().into_owned());
                }
            }
            clicked
        }
    });
    (content.response, content.inner)
}

type DataviewOutcome = (u64, rustidian::dataview::Outcome);

/// Dataview tables reuse the Markdown table renderer; their table ordinals sit
/// in a separate range so saved column widths never collide with a Markdown
/// table in the same note.
const DATAVIEW_TABLE_BASE: usize = 1_000_000;

#[allow(clippy::too_many_arguments)]
fn dataview_results(
    ui: &mut egui::Ui,
    vault: &rustidian::vault::Vault,
    language: &str,
    source: &str,
    ordinal: usize,
    native_links: &[(String, String)],
    from: &std::path::Path,
    active_find: Option<&mut ActiveFind<'_>>,
) -> (egui::Response, Option<String>) {
    use rustidian::dataview::Outcome;
    let today = chrono::Local::now().date_naive();
    let id = ui.make_persistent_id((
        "dataview-block",
        &vault.root,
        ordinal,
        language,
        source,
        today,
    ));
    let outcome = ui
        .ctx()
        .data_mut(|data| data.get_temp::<DataviewOutcome>(id))
        .filter(|(revision, _)| *revision == vault.revision())
        .unwrap_or_else(|| {
            let outcome = if language.eq_ignore_ascii_case("dataviewjs") {
                Outcome::Unsupported("dataviewjs is not supported".into())
            } else {
                rustidian::dataview::evaluate_on(vault, source, today)
            };
            let cached = (vault.revision(), outcome);
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, cached.clone()));
            cached
        });
    let (_, outcome) = outcome;
    match outcome {
        Outcome::Unsupported(reason) => {
            let content = ui.vertical(|ui| {
                let response = ui.label(
                    egui::RichText::new(format!("Dataview query not supported: {reason}")).weak(),
                );
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("dataview-unsupported:{ordinal}"),
                    response.rect,
                );
            });
            (content.response, None)
        }
        Outcome::Table(table) => {
            let columns = table.headers.len();
            let mut rows: Vec<Vec<Vec<Inline>>> = Vec::with_capacity(table.rows.len() + 1);
            rows.push(
                table
                    .headers
                    .iter()
                    .map(|header| {
                        vec![Inline {
                            text: header.clone(),
                            ..Default::default()
                        }]
                    })
                    .collect(),
            );
            for row in &table.rows {
                let mut cells: Vec<Vec<Inline>> = row
                    .iter()
                    .map(|cell| {
                        vec![Inline {
                            text: cell.text.clone(),
                            link: cell.link.clone(),
                            ..Default::default()
                        }]
                    })
                    .collect();
                cells.resize_with(columns, Vec::new);
                rows.push(cells);
            }
            let rendered = Table {
                alignments: vec![pulldown_cmark::Alignment::None; columns],
                has_title: false,
                rows,
            };
            let empty = table.rows.is_empty();
            let content = ui.vertical(|ui| {
                let link = show_table(
                    ui,
                    &rendered,
                    native_links,
                    DATAVIEW_TABLE_BASE + ordinal,
                    from,
                    active_find,
                );
                if empty {
                    let response = ui.label(egui::RichText::new("No matching notes").weak());
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("dataview-empty:{ordinal}"),
                        response.rect,
                    );
                }
                link
            });
            crate::ui_probe::record(
                ui.ctx(),
                format!("dataview-table:{ordinal}"),
                content.response.rect,
            );
            (content.response, content.inner)
        }
    }
}

fn follow_destination(destination: &str, native_links: &[(String, String)]) -> Option<String> {
    if let Some((_, target)) = native_links.iter().find(|(hook, _)| hook == destination) {
        Some(target.clone())
    } else {
        Some(destination.to_owned())
    }
}

const INLINE_PADDING: f32 = 3.9375;

fn table_job(
    ui: &egui::Ui,
    parts: &[Inline],
    header: bool,
    width: f32,
    matches: &[(std::ops::Range<usize>, bool)],
) -> (egui::text::LayoutJob, Vec<crate::math_inline::Placement>) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.first_row_min_height = 23.4;
    let mut math = Vec::new();
    let mut previous_code = false;
    let mut character = 0;
    let header_role = header
        .then(|| crate::theme::table_header_text(ui))
        .flatten();
    for part in parts {
        let leading = INLINE_PADDING * (usize::from(part.code) + usize::from(previous_code)) as f32;
        let format = inline_format(ui, part, 0, Some(header), false, header_role);
        if let Some(formula) = &part.math {
            if let Some(placement) = crate::math_inline::append(
                ui,
                &mut job,
                &part.text,
                &formula.formula,
                formula.display,
                format,
                leading,
            ) {
                math.push(placement);
            }
        } else if matches.is_empty() {
            job.append(&part.text, leading, format);
        } else {
            append_highlighted_text(&mut job, &part.text, character, leading, format, matches);
        }
        character += part.text.chars().count();
        previous_code = part.code;
    }
    if parts.is_empty() {
        job.append(
            "",
            0.0,
            inline_format(ui, &Inline::default(), 0, Some(header), false, header_role),
        );
    }
    (job, math)
}

fn table_line_height(galley: &egui::Galley, has_code: bool, has_math: bool) -> f32 {
    let height: f32 = if has_code { 23.625 } else { 23.4 };
    if has_math {
        galley
            .rows
            .iter()
            .fold(height, |height, row| height.max(row.height()))
    } else {
        height
    }
}

fn show_table(
    ui: &mut egui::Ui,
    table: &Table,
    native_links: &[(String, String)],
    ordinal: usize,
    from: &std::path::Path,
    mut active_find: Option<&mut ActiveFind<'_>>,
) -> Option<String> {
    use egui::text::CCursor;
    let columns = table.alignments.len();
    let header = usize::from(table.has_title);
    let mut widths = vec![0.0_f32; columns];
    let mut minimums = vec![56.0_f32; columns];
    let mut heights = Vec::new();
    let mut cells = Vec::new();
    for (row_index, row) in table.rows.iter().enumerate() {
        let mut shaped_row = Vec::new();
        let mut height = 23.4_f32;
        for (column, parts) in row.iter().enumerate() {
            let cell_matches = active_find
                .as_deref_mut()
                .map(|find| find.next_matches(&parts_text(parts)))
                .unwrap_or_default();
            let (job, math) =
                table_job(ui, parts, row_index <= header, f32::INFINITY, &cell_matches);
            let mut character = 0;
            let mut links = Vec::new();
            let mut code_ranges = Vec::new();
            let mut previous_code = false;
            for part in parts {
                let end = character + part.text.chars().count();
                if let Some(destination) = &part.link {
                    links.push((character..end, destination));
                }
                if part.code {
                    code_ranges.push(character..end);
                }
                character = end;
                previous_code = part.code;
            }
            let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let line_height = table_line_height(&galley, !code_ranges.is_empty(), !math.is_empty());
            crate::theme::set_line_height(&mut galley, line_height);
            let content_width = galley.size().x + if previous_code { INLINE_PADDING } else { 0.0 };
            if row_index >= header && row.len() == columns {
                minimums[column] =
                    minimums[column].max(crate::table_layout::minimum_word_width(&galley));
                widths[column] = widths[column].max(content_width + 17.0);
            }
            height = height.max(galley.size().y);
            shaped_row.push((
                galley,
                content_width,
                links,
                code_ranges,
                math,
                cell_matches,
            ));
        }
        heights.push(height + 9.0);
        cells.push(shaped_row);
    }
    let available = ui.available_width();
    let resized =
        crate::table_layout::widths(ui.ctx(), from, ordinal, &widths, &minimums, available);
    let changed = resized != widths;
    widths = resized;
    for (row, cells) in cells.iter_mut().enumerate() {
        if changed || cells.len() != columns || row < header {
            let row_widths = crate::table_layout::row_widths(&widths, cells.len());
            let mut height = 23.4_f32;
            for (column, (galley, content_width, _, code_ranges, math, cell_matches)) in
                cells.iter_mut().enumerate()
            {
                let (job, placements) = table_job(
                    ui,
                    &table.rows[row][column],
                    row <= header,
                    (row_widths[column] - 17.0).max(1.0),
                    cell_matches,
                );
                *math = placements;
                *galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let line_height =
                    table_line_height(galley, !code_ranges.is_empty(), !math.is_empty());
                crate::theme::set_line_height(galley, line_height);
                if row < header {
                    center_rows(galley, 0.5);
                }
                *content_width = galley.size().x;
                height = height.max(galley.size().y);
            }
            heights[row] = height + 9.0;
        }
    }
    let border = crate::theme::table_border(ui);
    let mut follow = None;
    let mut active_match_rect = None;
    egui::ScrollArea::horizontal()
        .id_salt(("reading-table", ordinal))
        .auto_shrink([true, true])
        .show(ui, |ui| {
            let size = egui::vec2(
                widths.iter().sum::<f32>() + 1.0,
                heights.iter().sum::<f32>() + 1.0,
            );
            let (outer, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            crate::ui_probe::record(
                ui.ctx(),
                format!("table:{ordinal}"),
                outer.intersect(ui.clip_rect()),
            );
            let start = outer.min + egui::vec2(0.5, 0.5);
            let mut y = start.y;
            let mut grid_rect = outer;
            let mut reduced_rows = Vec::new();
            let mixed = cells.iter().any(|row| row.len() != columns);
            for (index, row) in cells.iter().enumerate() {
                let title = index < header;
                let row_index = index.saturating_sub(header);
                let row_widths = crate::table_layout::row_widths(&widths, row.len());
                let bottom = y + heights[index];
                // Custom theme surfaces: header fill, alternating body rows and
                // the hovered body row. CSS alpha composites over the page.
                let row_rect = egui::Rect::from_min_max(
                    egui::pos2(start.x, y),
                    egui::pos2(start.x + row_widths.iter().sum::<f32>(), bottom),
                );
                let mut fill = if index <= header {
                    crate::theme::table_header_background(ui)
                } else if (index - header) % 2 == 0 {
                    crate::theme::table_row_alt(ui)
                } else {
                    None
                };
                if ui.rect_contains_pointer(row_rect) {
                    if index == header
                        && let Some(hover) = crate::theme::table_header_hover(ui)
                    {
                        fill = Some(hover);
                    } else if index > header
                        && let Some(hover) = crate::theme::table_row_hover(ui)
                    {
                        fill = Some(hover);
                    }
                }
                if let Some(fill) = fill
                    && row_rect.intersects(ui.clip_rect())
                {
                    ui.painter().rect_filled(row_rect, 0, fill);
                }
                if title {
                    grid_rect.min.y += heights[index];
                } else if row.len() != columns {
                    reduced_rows.push(egui::Rangef::new(y, bottom));
                }
                let mut x = start.x;
                for (column, (galley, width, links, codes, math, cell_matches)) in
                    row.iter().enumerate()
                {
                    let Some(&cell_width) = row_widths.get(column) else {
                        continue;
                    };
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(x, y),
                        egui::vec2(cell_width, heights[index]),
                    );
                    if mixed && column > 0 {
                        ui.painter()
                            .line_segment([cell.left_top(), cell.left_bottom()], border);
                    }
                    let alignment = if title {
                        pulldown_cmark::Alignment::Center
                    } else {
                        table.alignments[column]
                    };
                    let text_x = match alignment {
                        pulldown_cmark::Alignment::Center => cell.center().x - width / 2.0,
                        pulldown_cmark::Alignment::Right => cell.right() - 8.5 - width,
                        _ => cell.left() + 8.5,
                    };
                    let position = egui::pos2(text_x, cell.top() + 4.5);
                    if let Some((range, _)) = cell_matches.iter().find(|(_, active)| *active) {
                        let first = galley.pos_from_cursor(CCursor::new(range.start));
                        let last = galley.pos_from_cursor(CCursor::new(range.end));
                        let rect = if (first.min.y - last.min.y).abs() < 1.0 {
                            first.union(last)
                        } else {
                            first
                        }
                        .translate(position.to_vec2())
                        .expand2(egui::vec2(1.0, 0.0));
                        active_match_rect = Some(rect);
                        if active_find
                            .as_deref()
                            .is_some_and(|find| find.scroll_to_selected)
                        {
                            ui.scroll_to_rect(rect, Some(egui::Align::Center));
                        }
                    }
                    if !cell.intersects(ui.clip_rect()) {
                        x += cell_width;
                        continue;
                    }
                    crate::ui_probe::record(
                        ui.ctx(),
                        if title {
                            format!("table-title:{ordinal}")
                        } else {
                            format!("table-cell:{ordinal}:{row_index}:{column}")
                        },
                        cell.intersect(ui.clip_rect()),
                    );
                    for range in codes {
                        let first = galley.pos_from_cursor(CCursor::new(range.start));
                        let last = galley.pos_from_cursor(CCursor::new(range.end));
                        let rect = egui::Rect::from_min_max(
                            position + egui::vec2(first.left() - INLINE_PADDING, 0.0),
                            position + egui::vec2(last.left() + INLINE_PADDING, 23.625),
                        );
                        ui.painter()
                            .rect_filled(rect, 3, ui.visuals().code_bg_color);
                    }
                    let text_rect = egui::Rect::from_min_size(position, galley.size());
                    ui.put(text_rect, egui::Label::new(galley.clone()).selectable(true));
                    for placement in math {
                        let rect = crate::math_inline::paint(ui, galley, position, placement);
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!(
                                "math-table:{ordinal}:{row_index}:{column}:{}",
                                placement.character
                            ),
                            rect.intersect(ui.clip_rect()),
                        );
                    }
                    crate::ui_probe::record(
                        ui.ctx(),
                        if title {
                            format!("table-title-text:{ordinal}")
                        } else {
                            format!("table-text:{ordinal}:{row_index}:{column}")
                        },
                        text_rect.intersect(ui.clip_rect()),
                    );
                    for (link_index, (range, destination)) in links.iter().enumerate() {
                        let first = galley.pos_from_cursor(CCursor::new(range.start));
                        let last = galley.pos_from_cursor(CCursor::new(range.end));
                        let rect = egui::Rect::from_min_max(
                            position + first.min.to_vec2(),
                            position + last.max.to_vec2(),
                        );
                        let response = ui
                            .interact(
                                rect.intersect(ui.clip_rect()),
                                ui.make_persistent_id((
                                    "table-link",
                                    ordinal,
                                    row_index,
                                    column,
                                    link_index,
                                )),
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("table-link:{ordinal}:{row_index}:{column}:{link_index}"),
                            rect,
                        );
                        if crate::theme::link_clicked(&response) {
                            follow = follow_destination(destination, native_links);
                        }
                        if response.hovered()
                            && let Some(target) = follow_destination(destination, native_links)
                        {
                            crate::page_preview::offer(ui, from, &target, rect);
                        }
                    }
                    x += cell_width;
                }
                y = bottom;
            }
            let stroke = border;
            let mut x = start.x;
            for (column, width) in widths.iter().chain(std::iter::once(&0.0)).enumerate() {
                if !mixed || column == 0 || column == columns {
                    ui.painter()
                        .line_segment([egui::pos2(x, start.y), egui::pos2(x, y)], stroke);
                }
                x += width;
            }
            let mut y = start.y;
            for height in heights.iter().chain(std::iter::once(&0.0)) {
                ui.painter()
                    .line_segment([egui::pos2(start.x, y), egui::pos2(x, y)], stroke);
                y += height;
            }
            let in_hover_card = ui.ctx().data(|data| {
                data.get_temp::<bool>(egui::Id::unique("inside-page-preview"))
                    .unwrap_or(false)
            });
            if !in_hover_card {
                crate::table_layout::handles(
                    ui,
                    from,
                    ordinal,
                    grid_rect,
                    &widths,
                    available,
                    &reduced_rows,
                );
            }
        });
    if let Some(rect) = active_match_rect
        && let Some(find) = active_find.as_deref()
    {
        find.record_active(ui, rect);
    }
    follow
}

#[cfg(test)]
#[path = "preview_callout_tests.rs"]
mod callout_tests;

#[cfg(test)]
#[path = "preview_iframe_tests.rs"]
mod iframe_tests;

#[cfg(test)]
#[path = "preview_dataview_tests.rs"]
mod dataview_tests;

#[cfg(test)]
mod tests {
    use super::{
        Parsed, TableCell, append_highlighted_text, count_matches_in_blocks, find_match_bg, prepare,
    };
    use eframe::egui;

    #[test]
    fn reading_links_resolve_to_the_first_matching_heading_in_document_order() {
        let parsed = Parsed::new(concat!(
            "**Authors** [Boris Cherny](#boris-cherny) · [Thariq Shihipar](#thariq-shihipar)\n\n",
            "Boris Cherny\n\n### Boris **Cherny**\n\n### Thariq Shihipar\n\n",
            "## راهنمای مطالعه\n\n### Boris Cherny\n\nA paragraph. ^block-one\n",
        ));
        assert!(!parsed.fallback);
        let target = |fragment: &str| {
            parsed
                .blocks
                .iter()
                .position(|block| super::matches_anchor(block, fragment))
        };
        let links: Vec<_> = parsed.blocks[0]
            .parts
            .iter()
            .filter_map(|part| part.link.as_deref())
            .map(|link| target(link.strip_prefix('#').unwrap()))
            .collect();
        assert_eq!(links, [Some(2), Some(3)]);
        assert_eq!(target(" BoRiS ChErNy "), Some(2));
        assert_eq!(target("راهنمای-مطالعه"), Some(4));
        assert_eq!(target("^block-one"), Some(6));
        assert_eq!(target("missing-heading"), None);
    }

    #[test]
    fn reading_soft_breaks_render_as_line_breaks() {
        for source in ["Alpha\nBeta", "> Alpha\n> Beta"] {
            let parsed = Parsed::new(source);
            assert!(!parsed.fallback, "{source} must use the native renderer");
            let rendered: String = parsed
                .blocks
                .iter()
                .flat_map(|block| block.parts.iter())
                .map(|part| part.text.as_str())
                .collect();
            assert_eq!(rendered, "Alpha\nBeta", "{source}");
        }
    }

    #[test]
    fn markdown_layout_html_breaks_render_in_paragraphs_quotes_and_table_cells() {
        for tag in ["<br>", "<br/>", "<br />", "</br>", "<BR>"] {
            for source in [
                format!("Before{tag}After"),
                format!("> Before{tag}After"),
                format!("| Cell |\n| --- |\n| Before{tag}After |\n"),
            ] {
                let parsed = Parsed::new(&source);
                assert!(!parsed.fallback, "{source} must use the native renderer");
                let rendered: String = parsed
                    .blocks
                    .iter()
                    .flat_map(|block| {
                        if let Some(table) = &block.table {
                            table
                                .rows
                                .iter()
                                .flat_map(|row| row.iter().flat_map(|cell| cell.iter()))
                                .map(|part| part.text.as_str())
                                .collect::<Vec<_>>()
                        } else {
                            block.parts.iter().map(|part| part.text.as_str()).collect()
                        }
                    })
                    .collect();
                assert!(rendered.contains("Before\nAfter"), "{source}: {rendered}");
                assert!(!rendered.contains(tag));
            }
        }
    }

    #[test]
    fn preview_transforms_do_not_rewrite_math_as_links_highlights_or_images() {
        let raw_math = "$[[x]] ==y== ![z](missing.png)$";
        let source = format!("[[Home]] {raw_math} ==outside==\n\n![Outside](outside.png)");
        let (prepared, links) = prepare(&source);
        assert_eq!(links, [("rust-note-0".into(), "Home".into())]);
        let prepared = super::prepare_images(&prepared, |_| Some("file:///resolved.png".into()));
        assert!(prepared.contains(raw_math));
        assert!(prepared.contains("![Outside](<file:///resolved.png>)"));
        let parsed = Parsed::new(&prepared);
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        let math = parts.iter().find(|part| part.math.is_some()).unwrap();
        assert_eq!(math.text, raw_math);
        assert_eq!(
            math.math.as_ref().unwrap().formula,
            "[[x]] ==y== ![z](missing.png)"
        );
        assert!(
            parts
                .iter()
                .any(|part| part.text == "outside" && part.highlight.is_some())
        );
    }

    #[test]
    fn reading_math_keeps_surrounding_prose_nested_blocks_and_literal_prices() {
        let source = "Before $x$ after\n\n$$\\frac{a}{b}$$\n\n> [!note]\n> Inline $y$\n>\n> $$z^2$$\n>\n> | Formula |\n> | --- |\n> | $w$ |\n\nAfter $5 and$10.";
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        assert_eq!(
            parsed.blocks[0]
                .parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "Before $x$ after"
        );
        assert_eq!(
            parsed.blocks[0]
                .parts
                .iter()
                .filter_map(|part| part.math.as_ref())
                .map(|math| math.formula.as_str())
                .collect::<Vec<_>>(),
            ["x"]
        );
        let display = parsed.blocks[1].math.as_ref().unwrap();
        assert_eq!(display.text, "$$\\frac{a}{b}$$");
        assert_eq!(display.math.as_ref().unwrap().formula, "\\frac{a}{b}");
        let callout = parsed
            .blocks
            .iter()
            .find_map(|block| block.callout.as_ref())
            .unwrap();
        assert!(callout.children.iter().any(|block| {
            block
                .math
                .as_ref()
                .is_some_and(|part| part.math.as_ref().is_some_and(|math| math.formula == "z^2"))
        }));
        let table = callout
            .children
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        assert_eq!(table.rows[1][0][0].text, "$w$");
        assert_eq!(table.rows[1][0][0].math.as_ref().unwrap().formula, "w");
        let last = parsed.blocks.last().unwrap();
        assert_eq!(
            last.parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "After $5 and$10."
        );
        assert!(last.parts.iter().all(|part| part.math.is_none()));
    }

    #[test]
    fn an_empty_native_mark_is_invisible_and_keeps_the_next_color() {
        let parsed = Parsed::new("Before ==🔵== ==🟣EXISTING== after");
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        let visible: String = parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(visible, "Before  EXISTING after");
        assert!(parts.iter().any(|part| part.text == "EXISTING"
            && part.native_highlight == Some(rustidian::highlight::NativeColor::Purple)));
    }

    #[test]
    fn reader_resolves_native_color_markers_adjacent_spans_and_literal_code() {
        use rustidian::highlight::NativeColor;
        let source = "==🔵TA====🟣RGE====🔵T== and ==🟡[TARGET](Other.md)== plus `==🔴literal==`";
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        for (text, color) in [
            ("TA", NativeColor::Blue),
            ("RGE", NativeColor::Purple),
            ("T", NativeColor::Blue),
            ("TARGET", NativeColor::Yellow),
        ] {
            assert!(
                parts
                    .iter()
                    .any(|part| part.text == text && part.native_highlight == Some(color)),
                "{text}"
            );
        }
        assert!(parts.iter().any(|part| part.code
            && part.text == "==🔴literal=="
            && part.native_highlight.is_none()));
        assert!(
            parts
                .iter()
                .any(|part| part.text == "TARGET" && part.link.as_deref() == Some("Other.md"))
        );
    }

    #[test]
    fn reader_preserves_code_body_bytes_empty_blocks_and_literal_examples() {
        let source = "Before\r\n\r\n~~~rust\r\nfn main() {\r\n    let s = \"[[No link]] π\";\r\n}\r\n~~~\r\n\r\n~~~text\r\n~~~\r\n\r\nAfter";
        let parsed = Parsed::new(source);
        let code: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|block| block.code.as_ref())
            .collect();
        assert_eq!(code.len(), 2);
        assert_eq!(code[0].language, "rust");
        assert_eq!(
            code[0].body,
            "fn main() {\r\n    let s = \"[[No link]] π\";\r\n}\r\n"
        );
        assert_eq!(code[1].body, "");
        assert_eq!(parsed.blocks.first().unwrap().parts[0].text, "Before");
        assert_eq!(parsed.blocks.last().unwrap().parts[0].text, "After");
        let nested = Parsed::new(
            "> ~~~rust\n> fn quoted() {}\n> ~~~\n\n- Item\n\n  ~~~text\n  [[Literal]]\n  ~~~\n",
        );
        let code: Vec<_> = nested
            .blocks
            .iter()
            .filter_map(|block| block.code.as_ref())
            .collect();
        assert_eq!(
            code.iter()
                .map(|code| code.body.as_str())
                .collect::<Vec<_>>(),
            ["fn quoted() {}\n", "[[Literal]]\n"]
        );
        assert!(nested.blocks[0].quote);
        assert_eq!(nested.blocks.last().unwrap().list_depth, 1);
    }

    #[test]
    fn reader_tracks_nested_list_indentation_and_task_content() {
        let parsed = Parsed::new("- Root\n  - Nested\n- [ ] Task\n\nOutside");
        assert!(!parsed.fallback);
        assert_eq!(
            parsed
                .blocks
                .iter()
                .map(|block| block.list_depth)
                .collect::<Vec<_>>(),
            [1, 2, 1, 0]
        );
        assert_eq!(
            parsed.blocks[2]
                .parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "Task"
        );
        assert!(parsed.blocks[3].task.is_none());
    }

    #[test]
    fn a_github_readme_header_renders_natively_centred_with_one_row_of_badges() {
        let source = "<div align=\"center\">\n\n<img src=\"logo.png\" alt=\"Skills\" width=\"650\">\n\n<br>\n\n**Do not re-explain.**\n\n[![Skills](https://img.shields.io/badge/skills-19-orange)](#available-skills)\n[![Install](https://img.shields.io/badge/install-npx-green)](#quick-start)\n\n</div>\n\nAfter the header.\n";
        let parsed = Parsed::new(source);
        assert!(
            !parsed.fallback,
            "README layout HTML must not fall back to raw text"
        );
        let text = |block: &super::Block| -> String {
            block.parts.iter().map(|part| part.text.as_str()).collect()
        };
        let logo = parsed
            .blocks
            .iter()
            .find(|block| block.image.as_deref() == Some("logo.png"))
            .unwrap();
        assert!(logo.center && text(logo) == "Skills|650");
        let bold = parsed
            .blocks
            .iter()
            .find(|block| text(block) == "Do not re-explain.")
            .unwrap();
        assert!(bold.center && bold.parts[0].bold);
        let badges = parsed
            .blocks
            .iter()
            .find(|block| {
                block
                    .image
                    .as_deref()
                    .is_some_and(|uri| uri.contains("skills-19"))
            })
            .unwrap();
        assert!(badges.center);
        assert_eq!(badges.image_link.as_deref(), Some("#available-skills"));
        assert_eq!(
            badges.row.len(),
            1,
            "the second badge joins the first one's row"
        );
        assert_eq!(badges.row[0].link.as_deref(), Some("#quick-start"));
        assert!(
            !parsed.blocks.iter().any(|block| text(block).contains('<')),
            "no tag is shown as text"
        );
        let after = parsed.blocks.last().unwrap();
        assert!(
            text(after) == "After the header." && !after.center,
            "centring ends at </div>"
        );
    }

    #[test]
    fn a_centred_html_paragraph_keeps_its_links_and_emphasis() {
        let parsed = Parsed::new(
            "<p align=\"center\"><b>The harness.</b></p>\n\n<p align=\"center\"><a href=\"https://example.com/r\">Releases</a> &middot; <a href=\"docs/GUIDE.md\">Guide</a></p>\n\nPlain <b>bold</b> text.\n\n<table><tr><td>x</td></tr></table>\n",
        );
        assert!(
            !parsed.fallback,
            "HTML tables must stay on the native renderer with the surrounding styles"
        );
        let parsed = Parsed::new(
            "<p align=\"center\"><b>The harness.</b></p>\n\n<p align=\"center\"><a href=\"https://example.com/r\">Releases</a> &middot; <a href=\"docs/GUIDE.md\">Guide</a></p>\n\nPlain <b>bold</b> text.\n",
        );
        assert!(!parsed.fallback);
        assert!(parsed.blocks[0].center && parsed.blocks[0].parts[0].bold);
        let links = &parsed.blocks[1];
        assert!(links.center);
        let text: String = links.parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(text, "Releases · Guide");
        assert_eq!(
            links.parts[0].link.as_deref(),
            Some("https://example.com/r")
        );
        assert_eq!(
            links.parts.last().unwrap().link.as_deref(),
            Some("docs/GUIDE.md")
        );
        let plain = &parsed.blocks[2];
        assert!(!plain.center);
        assert!(
            plain
                .parts
                .iter()
                .any(|part| part.text == "bold" && part.bold)
        );
    }

    #[test]
    fn native_images_preserve_caption_and_neighboring_text() {
        let parsed = Parsed::new("Before\n\n![Caption|180](Assets/image.png)\n\nAfter");
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks[1].image.as_deref(), Some("Assets/image.png"));
        assert_eq!(parsed.blocks[1].parts[0].text, "Caption|180");
        assert_eq!(parsed.blocks[2].parts[0].text, "After");
    }

    #[test]
    fn reader_applies_weight_and_link_styles_without_leaking_to_the_rest() {
        let parsed = Parsed::new(
            "## Heading\n\n**Bold** plain [link](https://example.com) `code`.\n\n> Quoted\n",
        );
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks[0].heading, 2);
        let body = &parsed.blocks[1].parts;
        assert!(body[0].bold);
        assert!(!body[1].bold);
        assert!(
            body.iter()
                .any(|part| part.link.as_deref() == Some("https://example.com"))
        );
        assert!(body.iter().any(|part| part.code && part.text == "code"));
        assert!(parsed.blocks[2].quote);
    }

    #[test]
    fn reader_uses_native_blocks_for_html_and_markdown() {
        let parsed = Parsed::new("<table><tr><td>HTML</td></tr></table>\n");
        assert!(!parsed.fallback);
        assert_eq!(super::plain_text(&parsed.blocks), "HTML");
        assert!(!Parsed::new("| A | B |\n|---|---|\n| 1 | 2 |\n").fallback);
        assert!(!Parsed::new("![Image](image.png)").fallback);
        assert!(!Parsed::new("```\n**literal**\n```\n").fallback);
    }

    #[test]
    fn github_readme_tables_videos_and_pictures_do_not_turn_the_note_into_literal_html() {
        let source = include_str!("../tests/fixtures/github-readme.md");
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        let fragments: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|block| block.html.as_deref())
            .collect();
        assert_eq!(
            fragments
                .iter()
                .filter(|source| source.starts_with("<table"))
                .count(),
            3
        );
        assert_eq!(
            fragments
                .iter()
                .filter(|source| source.starts_with("<video"))
                .count(),
            2
        );
        assert_eq!(
            fragments
                .iter()
                .filter(|source| source.starts_with("<picture"))
                .count(),
            1
        );
        assert!(super::plain_text(&parsed.blocks).contains("Native throughout"));
        let inline = Parsed::new(
            "Before <custom-box><b>bold</b> <i>italic</i> H<sub>2</sub> x<sup>2</sup></custom-box> after.",
        );
        assert_eq!(
            super::plain_text(&inline.blocks),
            "Before bold italic H2 x2 after."
        );
        let parts = &inline.blocks[0].parts;
        assert!(
            parts
                .iter()
                .any(|part| part.text == "2" && part.html.script == Some(-1))
        );
        assert!(
            parts
                .iter()
                .any(|part| part.text == "2" && part.html.script == Some(1))
        );
    }

    #[test]
    fn compound_inline_styles_keep_the_whole_document_on_the_native_renderer() {
        let parsed = Parsed::new(include_str!("../tests/fixtures/inline-styles.md"));
        assert!(!parsed.fallback);
        let table = parsed
            .blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        let header = &table.rows[0][1];
        assert_eq!(
            header
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "DW"
        );
        assert!(header.iter().all(
            |part| part.html.color == Some([43, 122, 75, 255]) && part.html.bold == Some(true)
        ));
        assert!(
            table.rows[1][1]
                .iter()
                .any(|part| part.text == "11h" && part.highlight.is_some())
        );
        assert!(
            table.rows[1][2]
                .iter()
                .any(|part| part.text == "8h" && part.highlight == Some([46, 204, 113, 102]))
        );
        let callout = parsed
            .blocks
            .iter()
            .find_map(|block| block.callout.as_ref())
            .unwrap();
        assert!(
            callout
                .children
                .iter()
                .flat_map(|block| &block.parts)
                .any(|part| part.text == "DW" && part.html.color == Some([43, 122, 75, 255]))
        );
        let nested = callout
            .children
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        assert!(
            nested.rows[1][1]
                .iter()
                .any(|part| part.text == "49h" && part.highlight == Some([46, 204, 113, 102]))
        );
        assert!(
            parsed
                .blocks
                .iter()
                .flat_map(|block| &block.parts)
                .any(|part| part.code && part.text.contains("<mark style="))
        );
    }

    #[test]
    fn actual_cell_layout_paints_shared_styles_and_restores_following_text() {
        let cell = TableCell::new(
            "<span style='color:#2b7a4b;font-weight:700'><mark style='background-color:rgba(46,204,113,.4);padding:0.1em 0.2em'>DW</mark></span> plain ==11h==",
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = cell.layout(ui, false, 900.0);
            assert_eq!(galley.job.text, "DW plain 11h");
            let styled = &galley.job.sections[0].format;
            assert_eq!(styled.color, egui::Color32::from_rgb(43, 122, 75));
            assert_eq!(
                styled.background,
                egui::Color32::from_rgba_unmultiplied(46, 204, 113, 102)
            );
            assert_eq!(styled.font_id.family, crate::theme::fonts::text("bold"));
            let plain = galley
                .job
                .sections
                .iter()
                .find(|section| {
                    galley.job.text[section.byte_range.start.0..section.byte_range.end.0]
                        .contains("plain")
                })
                .unwrap();
            assert_eq!(plain.format.color, ui.visuals().text_color());
            assert_eq!(plain.format.background, egui::Color32::TRANSPARENT);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn reading_table_title_and_custom_rows_copy_and_search_only_visible_cells() {
        let parsed = Parsed::new(concat!(
            "Earlier paragraph.\n\n**Plan \\| A** <!--rustidian:table-title-->\n\n",
            "| First | Next | End |\n| --- | --- | --- |\n",
            "| <!--rustidian:cells=1-->Whole | | |\n",
            "| <!--rustidian:cells=2-->**Left** | Right | |\n",
            "| A | B | C |\n",
        ));
        assert_eq!(parsed.blocks.len(), 2);
        let table = parsed.blocks[1].table.as_ref().unwrap();
        assert!(table.has_title && table.rows[0][0][0].bold);
        assert!(table.rows[3][0][0].bold);
        assert_eq!(
            super::plain_text(&parsed.blocks),
            "Earlier paragraph.\nPlan | A\nFirst\tNext\tEnd\nWhole\nLeft\tRight\nA\tB\tC"
        );
        assert_eq!(count_matches_in_blocks(&parsed.blocks, "Plan"), 1);
        assert_eq!(count_matches_in_blocks(&parsed.blocks, "rustidian"), 0);
    }

    #[test]
    fn reading_table_preserves_unattached_titles_and_nonempty_trailing_fields() {
        let parsed = Parsed::new(concat!(
            "**Earlier** <!--rustidian:table-title-->\n\nUnrelated.\n\n",
            "| A | B |\n| --- | --- |\n",
            "| <!--rustidian:cells=1-->Keep | Both |\n",
        ));
        assert_eq!(super::plain_text(&parsed.blocks[..1]).trim(), "Earlier");
        assert_eq!(
            super::plain_text(&parsed.blocks[1..]),
            "Unrelated.\nA\tB\nKeep\tBoth"
        );
    }

    #[test]
    fn reading_quoted_title_stays_with_its_table() {
        let parsed = Parsed::new(concat!(
            "> **Group** <!--rustidian:table-title-->\n>\n",
            "> | A | B |\n> | --- | --- |\n",
            "> | <!--rustidian:cells=1-->One | |\n",
        ));
        assert_eq!(super::plain_text(&parsed.blocks), "Group\nA\tB\nOne");
        assert!(parsed.blocks[0].table.as_ref().unwrap().has_title);
    }

    #[test]
    fn native_tables_preserve_alignments_styles_links_empty_cells_and_neighboring_code() {
        let (source, links) = prepare(include_str!("../tests/fixtures/table.md"));
        let parsed = Parsed::new(&source);
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks.len(), 4);
        let table = parsed.blocks[1].table.as_ref().unwrap();
        assert_eq!(
            table.alignments,
            [
                pulldown_cmark::Alignment::Left,
                pulldown_cmark::Alignment::Center,
                pulldown_cmark::Alignment::Right
            ]
        );
        assert_eq!(table.rows.len(), 4);
        assert!(table.rows.iter().all(|row| row.len() == 3));
        assert_eq!(table.rows[0][0][0].text, "Item");
        assert!(table.rows[1][0][0].bold);
        assert!(table.rows[1][1][0].italic);
        assert_eq!(table.rows[2][0][0].text, "Home note");
        assert_eq!(table.rows[2][0][0].link.as_deref(), Some("rust-note-0"));
        assert!(table.rows[2][1][0].code);
        assert_eq!(table.rows[2][2][0].text, "π");
        assert!(table.rows[3][1].is_empty());
        assert_eq!(links[0].1, "Home|Home note");
        assert_eq!(parsed.blocks[2].heading, 2);
        assert_eq!(
            parsed.blocks[3].code.as_ref().unwrap().body,
            "fn main() {\n    let answer: u32 = 42;\n}\n"
        );
        assert!(Parsed::new("| Image |\n| --- |\n| ![Caption](image.png) |\n").fallback);
    }

    #[test]
    fn translates_wiki_links_but_preserves_code_and_unclosed_links() {
        let (text, links) = prepare("[[Folder/Note|Read this]]\n```\n[[Code]]\n```\n[[Unclosed");
        assert!(text.starts_with("[Read this](rust-note-0)"));
        assert!(text.contains("[[Code]]"));
        assert!(text.ends_with("[[Unclosed"));
        assert_eq!(
            links,
            vec![("rust-note-0".into(), "Folder/Note|Read this".into())]
        );
    }

    #[test]
    fn retains_inline_code_examples_verbatim() {
        let (text, links) = prepare("Write `[[Home]]`, then open [[Home]].");
        assert_eq!(text, "Write `[[Home]]`, then open [Home](rust-note-0).");
        assert_eq!(links.len(), 1);
    }

    #[test]
    fn reading_find_counts_matches_across_blocks_and_highlights_active_match() {
        let parsed = Parsed::new(
            "# Heading needle\n\nPlain **needle** text.\n\n> [!note] Callout needle\n> Body needle\n\n| Col |\n| --- |\n| needle |\n\n```rust\nlet needle = 1;\n```\n",
        );
        assert!(!parsed.fallback);
        assert_eq!(count_matches_in_blocks(&parsed.blocks, "needle"), 6);

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut job = egui::text::LayoutJob::default();
            let base = egui::TextFormat::simple(
                egui::FontId::proportional(16.0),
                ui.visuals().text_color(),
            );
            let matches = vec![(6..12, false), (17..23, true)];
            append_highlighted_text(
                &mut job,
                "first needle and needle end",
                0,
                0.0,
                base,
                &matches,
            );
            assert_eq!(job.text, "first needle and needle end");
            let backgrounds: Vec<_> = job
                .sections
                .iter()
                .map(|section| {
                    (
                        &job.text[section.byte_range.start.0..section.byte_range.end.0],
                        section.format.background,
                    )
                })
                .collect();
            assert_eq!(
                backgrounds,
                vec![
                    ("first ", egui::Color32::TRANSPARENT),
                    ("needle", find_match_bg(false)),
                    (" and ", egui::Color32::TRANSPARENT),
                    ("needle", find_match_bg(true)),
                    (" end", egui::Color32::TRANSPARENT),
                ]
            );
        })
        .drop_without_applying_deltas();
    }
}
