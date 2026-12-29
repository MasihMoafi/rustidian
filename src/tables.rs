//! Markdown table edits retain source outside the requested cell or table.
use pulldown_cmark::Alignment;
use std::ops::Range;

pub const TITLE_MARKER: &str = "<!--rustidian:table-title-->";
const ROW_MARKER_START: &str = "<!--rustidian:cells=";
const TITLE_ESCAPES: &str = "\\*_`[]|<>&~$=";

/// Strip only Markdown containers, never ordinary text preceding a title.
fn container(line: &str) -> &str {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        if let Some(tail) = rest.strip_prefix('>') {
            rest = tail;
            continue;
        }
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let tail = if digits.len() == rest.len() {
            rest.strip_prefix(['-', '+', '*'])
        } else {
            digits.strip_prefix(['.', ')'])
        };
        if let Some(tail) = tail.filter(|s| s.starts_with([' ', '\t'])) {
            rest = tail;
        } else {
            return &line[..line.len() - rest.len()];
        }
    }
}

pub fn parse_title(line: &str) -> Option<String> {
    let marked = line
        .trim_end()
        .strip_suffix(TITLE_MARKER)?
        .strip_suffix("** ")?;
    let text = marked[container(marked).len()..].strip_prefix("**")?;
    if text.trim().is_empty() || text.contains(['\n', '\r']) {
        return None;
    }
    let mut title = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek().is_some_and(|c| TITLE_ESCAPES.contains(*c)) {
            title.push(chars.next()?);
        } else {
            title.push(ch);
        }
    }
    Some(title)
}

fn previous_line(source: &str, start: usize) -> Option<(usize, &str)> {
    let before = source.get(..start)?.strip_suffix('\n')?;
    let offset = before.rfind('\n').map_or(0, |n| n + 1);
    Some((offset, before[offset..].trim_end_matches('\r')))
}

/// Accept a single blank continuation line so other Markdown readers can
/// start a fresh table block after the bold paragraph.
pub fn title_before(source: &str, header: usize) -> Option<(usize, String)> {
    let start = source.get(..header)?.rfind('\n').map_or(0, |n| n + 1);
    let (mut offset, mut line) = previous_line(source, start)?;
    let header_prefix = container(&source[start..]);
    if line.trim_end() == header_prefix.trim_end() {
        (offset, line) = previous_line(source, offset)?;
    }
    let title = parse_title(line)?;
    let prefix = container(line);
    let continuation: String = prefix
        .chars()
        .map(|c| if c == '>' || c == '\t' { c } else { ' ' })
        .collect();
    (prefix == header_prefix || continuation == header_prefix).then_some((offset, title))
}

pub fn row_marker(columns: usize) -> String {
    format!("{ROW_MARKER_START}{columns}-->")
}

pub fn parse_row_columns(line: &str, columns: usize) -> usize {
    if !line.contains(ROW_MARKER_START) {
        return columns;
    }
    Row::parse(line, container(line).len())
        .and_then(|row| row.layout(line, columns))
        .map_or(columns, |(width, _)| width)
}

#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Range<usize>>,
    fields: Vec<Range<usize>>,
    line: Range<usize>,
    prefix: String,
    ending: String,
    width: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub title: Option<String>,
    pub range: Range<usize>,
    pub alignments: Vec<Alignment>,
    pub rows: Vec<Row>,
    snapshot: String,
    separator: Row,
}

/// Retain typed padding until the field closes; Markdown trims it when reparsed.
#[derive(Clone, Debug)]
pub struct CellDraft {
    pub text: String,
    row: usize,
    column: usize,
    range: Range<usize>,
    encoded: String,
    field: Range<usize>,
    field_text: String,
}

