//! Dataview `TABLE` query blocks for the Reading renderer.
//!
//! The supported subset covers the dashboard queries in this vault family:
//! `TABLE [WITHOUT ID]`, column expressions with `as "Label"` aliases,
//! `FROM` folder or `[[note]]` sources joined with `OR`, `WHERE` with
//! comparison/logical operators and `date(today)` / `dur(...)` arithmetic, and
//! `SORT` on one or more keys with `ASC` / `DESC`. Everything else returns an
//! explicit unsupported notice instead of panicking or showing raw source.
use crate::vault::{Note, Vault};
use chrono::{Datelike, NaiveDate};
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::cmp::Ordering;
use std::path::Path;

/// One rendered table cell; `link` makes the cell open the target note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub link: Option<String>,
}

/// A rendered table: header labels plus rows of cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// Evaluation result for a `dataview` code block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Table(Table),
    Unsupported(String),
}

/// Evaluate a dataview block against the vault for today's local date.
pub fn evaluate(vault: &Vault, source: &str) -> Outcome {
    evaluate_on(vault, source, chrono::Local::now().date_naive())
}

/// Evaluate a dataview block for an explicit date (deterministic tests).
pub fn evaluate_on(vault: &Vault, source: &str, today: NaiveDate) -> Outcome {
    let query = match parse_query(source) {
        Ok(query) => query,
        Err(reason) => return Outcome::Unsupported(reason),
    };
    match run_query(vault, &query, today) {
        Ok(table) => Outcome::Table(table),
        Err(reason) => Outcome::Unsupported(reason),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Date(NaiveDate),
    Duration(i64),
    Text(String),
    Link { label: String, target: String },
    List(Vec<Value>),
}

#[derive(Clone, Debug)]
enum Expr {
    Literal(Value),
    Property(String),
    File(FileField),
    Call(String, Vec<Expr>),
    Lambda(String, Box<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug)]
enum FileField {
    Link,
    Name,
    Ctime,
}

#[derive(Clone, Copy, Debug)]
enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Debug)]
struct Column {
    expr: Expr,
    label: String,
}

#[derive(Clone, Debug)]
enum Source {
    Folder(String),
    Link(String),
}

#[derive(Clone, Debug)]
struct SortKey {
    expr: Expr,
    descending: bool,
}

#[derive(Clone, Debug)]
struct Query {
    without_id: bool,
    columns: Vec<Column>,
    from: Option<Vec<Source>>,
    filter: Option<Expr>,
    sort: Vec<SortKey>,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Ident(String),
    Str(String),
    Num(f64),
    Wiki(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Arrow,
    Dot,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '"' {
            let mut text = String::new();
            let mut j = i + 1;
            let mut closed = false;
            while j < chars.len() {
                let ch = chars[j].1;
                if ch == '\\' && j + 1 < chars.len() {
                    text.push(chars[j + 1].1);
                    j += 2;
                    continue;
                }
                if ch == '"' {
                    closed = true;
                    j += 1;
                    break;
                }
                text.push(ch);
                j += 1;
            }
            if !closed {
                return Err("unterminated string literal".into());
            }
            let end = chars.get(j).map_or(source.len(), |(index, _)| *index);
            tokens.push(Token {
                kind: Kind::Str(text),
                start,
                end,
            });
            i = j;
            continue;
        }
        if c == '[' && chars.get(i + 1).is_some_and(|(_, ch)| *ch == '[') {
            let mut text = String::new();
            let mut j = i + 2;
            let mut closed = false;
            while j + 1 < chars.len() {
                if chars[j].1 == ']' && chars[j + 1].1 == ']' {
                    closed = true;
                    j += 2;
                    break;
                }
                text.push(chars[j].1);
                j += 1;
            }
            if !closed {
                return Err("unterminated [[link]]".into());
            }
            let end = chars.get(j).map_or(source.len(), |(index, _)| *index);
            tokens.push(Token {
                kind: Kind::Wiki(text.trim().to_owned()),
                start,
                end,
            });
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            let mut text = String::new();
            while j < chars.len() && (chars[j].1.is_ascii_digit() || chars[j].1 == '.') {
                text.push(chars[j].1);
                j += 1;
            }
            let number: f64 = text
                .parse()
                .map_err(|_| format!("invalid number `{text}`"))?;
            let end = chars.get(j).map_or(source.len(), |(index, _)| *index);
            tokens.push(Token {
                kind: Kind::Num(number),
                start,
                end,
            });
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let mut j = i;
            let mut text = String::new();
            while j < chars.len() && (chars[j].1.is_alphanumeric() || chars[j].1 == '_') {
                text.push(chars[j].1);
                j += 1;
            }
            let end = chars.get(j).map_or(source.len(), |(index, _)| *index);
            tokens.push(Token {
                kind: Kind::Ident(text),
                start,
                end,
            });
            i = j;
            continue;
        }
        let next = chars.get(i + 1).map(|(_, ch)| *ch);
        let (kind, width) = match c {
            '(' => (Kind::LParen, 1),
            ')' => (Kind::RParen, 1),
            '[' => (Kind::LBracket, 1),
            ']' => (Kind::RBracket, 1),
            ',' => (Kind::Comma, 1),
            '!' if next == Some('=') => (Kind::Ne, 2),
            '!' => (Kind::Bang, 1),
            '=' if next == Some('>') => (Kind::Arrow, 2),
            '=' => (Kind::Eq, 1),
            '<' if next == Some('=') => (Kind::Le, 2),
            '<' => (Kind::Lt, 1),
            '>' if next == Some('=') => (Kind::Ge, 2),
            '>' => (Kind::Gt, 1),
            '+' => (Kind::Plus, 1),
            '-' => (Kind::Minus, 1),
            '*' => (Kind::Star, 1),
            '/' => (Kind::Slash, 1),
            '.' => (Kind::Dot, 1),
            other => return Err(format!("unsupported character `{other}`")),
        };
        let end = chars
            .get(i + width)
            .map_or(source.len(), |(index, _)| *index);
        tokens.push(Token { kind, start, end });
        i += width;
    }
    Ok(tokens)
}