impl CellDraft {
    pub fn is_current(&self, source: &str) -> bool {
        source.get(self.range.clone()) == Some(self.encoded.as_str())
            && source.get(self.field.clone()) == Some(self.field_text.as_str())
            && source
                .as_bytes()
                .get(self.field.end)
                .is_none_or(|byte| matches!(byte, b'|' | b'\r' | b'\n'))
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    SetTitle(Option<String>),
    SetRowColumns {
        row: usize,
        columns: usize,
    },
    Cell {
        row: usize,
        column: usize,
        text: String,
    },
    InsertRow(usize),
    RemoveRow(usize),
    MoveRow {
        from: usize,
        to: usize,
    },
    InsertColumn(usize),
    RemoveColumn(usize),
    MoveColumn {
        from: usize,
        to: usize,
    },
    Align {
        column: usize,
        alignment: Alignment,
    },
    Sort {
        column: usize,
        descending: bool,
    },
    /// Empty every cell in a rectangular selection; the header row may be included.
    Clear {
        rows: Range<usize>,
        columns: Range<usize>,
    },
    /// Body rows only: the header row stays.
    RemoveRows(Range<usize>),
    /// At least one column must remain.
    RemoveColumns(Range<usize>),
}

impl Table {
    pub fn is_current(&self, source: &str) -> bool {
        source.get(self.range.clone()) == Some(self.snapshot.as_str())
    }
    /// Ranges come from the existing Markdown parser, never a pipe-line heuristic.
    pub fn from_ranges(
        source: &str,
        range: Range<usize>,
        alignments: Vec<Alignment>,
        row_ranges: Vec<Range<usize>>,
    ) -> Option<Self> {
        if alignments.is_empty() || row_ranges.is_empty() {
            return None;
        }
        let mut rows: Vec<_> = row_ranges
            .into_iter()
            .map(|range| Row::parse(source, range.start))
            .collect::<Option<_>>()?;
        let separator_start = rows[0].line.end;
        let separator_end = source[separator_start..]
            .find('\n')
            .map_or(source.len(), |end| separator_start + end + 1);
        if separator_start >= range.end || separator_end > range.end {
            return None;
        }
        let marker = source[separator_start..separator_end].find(['|', '-', ':'])?;
        let separator = Row::parse(source, separator_start + marker)?;
        if separator.cells.len() != alignments.len() {
            return None;
        }
        for row in &mut rows {
            if let Some((width, text)) = row.layout(source, alignments.len()) {
                row.width = Some(width);
                row.cells[0] = text;
            }
        }
        let header = rows[0].line.start;
        let (start, title) = title_before(source, header)
            .map_or((header, None), |(start, title)| (start, Some(title)));
        let range = start..rows.last()?.line.end.max(separator_end);
        Some(Self {
            title,
            snapshot: source.get(range.clone())?.into(),
            range,
            alignments,
            rows,
            separator,
        })
    }

    pub fn row_columns(&self, row: usize) -> usize {
        self.rows
            .get(row)
            .map_or(0, |row| row.width.unwrap_or(self.alignments.len()))
    }

    /// The cell a source position belongs to; the separator line counts as the header.
    pub fn cell_at(&self, byte: usize) -> (usize, usize) {
        let row = self
            .rows
            .iter()
            .rposition(|row| row.line.start <= byte)
            .unwrap_or(0);
        let cells = if row == 0 && byte >= self.rows[0].line.end {
            &self.separator.cells
        } else {
            &self.rows[row].cells
        };
        let column = cells
            .iter()
            .rposition(|cell| cell.start <= byte)
            .unwrap_or(0)
            .min(self.row_columns(row) - 1);
        (row, column)
    }

    pub fn cell<'a>(&self, source: &'a str, row: usize, column: usize) -> &'a str {
        self.rows
            .get(row)
            .and_then(|row| row.cells.get(column))
            .and_then(|range| source.get(range.clone()))
            .unwrap_or("")
    }

    /// Decode table delimiter escapes and HTML line breaks for editing.
    pub fn cell_text(&self, source: &str, row: usize, column: usize) -> String {
        decode_breaks(&decode_pipes(self.cell(source, row, column)))
    }

    pub fn edit_cell(
        &self,
        source: &mut String,
        row: usize,
        column: usize,
        text: String,
        draft: Option<&CellDraft>,
    ) -> Result<CellDraft, &'static str> {
        if !self.is_current(source) {
            return Err("The table changed. Reopen the cell before editing it.");
        }
        if column >= self.row_columns(row) {
            return Err("A table cell must be in an existing row and column.");
        }
        let encoded = encode_pipes(
            &text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace('\n', "<br>"),
        );
        let target = &self.rows[row];
        let tracked = draft.filter(|draft| {
            draft.row == row
                && draft.column == column
                && draft.is_current(source)
                && target.fields.get(column).is_some_and(|field| {
                    field.start <= draft.range.start && field.end >= draft.range.end
                })
        });
        let (replacement, offset) = if let Some(range) = tracked
            .map(|draft| &draft.range)
            .or_else(|| target.cells.get(column))
        {
            let mut line = source[target.line.clone()].to_owned();
            let mut start = range.start - target.line.start;
            let end = range.end - target.line.start;
            line.replace_range(start..end, &encoded);
            // Without an outer pipe, an empty edge cell turns its separator
            // into a border. Make that edge explicit before reparsing.
            let field = &target.fields[column];
            let content = target.line.start + target.prefix.len();
            if field.end == target.line.end - target.ending.len()
                && encoded.trim_matches([' ', '\t']).is_empty()
            {
                line.insert(line.len() - target.ending.len(), '|');
            }
            // Leading draft padding would otherwise be parsed as indentation.
            if column == 0
                && !source[content..field.start].ends_with('|')
                && (encoded.is_empty() || encoded.starts_with([' ', '\t']))
            {
                line.insert(target.prefix.len(), '|');
                start += 1;
            }
            (line, start)
        } else {
            // GFM permits short rows. Materialize only this row's missing cells.
            let mut replacement = format!("{}|", target.prefix);
            let mut start = 0;
            for index in 0..self.alignments.len() {
                replacement.push(' ');
                if index == column {
                    start = replacement.len();
                    replacement.push_str(&encoded);
                } else {
                    replacement.push_str(self.cell(source, row, index));
                }
                replacement.push_str(" |");
            }
            replacement.push_str(&target.ending);
            (replacement, start)
        };
        let edited_row = Row::parse(&replacement, target.prefix.len())
            .ok_or("The edited table row could not be read.")?;
        let local = edited_row
            .fields
            .get(column)
            .filter(|field| field.start <= offset && offset + encoded.len() <= field.end)
            .ok_or("The edited cell no longer fits its column.")?;
        let field_text = replacement[local.clone()].to_owned();
        let field = target.line.start + local.start..target.line.start + local.end;
        let start = target.line.start + offset;
        source.replace_range(target.line.clone(), &replacement);
        Ok(CellDraft {
            row,
            column,
            range: start..start + encoded.len(),
            text,
            encoded,
            field,
            field_text,
        })
    }

    /// The selected cells as a standalone Markdown table; its first row becomes the header.
    pub fn copy(&self, source: &str, rows: Range<usize>, columns: Range<usize>) -> String {
        if rows == (0..self.rows.len())
            && columns == (0..self.alignments.len())
            && (self.title.is_some() || self.rows.iter().any(|row| row.width.is_some()))
            && self.is_current(source)
        {
            return source[self.range.clone()].to_owned();
        }
        let mut output = String::new();
        for (index, row) in rows.clone().enumerate() {
            write_row(
                &mut output,
                "",
                columns.clone().map(|column| self.cell(source, row, column)),
            );
            output.push('\n');
            if index == 0 {
                write_row(&mut output, "", columns.clone().map(|_| "---"));
                output.push('\n');
            }
        }
        output
    }

    fn set_title(&self, source: &mut String, title: Option<String>) -> Result<(), &'static str> {
        let header = &self.rows[0];
        let region = self.range.start..header.line.start + header.prefix.len();
        let prefix = if self.title.is_some() {
            container(&source[region.clone()])
        } else {
            &header.prefix
        };
        let mut replacement = prefix.to_owned();
        if let Some(text) = title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if text.contains(['\r', '\n']) {
                return Err("A table title must fit on one line.");
            }
            replacement.push_str("**");
            for ch in text.chars() {
                if TITLE_ESCAPES.contains(ch) {
                    replacement.push('\\');
                }
                replacement.push(ch);
            }
            replacement.push_str("** ");
            replacement.push_str(TITLE_MARKER);
            replacement.push_str(&header.ending);
            replacement.push_str(self.separator.prefix.trim_end());
            replacement.push_str(&header.ending);
            replacement.push_str(&self.separator.prefix);
        }
        source.replace_range(region, &replacement);
        Ok(())
    }

    fn row_values(&self, source: &str, index: usize) -> Vec<String> {
        let row = &self.rows[index];
        let count = row
            .width
            .unwrap_or_else(|| row.cells.len().max(self.alignments.len()));
        (0..count)
            .map(|column| self.cell(source, index, column).to_owned())
            .collect()
    }

    pub fn apply(&self, source: &mut String, action: Action) -> Result<(), &'static str> {
        if let Action::Cell { row, column, text } = action {
            return self.edit_cell(source, row, column, text, None).map(|_| ());
        }
        if !self.is_current(source) {
            return Err("The table changed. Reopen the cell before editing it.");
        }
        let columns = self.alignments.len();
        if let Action::SetTitle(title) = action {
            return self.set_title(source, title);
        }
        if let Action::SetRowColumns {
            row,
            columns: width,
        } = action
        {
            if row >= self.rows.len() || !(1..=columns).contains(&width) {
                return Err("Choose an existing row and a cell count within the table width.");
            }
            if width == self.row_columns(row) {
                return Ok(());
            }
            let target = &self.rows[row];
            let mut values = self.row_values(source, row);
            resize_cells(&mut values, width);
            let mut replacement = String::new();
            write_layout(&mut replacement, &target.prefix, &values, columns);
            replacement.push_str(&target.ending);
            source.replace_range(target.line.clone(), &replacement);
            return Ok(());
        }
        let mut rows: Vec<_> = (0..self.rows.len())
            .map(|i| self.row_values(source, i))
            .collect();
        let mut alignments = self.alignments.clone();
        match action {
            Action::InsertRow(index) if index <= rows.len() => {
                rows.insert(index, vec![String::new(); columns]);
            }
            Action::RemoveRow(index) if index > 0 && index < rows.len() => {
                rows.remove(index);
            }
            Action::MoveRow { from, to }
                if from > 0 && to > 0 && from < rows.len() && to < rows.len() =>
            {
                let row = rows.remove(from);
                rows.insert(to, row);
            }
            Action::InsertColumn(index) if index <= columns => {
                for row in rows.iter_mut().filter(|row| row.len() >= columns) {
                    row.insert(index, String::new());
                }
                alignments.insert(index, Alignment::None);
            }
            Action::RemoveColumn(index) if columns > 1 && index < columns => {
                for row in rows.iter_mut().filter(|row| row.len() >= columns) {
                    row.remove(index);
                }
                alignments.remove(index);
            }
            Action::MoveColumn { from, to } if from < columns && to < columns => {
                for row in rows.iter_mut().filter(|row| row.len() >= columns) {
                    let cell = row.remove(from);
                    row.insert(to, cell);
                }
                let alignment = alignments.remove(from);
                alignments.insert(to, alignment);
            }
            Action::Clear {
                rows: ref selected,
                columns: ref chosen,
            } if !selected.is_empty()
                && !chosen.is_empty()
                && selected.end <= rows.len()
                && chosen.end <= columns =>
            {
                for row in &mut rows[selected.clone()] {
                    for cell in row.iter_mut().take(chosen.end).skip(chosen.start) {
                        cell.clear();
                    }
                }
            }
            Action::RemoveRows(ref selected)
                if selected.start > 0
                    && selected.start < selected.end
                    && selected.end <= rows.len() =>
            {
                rows.drain(selected.clone());
            }
            Action::RemoveColumns(ref selected)
                if selected.start < selected.end
                    && selected.end <= columns
                    && selected.len() < columns =>
            {
                for row in &mut rows {
                    if row.len() >= columns {
                        row.drain(selected.clone());
                    } else if row.len() > columns - selected.len() {
                        resize_cells(row, columns - selected.len());
                    }
                }
                alignments.drain(selected.clone());
            }
            Action::Align { column, alignment } if column < columns => {
                // Alignment changes need not reformat any content row.
                let marker = match alignment {
                    Alignment::Left => ":---",
                    Alignment::Center => ":---:",
                    Alignment::Right => "---:",
                    Alignment::None => "---",
                };
                source.replace_range(self.separator.cells[column].clone(), marker);
                return Ok(());
            }
            Action::Sort { column, descending } if column < columns => {
                let mut entries: Vec<_> = rows
                    .drain(1..)
                    .map(|row| {
                        let key = row
                            .get(column)
                            .map_or_else(String::new, |value| sort_text(value));
                        let number = key
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|number| number.is_finite());
                        (row, key.to_lowercase(), number)
                    })
                    .collect();
                let numeric = entries.iter().all(|(_, _, number)| number.is_some());
                entries.sort_by(|a, b| {
                    let order = if numeric {
                        a.2.unwrap().total_cmp(&b.2.unwrap())
                    } else {
                        a.1.cmp(&b.1)
                    };
                    if descending { order.reverse() } else { order }
                });
                rows.extend(entries.into_iter().map(|(row, _, _)| row));
            }
            _ => {
                return Err(
                    "That table operation would remove its header or last column, or uses a missing cell.",
                );
            }
        }
        let newline = if self.separator.ending.is_empty() {
            "\n"
        } else {
            &self.separator.ending
        };
        let trailing = source[self.range.clone()].ends_with('\n');
        let continuation = &self.separator.prefix;
        let mut replacement = String::new();
        for (index, row) in rows.iter().enumerate() {
            let prefix = if index == 0 {
                &self.rows[0].prefix
            } else {
                continuation
            };
            write_layout(&mut replacement, prefix, row, alignments.len());
            replacement.push_str(newline);
            if index == 0 {
                write_row(
                    &mut replacement,
                    continuation,
                    alignments.iter().map(|a| match a {
                        Alignment::Left => ":---",
                        Alignment::Center => ":---:",
                        Alignment::Right => "---:",
                        Alignment::None => "---",
                    }),
                );
                replacement.push_str(newline);
            }
        }
        if !trailing {
            replacement.truncate(replacement.len() - newline.len());
        }
        source.replace_range(self.rows[0].line.start..self.range.end, &replacement);
        Ok(())
    }
}