fn parse_query(source: &str) -> Result<Query, String> {
    if source.len() > 16 * 1024 {
        return Err("query too long".into());
    }
    let tokens = tokenize(source)?;
    if tokens.len() > 256 {
        return Err("too many query tokens".into());
    }
    let mut position = 0usize;
    let Some(Token {
        kind: Kind::Ident(head),
        ..
    }) = tokens.first()
    else {
        return Err("expected TABLE".into());
    };
    let head_upper = head.to_ascii_uppercase();
    if head_upper != "TABLE" {
        if matches!(head_upper.as_str(), "LIST" | "TASK" | "CALENDAR") {
            return Err(format!("{head_upper} queries are not supported"));
        }
        return Err(format!("expected TABLE, found `{head}`"));
    }
    position += 1;
    let mut without_id = false;
    if ident_is(tokens.get(position), "WITHOUT") {
        position += 1;
        if ident_is(tokens.get(position), "ID") {
            position += 1;
            without_id = true;
        } else {
            return Err("expected ID after WITHOUT".into());
        }
    }
    let mut clauses: Vec<(usize, String)> = Vec::new();
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(position) {
        match &token.kind {
            Kind::LParen if depth >= 24 => return Err("query nested too deeply".into()),
            Kind::LParen => depth += 1,
            Kind::RParen => depth = depth.saturating_sub(1),
            Kind::Ident(name) if depth == 0 => {
                let upper = name.to_ascii_uppercase();
                match upper.as_str() {
                    "FROM" | "WHERE" | "SORT" => clauses.push((index, upper)),
                    "GROUP" | "FLATTEN" | "LIMIT" => {
                        return Err(format!("{upper} is not supported"));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let columns_end = clauses.first().map_or(tokens.len(), |(index, _)| *index);
    let columns = parse_columns(&tokens[position..columns_end], source)?;
    let mut from = None;
    let mut filter = None;
    let mut sort = Vec::new();
    for (clause_index, (start, name)) in clauses.iter().enumerate() {
        let end = clauses
            .get(clause_index + 1)
            .map_or(tokens.len(), |(index, _)| *index);
        let body = &tokens[*start + 1..end];
        match name.as_str() {
            "FROM" => from = Some(parse_from(body)?),
            "WHERE" => filter = Some(parse_expression(body)?),
            "SORT" => sort = parse_sort(body)?,
            _ => {}
        }
    }
    Ok(Query {
        without_id,
        columns,
        from,
        filter,
        sort,
    })
}

fn ident_is(token: Option<&Token>, expected: &str) -> bool {
    matches!(token, Some(Token { kind: Kind::Ident(name), .. }) if name.eq_ignore_ascii_case(expected))
}

fn split_top_level<'a>(tokens: &'a [Token], separator: &Kind) -> Vec<&'a [Token]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match &token.kind {
            Kind::LParen => depth += 1,
            Kind::RParen => depth = depth.saturating_sub(1),
            kind if depth == 0 && kind == separator => {
                parts.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn parse_columns(tokens: &[Token], source: &str) -> Result<Vec<Column>, String> {
    let mut columns = Vec::new();
    if tokens.is_empty() {
        return Ok(columns);
    }
    for part in split_top_level(tokens, &Kind::Comma) {
        if part.is_empty() {
            return Err("empty column expression".into());
        }
        let mut as_index = None;
        let mut depth = 0usize;
        for (index, token) in part.iter().enumerate() {
            match &token.kind {
                Kind::LParen => depth += 1,
                Kind::RParen => depth = depth.saturating_sub(1),
                Kind::Ident(name) if depth == 0 && name.eq_ignore_ascii_case("as") => {
                    as_index = Some(index);
                }
                _ => {}
            }
        }
        let (expr_tokens, label) = match as_index {
            Some(index) => {
                let label_token = part.get(index + 1);
                let label = match label_token.map(|token| &token.kind) {
                    Some(Kind::Str(text)) => text.clone(),
                    Some(Kind::Ident(name)) => name.clone(),
                    _ => return Err("expected a label after `as`".into()),
                };
                if index + 2 != part.len() {
                    return Err("unexpected tokens after the column label".into());
                }
                (&part[..index], label)
            }
            None => (
                part,
                raw_text(part, source).ok_or_else(|| "empty column expression".to_string())?,
            ),
        };
        if expr_tokens.is_empty() {
            return Err("empty column expression".into());
        }
        let expr = parse_expression(expr_tokens)?;
        columns.push(Column { expr, label });
    }
    Ok(columns)
}

fn raw_text(tokens: &[Token], source: &str) -> Option<String> {
    let first = tokens.first()?;
    let last = tokens.last()?;
    source
        .get(first.start..last.end)
        .map(|text| text.trim().to_owned())
}

fn parse_from(tokens: &[Token]) -> Result<Vec<Source>, String> {
    if tokens.is_empty() {
        return Err("FROM needs a source".into());
    }
    let mut sources = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut index = 0usize;
    let mut push = |part: &[Token]| -> Result<(), String> {
        match part {
            [
                Token {
                    kind: Kind::Str(folder),
                    ..
                },
            ] => {
                sources.push(Source::Folder(folder.clone()));
                Ok(())
            }
            [
                Token {
                    kind: Kind::Wiki(name),
                    ..
                },
            ] => {
                sources.push(Source::Link(name.clone()));
                Ok(())
            }
            _ => Err("unsupported FROM source".into()),
        }
    };
    while index < tokens.len() {
        match &tokens[index].kind {
            Kind::LParen => depth += 1,
            Kind::RParen => depth = depth.saturating_sub(1),
            Kind::Ident(name) if depth == 0 && name.eq_ignore_ascii_case("or") => {
                push(&tokens[start..index])?;
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    push(&tokens[start..])?;
    Ok(sources)
}

fn parse_sort(tokens: &[Token]) -> Result<Vec<SortKey>, String> {
    let mut keys = Vec::new();
    for part in split_top_level(tokens, &Kind::Comma) {
        if part.is_empty() {
            return Err("empty SORT key".into());
        }
        let (expr_tokens, descending) = match part.last().map(|token| &token.kind) {
            Some(Kind::Ident(name)) if name.eq_ignore_ascii_case("asc") => {
                (&part[..part.len() - 1], false)
            }
            Some(Kind::Ident(name)) if name.eq_ignore_ascii_case("desc") => {
                (&part[..part.len() - 1], true)
            }
            _ => (part, false),
        };
        if expr_tokens.is_empty() {
            return Err("empty SORT key".into());
        }
        let expr = parse_expression(expr_tokens)?;
        keys.push(SortKey { expr, descending });
    }
    Ok(keys)
}

struct ExprParser<'a> {
    tokens: &'a [Token],
    position: usize,
}

fn parse_expression(tokens: &[Token]) -> Result<Expr, String> {
    if tokens.is_empty() {
        return Err("expected an expression".into());
    }
    let mut parser = ExprParser {
        tokens,
        position: 0,
    };
    let expr = parser.or()?;
    if parser.position != parser.tokens.len() {
        return Err("unexpected token in expression".into());
    }
    Ok(expr)
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&'a Kind> {
        self.tokens.get(self.position).map(|token| &token.kind)
    }

    fn peek_ident(&self, expected: &str) -> bool {
        matches!(self.peek(), Some(Kind::Ident(name)) if name.eq_ignore_ascii_case(expected))
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.peek_ident("or") {
            self.position += 1;
            let right = self.and()?;
            left = Expr::Binary(BinOp::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.not()?;
        while self.peek_ident("and") {
            self.position += 1;
            let right = self.not()?;
            left = Expr::Binary(BinOp::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, String> {
        if matches!(self.peek(), Some(Kind::Bang)) {
            self.position += 1;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let left = self.additive()?;
        let operator = match self.peek() {
            Some(Kind::Eq) => Some(BinOp::Eq),
            Some(Kind::Ne) => Some(BinOp::Ne),
            Some(Kind::Lt) => Some(BinOp::Lt),
            Some(Kind::Le) => Some(BinOp::Le),
            Some(Kind::Gt) => Some(BinOp::Gt),
            Some(Kind::Ge) => Some(BinOp::Ge),
            _ => None,
        };
        let Some(operator) = operator else {
            return Ok(left);
        };
        self.position += 1;
        let right = self.additive()?;
        Ok(Expr::Binary(operator, Box::new(left), Box::new(right)))
    }

    fn additive(&mut self) -> Result<Expr, String> {
        let mut left = self.multiplicative()?;
        loop {
            let operator = match self.peek() {
                Some(Kind::Plus) => BinOp::Add,
                Some(Kind::Minus) => BinOp::Sub,
                _ => break,
            };
            self.position += 1;
            let right = self.multiplicative()?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn multiplicative(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let operator = match self.peek() {
                Some(Kind::Star) => BinOp::Mul,
                Some(Kind::Slash) => BinOp::Div,
                _ => break,
            };
            self.position += 1;
            let right = self.unary()?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if matches!(self.peek(), Some(Kind::Minus)) {
            self.position += 1;
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let Some(token) = self.tokens.get(self.position) else {
            return Err("unexpected end of expression".into());
        };
        let kind = token.kind.clone();
        self.position += 1;
        match kind {
            Kind::Str(text) => Ok(Expr::Literal(Value::Text(text))),
            Kind::Num(number) => Ok(Expr::Literal(Value::Number(number))),
            Kind::Wiki(name) => Ok(Expr::Literal(Value::Text(format!("[[{name}]]")))),
            Kind::LParen => {
                if let (
                    Some(Token {
                        kind: Kind::Ident(param),
                        ..
                    }),
                    Some(Token {
                        kind: Kind::RParen, ..
                    }),
                    Some(Token {
                        kind: Kind::Arrow, ..
                    }),
                ) = (
                    self.tokens.get(self.position),
                    self.tokens.get(self.position + 1),
                    self.tokens.get(self.position + 2),
                ) {
                    self.position += 3;
                    let body = self.or()?;
                    return Ok(Expr::Lambda(param.clone(), Box::new(body)));
                }
                let expr = self.or()?;
                match self.peek() {
                    Some(Kind::RParen) => {
                        self.position += 1;
                        Ok(expr)
                    }
                    _ => Err("expected a closing parenthesis".into()),
                }
            }
            Kind::Ident(name) => {
                if name.eq_ignore_ascii_case("true") {
                    return Ok(Expr::Literal(Value::Bool(true)));
                }
                if name.eq_ignore_ascii_case("false") {
                    return Ok(Expr::Literal(Value::Bool(false)));
                }
                if matches!(self.peek(), Some(Kind::LParen)) {
                    return self.call(&name);
                }
                if matches!(self.peek(), Some(Kind::Dot)) {
                    self.position += 1;
                    let Some(Token {
                        kind: Kind::Ident(field),
                        ..
                    }) = self.tokens.get(self.position)
                    else {
                        return Err(format!("expected a field name after `{name}.`"));
                    };
                    self.position += 1;
                    if name.eq_ignore_ascii_case("file") {
                        let field = match field.to_ascii_lowercase().as_str() {
                            "link" => FileField::Link,
                            "name" => FileField::Name,
                            "ctime" => FileField::Ctime,
                            _ => return Err(format!("unsupported file field `file.{field}`")),
                        };
                        return Ok(Expr::File(field));
                    }
                    return Err(format!("unsupported property access `{name}.{field}`"));
                }
                Ok(Expr::Property(name))
            }
            _ => Err("unexpected token in expression".into()),
        }
    }

    fn call(&mut self, name: &str) -> Result<Expr, String> {
        if !matches!(
            name.to_ascii_lowercase().as_str(),
            "date"
                | "dur"
                | "contains"
                | "string"
                | "choice"
                | "filter"
                | "flat"
                | "list"
                | "dateformat"
        ) {
            return Err(format!("unsupported dataview function `{name}`"));
        }
        self.position += 1; // LParen
        if name.eq_ignore_ascii_case("dur") {
            let mut end = self.position;
            let mut depth = 1usize;
            while end < self.tokens.len() && depth > 0 {
                match self.tokens[end].kind {
                    Kind::LParen => depth += 1,
                    Kind::RParen => depth -= 1,
                    _ => {}
                }
                end += 1;
            }
            if depth != 0 {
                return Err("expected a closing parenthesis".into());
            }
            let duration = parse_duration(&self.tokens[self.position..end - 1])?;
            self.position = end;
            return Ok(Expr::Literal(Value::Duration(duration)));
        }
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Kind::RParen)) {
            self.position += 1;
            return Ok(Expr::Call(name.to_owned(), args));
        }
        loop {
            args.push(self.or()?);
            match self.peek() {
                Some(Kind::Comma) => self.position += 1,
                Some(Kind::RParen) => {
                    self.position += 1;
                    break;
                }
                _ => return Err("expected `,` or `)` in function call".into()),
            }
        }
        Ok(Expr::Call(name.to_owned(), args))
    }
}

fn parse_duration(tokens: &[Token]) -> Result<i64, String> {
    if tokens.is_empty() {
        return Err("dur() needs a duration".into());
    }
    let mut days = 0i64;
    let mut index = 0usize;
    while index < tokens.len() {
        let Some(Token {
            kind: Kind::Num(amount),
            ..
        }) = tokens.get(index)
        else {
            return Err("dur() expects a number followed by a unit".into());
        };
        let Some(Token {
            kind: Kind::Ident(unit),
            ..
        }) = tokens.get(index + 1)
        else {
            return Err("dur() expects a unit such as `days`".into());
        };
        let unit_days = match unit.to_ascii_lowercase().trim_end_matches('s') {
            "day" => 1,
            "week" => 7,
            "month" => 30,
            "year" => 365,
            "hour" | "minute" | "second" => 0,
            _ => return Err(format!("unsupported duration unit `{unit}`")),
        };
        if *amount >= i64::MAX as f64 {
            return Err("duration out of range".into());
        }
        days = (*amount as i64)
            .checked_mul(unit_days)
            .and_then(|part| days.checked_add(part))
            .ok_or("duration out of range")?;
        index += 2;
    }
    Ok(days)
}

fn run_query(vault: &Vault, query: &Query, today: NaiveDate) -> Result<Table, String> {
    let mut columns = Vec::new();
    if !query.without_id {
        columns.push(Column {
            expr: Expr::File(FileField::Link),
            label: "File".into(),
        });
    }
    columns.extend(query.columns.iter().cloned());
    let headers: Vec<String> = columns.iter().map(|column| column.label.clone()).collect();
    let mut rows: Vec<(Vec<Cell>, Vec<Value>)> = Vec::new();
    for note in &vault.notes {
        if let Some(sources) = &query.from
            && !sources.iter().any(|source| matches_source(note, source))
        {
            continue;
        }
        let properties = crate::metadata::frontmatter(&note.text)
            .ok()
            .flatten()
            .map(|frontmatter| frontmatter.values);
        let context = Context {
            note,
            root: &vault.root,
            properties: properties.as_ref(),
            today,
            bindings: &[],
        };
        if let Some(filter) = &query.filter
            && !truthy(&eval(filter, &context))
        {
            continue;
        }
        let cells = columns
            .iter()
            .map(|column| cell(eval(&column.expr, &context)))
            .collect();
        let keys = query
            .sort
            .iter()
            .map(|key| eval(&key.expr, &context))
            .collect();
        rows.push((cells, keys));
    }
    if !query.sort.is_empty() {
        rows.sort_by(|(_, left), (_, right)| compare_rows(left, right, &query.sort));
    }
    Ok(Table {
        headers,
        rows: rows.into_iter().map(|(cells, _)| cells).collect(),
    })
}

fn matches_source(note: &Note, source: &Source) -> bool {
    match source {
        Source::Folder(folder) => {
            let folder = folder.trim_matches('/').to_lowercase();
            if folder.is_empty() {
                return true;
            }
            let path = note
                .path
                .to_string_lossy()
                .replace('\\', "/")
                .to_lowercase();
            path == folder || path.starts_with(&format!("{folder}/"))
        }
        Source::Link(name) => note.title().eq_ignore_ascii_case(name) || links_to(&note.text, name),
    }
}

fn links_to(text: &str, name: &str) -> bool {
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            return false;
        };
        let inner = &after[..end];
        let target = inner
            .split('|')
            .next()
            .unwrap_or(inner)
            .split('#')
            .next()
            .unwrap_or(inner)
            .trim();
        if target.eq_ignore_ascii_case(name) {
            return true;
        }
        rest = &after[end + 2..];
    }
    false
}

struct Context<'a> {
    note: &'a Note,
    root: &'a Path,
    properties: Option<&'a Mapping>,
    today: NaiveDate,
    bindings: &'a [(String, Value)],
}

impl Context<'_> {
    fn property(&self, name: &str) -> Value {
        if let Some((_, value)) = self
            .bindings
            .iter()
            .rev()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            return value.clone();
        }
        if name.eq_ignore_ascii_case("today") {
            return Value::Date(self.today);
        }
        self.properties
            .and_then(|properties| lookup_property(properties, name))
            .map_or(Value::Null, from_yaml)
    }
}

fn lookup_property<'a>(properties: &'a Mapping, name: &str) -> Option<&'a Yaml> {
    if let Some(value) = properties.get(Yaml::String(name.to_owned())) {
        return Some(value);
    }
    properties.iter().find_map(|(key, value)| {
        matches!(key, Yaml::String(key) if key.eq_ignore_ascii_case(name)).then_some(value)
    })
}

fn from_yaml(value: &Yaml) -> Value {
    match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(value) => Value::Bool(*value),
        Yaml::Number(number) => number.as_f64().map_or(Value::Null, Value::Number),
        Yaml::String(text) => Value::Text(text.clone()),
        Yaml::Sequence(items) => Value::List(items.iter().map(from_yaml).collect()),
        _ => Value::Null,
    }
}

fn eval(expr: &Expr, context: &Context) -> Value {
    match expr {
        Expr::Literal(value) => value.clone(),
        Expr::Property(name) => context.property(name),
        Expr::File(FileField::Link) => Value::Link {
            label: context.note.title(),
            target: context.note.path.to_string_lossy().into_owned(),
        },
        Expr::File(FileField::Name) => Value::Text(context.note.title()),
        Expr::File(FileField::Ctime) => created_date(context.root, context.note),
        Expr::Not(expr) => Value::Bool(!truthy(&eval(expr, context))),
        Expr::Neg(expr) => match eval(expr, context) {
            Value::Number(number) => Value::Number(-number),
            _ => Value::Null,
        },
        Expr::Binary(BinOp::Or, left, right) => {
            Value::Bool(truthy(&eval(left, context)) || truthy(&eval(right, context)))
        }
        Expr::Binary(BinOp::And, left, right) => {
            Value::Bool(truthy(&eval(left, context)) && truthy(&eval(right, context)))
        }
        Expr::Binary(operator, left, right) => {
            let left = eval(left, context);
            let right = eval(right, context);
            binary(*operator, &left, &right)
        }
        Expr::Lambda(_, _) => Value::Null,
        Expr::Call(name, args) => call(name, args, context),
    }
}

fn binary(operator: BinOp, left: &Value, right: &Value) -> Value {
    match operator {
        BinOp::Eq => Value::Bool(equal(left, right)),
        BinOp::Ne => Value::Bool(!equal(left, right)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let Some(ordering) = compare(left, right) else {
                return Value::Bool(false);
            };
            let result = match operator {
                BinOp::Lt => ordering == Ordering::Less,
                BinOp::Le => ordering != Ordering::Greater,
                BinOp::Gt => ordering == Ordering::Greater,
                _ => ordering != Ordering::Less,
            };
            Value::Bool(result)
        }
        BinOp::Add => match (left, right) {
            (Value::Number(a), Value::Number(b)) => Value::Number(a + b),
            (Value::Date(date), Value::Duration(days))
            | (Value::Duration(days), Value::Date(date)) => {
                chrono::Duration::try_days(*days)
                    .and_then(|delta| date.checked_add_signed(delta))
                    .map_or(Value::Null, Value::Date)
            }
            (Value::Duration(a), Value::Duration(b)) => {
                a.checked_add(*b).map_or(Value::Null, Value::Duration)
            }
            (Value::Text(a), b) => Value::Text(format!("{a}{}", stringify(b))),
            (a, Value::Text(b)) => Value::Text(format!("{}{b}", stringify(a))),
            _ => Value::Null,
        },
        BinOp::Sub => match (left, right) {
            (Value::Number(a), Value::Number(b)) => Value::Number(a - b),
            (Value::Date(date), Value::Duration(days)) => {
                chrono::Duration::try_days(*days)
                    .and_then(|delta| date.checked_sub_signed(delta))
                    .map_or(Value::Null, Value::Date)
            }
            (Value::Duration(a), Value::Duration(b)) => {
                a.checked_sub(*b).map_or(Value::Null, Value::Duration)
            }
            _ => Value::Null,
        },
        BinOp::Mul => match (left, right) {
            (Value::Number(a), Value::Number(b)) => Value::Number(a * b),
            _ => Value::Null,
        },
        BinOp::Div => match (left, right) {
            (Value::Number(a), Value::Number(b)) if *b != 0.0 => Value::Number(a / b),
            _ => Value::Null,
        },
        BinOp::Or | BinOp::And => Value::Null,
    }
}

fn call(name: &str, args: &[Expr], context: &Context) -> Value {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "date" => {
            let Some(arg) = args.first() else {
                return Value::Null;
            };
            match eval(arg, context) {
                Value::Date(date) => Value::Date(date),
                Value::Text(text) => parse_date(&text).map_or(Value::Null, Value::Date),
                _ => Value::Null,
            }
        }
        "contains" => {
            let (Some(haystack), Some(needle)) = (args.first(), args.get(1)) else {
                return Value::Bool(false);
            };
            let haystack = eval(haystack, context);
            let needle = stringify(&eval(needle, context)).to_lowercase();
            match haystack {
                Value::List(items) => Value::Bool(items.iter().any(|item| {
                    let item = stringify(item).to_lowercase();
                    item == needle || item.contains(&needle)
                })),
                other => Value::Bool(stringify(&other).to_lowercase().contains(&needle)),
            }
        }
        "string" => Value::Text(
            args.first()
                .map_or_else(String::new, |arg| stringify(&eval(arg, context))),
        ),
        "choice" => {
            let (Some(condition), Some(then), Some(otherwise)) =
                (args.first(), args.get(1), args.get(2))
            else {
                return Value::Null;
            };
            if truthy(&eval(condition, context)) {
                eval(then, context)
            } else {
                eval(otherwise, context)
            }
        }
        "list" => Value::List(args.iter().map(|arg| eval(arg, context)).collect()),
        "flat" => {
            let mut items = Vec::new();
            if let Some(arg) = args.first() {
                flatten(&eval(arg, context), &mut items);
            }
            Value::List(items)
        }
        "filter" => {
            let (Some(list), Some(Expr::Lambda(param, body))) = (args.first(), args.get(1)) else {
                return Value::List(Vec::new());
            };
            let items = match eval(list, context) {
                Value::List(items) => items,
                Value::Null => Vec::new(),
                other => vec![other],
            };
            let mut kept = Vec::new();
            for item in items {
                let mut bindings = context.bindings.to_vec();
                bindings.push((param.clone(), item.clone()));
                let inner = Context {
                    note: context.note,
                    root: context.root,
                    properties: context.properties,
                    today: context.today,
                    bindings: &bindings,
                };
                if truthy(&eval(body, &inner)) {
                    kept.push(item);
                }
            }
            Value::List(kept)
        }
        "dateformat" => {
            let (Some(date), Some(format)) = (args.first(), args.get(1)) else {
                return Value::Null;
            };
            let date = eval(date, context);
            let format = stringify(&eval(format, context));
            match date {
                Value::Date(date) => Value::Text(format_date(date, &format)),
                Value::Text(text) => parse_date(&text).map_or(Value::Text(text), |date| {
                    Value::Text(format_date(date, &format))
                }),
                _ => Value::Null,
            }
        }
        _ => Value::Null,
    }
}

fn flatten(value: &Value, out: &mut Vec<Value>) {
    match value {
        Value::List(items) => {
            for item in items {
                flatten(item, out);
            }
        }
        other => out.push(other.clone()),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => *number != 0.0,
        Value::Date(_) => true,
        Value::Duration(days) => *days != 0,
        Value::Text(text) => !text.is_empty(),
        Value::Link { .. } => true,
        Value::List(items) => !items.is_empty(),
    }
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Null, _) | (_, Value::Null) => false,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Date(a), Value::Date(b)) => a == b,
        (Value::Date(a), Value::Text(text)) => parse_date(text).is_some_and(|b| *a == b),
        (Value::Text(text), Value::Date(b)) => parse_date(text).is_some_and(|a| a == *b),
        (Value::Text(a), Value::Text(b)) => a.eq_ignore_ascii_case(b),
        (Value::Duration(a), Value::Duration(b)) => a == b,
        (Value::Link { label: a, .. }, Value::Link { label: b, .. }) => a.eq_ignore_ascii_case(b),
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        _ => false,
    }
}

fn compare(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.partial_cmp(b),
        (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
        (Value::Date(a), Value::Date(b)) => Some(a.cmp(b)),
        (Value::Date(a), Value::Text(text)) => parse_date(text).map(|b| a.cmp(&b)),
        (Value::Text(text), Value::Date(b)) => parse_date(text).map(|a| a.cmp(b)),
        (Value::Text(a), Value::Text(b)) => {
            if let (Some(a), Some(b)) = (parse_date(a), parse_date(b)) {
                return Some(a.cmp(&b));
            }
            Some(a.to_lowercase().cmp(&b.to_lowercase()))
        }
        (Value::Duration(a), Value::Duration(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

// Mixing numeric comparisons with string fallbacks can produce cycles such as
// 2 < 10 < "11" < 2. Compare different kinds by a fixed rank instead.
fn sort_order(left: &Value, right: &Value) -> Ordering {
    fn rank(value: &Value) -> u8 {
        match value {
            Value::Number(_) => 0,
            Value::Bool(_) => 1,
            Value::Duration(_) => 2,
            Value::Date(_) => 3,
            Value::Text(text) if parse_date(text).is_some() => 3,
            _ => 4,
        }
    }
    rank(left).cmp(&rank(right)).then_with(|| match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
        _ => compare(left, right).unwrap_or_else(|| {
            stringify(left)
                .to_lowercase()
                .cmp(&stringify(right).to_lowercase())
        }),
    })
}

fn compare_rows(left: &[Value], right: &[Value], sort: &[SortKey]) -> Ordering {
    for (index, key) in sort.iter().enumerate() {
        let (Some(left), Some(right)) = (left.get(index), right.get(index)) else {
            continue;
        };
        let ordering = match (left, right) {
            (Value::Null, Value::Null) => Ordering::Equal,
            (Value::Null, _) => return Ordering::Greater,
            (_, Value::Null) => return Ordering::Less,
            _ => {
                let ordering = sort_order(left, right);
                if key.descending {
                    ordering.reverse()
                } else {
                    ordering
                }
            }
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(date);
    }
    if let Ok(datetime) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(datetime.date_naive());
    }
    if text.len() > 10
        && matches!(text.as_bytes()[10], b'T' | b' ')
        && let Ok(date) = NaiveDate::parse_from_str(&text[..10], "%Y-%m-%d")
    {
        return Some(date);
    }
    None
}

fn format_date(date: NaiveDate, format: &str) -> String {
    let chars: Vec<char> = format.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        let rest: String = chars[index..].iter().take(4).collect();
        if rest.starts_with("yyyy") {
            out.push_str(&format!("{:04}", date.year()));
            index += 4;
        } else if rest.starts_with("yy") {
            out.push_str(&format!("{:02}", date.year().rem_euclid(100)));
            index += 2;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{:02}", date.month()));
            index += 2;
        } else if rest.starts_with("dd") {
            out.push_str(&format!("{:02}", date.day()));
            index += 2;
        } else if rest.starts_with("HH") || rest.starts_with("mm") || rest.starts_with("ss") {
            out.push_str("00");
            index += 2;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

fn created_date(root: &Path, note: &Note) -> Value {
    let Ok(metadata) = std::fs::metadata(root.join(&note.path)) else {
        return Value::Null;
    };
    let time = metadata.created().or_else(|_| metadata.modified());
    match time {
        Ok(time) => {
            let local: chrono::DateTime<chrono::Local> = time.into();
            Value::Date(local.date_naive())
        }
        Err(_) => Value::Null,
    }
}

fn stringify(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => {
            if number.fract() == 0.0 && number.abs() < 1e15 {
                format!("{}", *number as i64)
            } else {
                format!("{number}")
            }
        }
        Value::Date(date) => date.format("%Y-%m-%d").to_string(),
        Value::Duration(days) => format!("{days} days"),
        Value::Text(text) => text.clone(),
        Value::Link { label, .. } => label.clone(),
        Value::List(items) => items
            .iter()
            .map(stringify)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn cell(value: Value) -> Cell {
    match value {
        Value::Link { label, target } => Cell {
            text: label,
            link: Some(target),
        },
        Value::List(items) => {
            let cells: Vec<Cell> = items.into_iter().map(cell).collect();
            let text = cells
                .iter()
                .map(|cell| cell.text.as_str())
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let link = if cells.len() == 1 {
                cells[0].link.clone()
            } else {
                None
            };
            Cell { text, link }
        }
        Value::Text(text) => match wikilink(&text) {
            Some((label, target)) => Cell {
                text: label,
                link: Some(target),
            },
            None => Cell { text, link: None },
        },
        other => Cell {
            text: stringify(&other),
            link: None,
        },
    }
}

fn wikilink(text: &str) -> Option<(String, String)> {
    let inner = text.trim().strip_prefix("[[")?.strip_suffix("]]")?;
    let (raw_target, label) = inner
        .split_once('|')
        .map_or((inner, None), |(target, label)| {
            (target, Some(label.trim()))
        });
    let target = raw_target.split('#').next().unwrap_or(raw_target).trim();
    if target.is_empty() {
        return None;
    }
    let label = label
        .filter(|label| !label.is_empty())
        .unwrap_or(target)
        .to_owned();
    Some((label, target.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excessive_dates_and_expression_depth_are_safe_to_preview() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Sample.md"), "sample").unwrap();
        let vault = Vault::open(root.path()).unwrap();
        for query in [
            "TABLE WITHOUT ID date(today) + dur(999999999 days)",
            "TABLE WITHOUT ID date(today) - dur(9000000000000000000 days)",
            "TABLE WITHOUT ID dur(9000000000000000000 days) + dur(9000000000000000000 days)",
        ] {
            let Outcome::Table(table) = evaluate(&vault, query) else {
                panic!("expected an empty cell for {query}");
            };
            assert_eq!(table.rows.len(), 1);
            assert!(table.rows[0][0].text.is_empty());
        }
        let nested = format!("TABLE {}1{}", "(".repeat(40), ")".repeat(40));
        for query in ["TABLE dur(9000000000000000000 years)", &nested] {
            assert!(matches!(evaluate(&vault, query), Outcome::Unsupported(_)));
        }
    }

    #[test]
    fn sorting_mixed_metadata_has_a_consistent_order() {
        let two = Value::Number(2.0);
        let ten = Value::Number(10.0);
        let text = Value::Text("11".into());
        assert_eq!(sort_order(&two, &ten), Ordering::Less);
        assert_eq!(sort_order(&ten, &text), Ordering::Less);
        assert_eq!(sort_order(&two, &text), Ordering::Less);
    }
}