impl Row {
    /// A hand-edited marker cannot hide populated fields, including extras.
    fn layout(&self, source: &str, columns: usize) -> Option<(usize, Range<usize>)> {
        let first = self.cells.first()?;
        let (digits, value) = source[first.clone()]
            .strip_prefix(ROW_MARKER_START)?
            .split_once("-->")?;
        let width = digits.parse::<usize>().ok()?;
        if width == 0
            || width >= columns
            || digits != width.to_string()
            || self.cells.len() != columns
            || self.cells[width..].iter().any(|cell| !cell.is_empty())
        {
            return None;
        }
        Some((
            width,
            trim_range(source, first.end - value.len()..first.end),
        ))
    }

    fn parse(source: &str, content_start: usize) -> Option<Self> {
        let start = source
            .get(..content_start)?
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let end = source[content_start..]
            .find('\n')
            .map_or(source.len(), |i| content_start + i + 1);
        let content_end = source[..end].trim_end_matches(['\n', '\r']).len();
        let content = source.get(content_start..content_end)?;
        let trimmed = content.trim_matches([' ', '\t']);
        let mut first =
            content_start + content.len() - content.trim_start_matches([' ', '\t']).len();
        let mut last = first + trimmed.len();
        if source.as_bytes().get(first) == Some(&b'|') {
            first += 1;
        }
        if last > first && source.as_bytes()[last - 1] == b'|' && !escaped(source, last - 1) {
            last -= 1;
        } else {
            // Without a closing pipe, trailing padding belongs to the last
            // field. Keep it inside a live draft while the next word is typed.
            last = content_end;
        }
        let mut fields = Vec::new();
        let mut cell_start = first;
        for (offset, character) in source[first..last].char_indices() {
            let byte = first + offset;
            if character == '|' && !escaped(source, byte) {
                fields.push(cell_start..byte);
                cell_start = byte + 1;
            }
        }
        fields.push(cell_start..last);
        Some(Self {
            cells: fields
                .iter()
                .map(|range| trim_range(source, range.clone()))
                .collect(),
            fields,
            line: start..end,
            prefix: source[start..content_start].into(),
            ending: source[content_end..end].into(),
            width: None,
        })
    }
}

fn trim_range(source: &str, range: Range<usize>) -> Range<usize> {
    let text = &source[range.clone()];
    if text.trim_matches([' ', '\t']).is_empty() {
        let middle = range.start + text.len() / 2;
        return middle..middle;
    }
    let start = range.start + text.len() - text.trim_start_matches([' ', '\t']).len();
    start..start + text.trim_matches([' ', '\t']).len()
}

fn escaped(source: &str, byte: usize) -> bool {
    source[..byte]
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'\\')
        .count()
        % 2
        == 1
}

fn encode_pipes(text: &str) -> String {
    let mut result = String::new();
    for (index, character) in text.char_indices() {
        if character == '|' && !escaped(text, index) {
            result.push('\\');
        }
        result.push(character);
    }
    result
}

fn decode_pipes(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\\' && chars.peek() == Some(&'|') {
            continue;
        }
        result.push(character);
        if character == '\\' && chars.peek() == Some(&'\\') {
            result.push(chars.next().unwrap());
        }
    }
    result
}

fn decode_breaks(text: &str) -> String {
    let mut result = String::new();
    let mut remaining = text;
    while !remaining.is_empty() {
        if let Some(tag) = ["<br>", "<br/>", "<br />"].iter().find(|tag| {
            remaining
                .get(..tag.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(tag))
        }) {
            result.push('\n');
            remaining = &remaining[tag.len()..];
        } else {
            let character = remaining.chars().next().unwrap();
            result.push(character);
            remaining = &remaining[character.len_utf8()..];
        }
    }
    result
}

fn resize_cells(values: &mut Vec<String>, width: usize) {
    if width < values.len() {
        values.retain(|cell| !cell.is_empty());
        if values.len() > width {
            let mut remaining = values.as_slice();
            let grouped = (1..=width)
                .rev()
                .map(|groups| {
                    let (cells, rest) = remaining.split_at(remaining.len().div_ceil(groups));
                    remaining = rest;
                    cells.join("<br>")
                })
                .collect();
            *values = grouped;
        }
    }
    values.resize(width, String::new());
}

fn write_layout(output: &mut String, prefix: &str, row: &[String], columns: usize) {
    if row.len() >= columns {
        write_row(output, prefix, row.iter().map(String::as_str));
    } else {
        let first = row_marker(row.len()) + &row[0];
        let cells = std::iter::once(first.as_str())
            .chain(row[1..].iter().map(String::as_str))
            .chain(std::iter::repeat_n("", columns - row.len()));
        write_row(output, prefix, cells);
    }
}

fn write_row<'a>(output: &mut String, prefix: &str, cells: impl Iterator<Item = &'a str>) {
    output.push_str(prefix);
    output.push('|');
    for cell in cells {
        output.push(' ');
        output.push_str(cell);
        output.push_str(" |");
    }
}

fn sort_text(source: &str) -> String {
    let mut display = decode_pipes(source);
    for (range, target) in crate::vault::wiki_spans(&display).into_iter().rev() {
        display.replace_range(
            range,
            target
                .split_once('|')
                .map_or(target.as_str(), |(_, label)| label),
        );
    }
    pulldown_cmark::Parser::new_ext(&display, pulldown_cmark::Options::ENABLE_STRIKETHROUGH)
        .filter_map(|event| match event {
            pulldown_cmark::Event::Text(text) | pulldown_cmark::Event::Code(text) => {
                Some(text.into_string())
            }
            pulldown_cmark::Event::SoftBreak | pulldown_cmark::Event::HardBreak => Some(" ".into()),
            _ => None,
        })
        .collect()
}
