use crate::vault::Note;
use regex::{Regex, RegexBuilder};
use serde_yaml_ng::Value;

enum Expression {
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Box<Self>),
    Line(Box<Self>),
    Term(Term),
}
enum Term {
    Text(String),
    Content(String),
    Path(String),
    File(String),
    Tag(String),
    Regex(Regex, String),
    Property(String, Option<String>),
}
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Open,
    Close,
    Or,
}
pub struct Query {
    source: String,
    expression: Expression,
}

/// One source line, clipped around a body match without splitting UTF-8.
#[derive(Debug)]
pub struct Preview {
    pub before: String,
    pub matched: String,
    pub after: String,
}

impl Preview {
    pub fn from_match(text: &str, range: std::ops::Range<usize>, context: usize) -> Self {
        let prefix = text[..range.start]
            .rsplit(['\r', '\n'])
            .next()
            .unwrap_or_default();
        let start = prefix
            .char_indices()
            .rev()
            .nth(context.saturating_sub(1))
            .map_or(0, |(i, _)| i);
        let before = format!(
            "{}{}",
            if start == 0 { "" } else { "…" },
            prefix[start..].trim_start()
        );
        let matched: String = text[range.clone()]
            .chars()
            .take_while(|c| !matches!(c, '\r' | '\n'))
            .take(96)
            .collect();
        let after = if matched.len() == range.len() {
            text[range.end..]
                .chars()
                .take_while(|c| !matches!(c, '\r' | '\n'))
                .take(96)
                .collect()
        } else {
            "…".into()
        };
        Self {
            before,
            matched,
            after,
        }
    }
}

#[derive(Default)]
struct Results {
    paths: Vec<std::path::PathBuf>,
    previews: Vec<Option<Preview>>,
}

#[derive(Default)]
pub struct Cache {
    key: Option<String>,
    root: Option<std::path::PathBuf>,
    index: Option<std::sync::Arc<Vec<Note>>>,
    guests: Vec<(std::path::PathBuf, u64)>,
    worker: Option<SearchWorker>,
    pub paths: Vec<std::path::PathBuf>,
    previews: Vec<Option<Preview>>,
    pub error: Option<String>,
    /// The current query's worker result has not been applied yet.
    pub pending: bool,
}

struct SearchJob {
    version: u64,
    query: String,
    index: std::sync::Arc<Vec<Note>>,
    wake: Box<dyn Fn() + Send>,
}
#[derive(Default)]
struct SearchQueue {
    latest: Option<SearchJob>,
    done: Option<(u64, Result<Results, String>)>,
    shutdown: bool,
}
#[derive(Default)]
struct SearchState {
    version: std::sync::atomic::AtomicU64,
    queue: std::sync::Mutex<SearchQueue>,
    wake: std::sync::Condvar,
}
struct SearchWorker(std::sync::Arc<SearchState>);

impl SearchWorker {
    fn start() -> Result<Self, String> {
        let state = std::sync::Arc::new(SearchState::default());
        let thread = state.clone();
        std::thread::Builder::new()
            .name("rustidian-search".into())
            .spawn(move || {
                loop {
                    let job = {
                        let mut queue = thread.queue.lock().unwrap_or_else(|e| e.into_inner());
                        while queue.latest.is_none() && !queue.shutdown {
                            queue = thread.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
                        }
                        if queue.shutdown {
                            return;
                        }
                        queue.latest.take()
                    };
                    let Some(job) = job else { continue };
                    let current =
                        || thread.version.load(std::sync::atomic::Ordering::Acquire) == job.version;
                    let result = Query::parse(&job.query).map(|query| {
                        let mut matches = Vec::new();
                        for note in job.index.iter() {
                            if !current() {
                                break;
                            }
                            if query.matches(note) {
                                matches.push(note);
                            }
                        }
                        query.sort_matches(&mut matches);
                        let mut patterns = Vec::new();
                        query.expression.preview_patterns(&mut patterns);
                        let mut results = Results::default();
                        for note in matches {
                            if !current() {
                                break;
                            }
                            let preview = patterns
                                .iter()
                                .filter_map(|re| re.find(&note.text))
                                .filter(|m| !m.is_empty())
                                .min_by_key(|m| m.start())
                                .map(|m| Preview::from_match(&note.text, m.range(), 12));
                            results.paths.push(note.path.clone());
                            results.previews.push(preview);
                        }
                        results
                    });
                    let mut queue = thread.queue.lock().unwrap_or_else(|e| e.into_inner());
                    if current() && !queue.shutdown {
                        queue.done = Some((job.version, result));
                        drop(queue);
                        (job.wake)();
                    }
                }
            })
            .map_err(|error| format!("Cannot start search: {error}"))?;
        Ok(Self(state))
    }
    fn invalidate(&self) {
        self.0
            .version
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let mut queue = self.0.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.latest = None;
        queue.done = None;
    }
}
impl Drop for SearchWorker {
    fn drop(&mut self) {
        self.invalidate();
        self.0
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown = true;
        self.0.wake.notify_one();
    }
}

impl Cache {
    pub fn preview(&self, index: usize) -> Option<&Preview> {
        self.previews.get(index)?.as_ref()
    }
    pub fn has_previews(&self) -> bool {
        !self.previews.is_empty()
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.index = None;
        self.paths.clear();
        self.previews.clear();
        self.error = None;
        self.pending = false;
        if let Some(worker) = &self.worker {
            worker.invalidate();
        }
    }
    pub fn update(
        &mut self,
        query: &str,
        vault: &crate::vault::Vault,
        guests: &[&crate::vault::Document],
        wake: impl Fn() + Send + 'static,
    ) {
        if self.root.as_ref() != Some(&vault.root) {
            self.invalidate();
            self.root = Some(vault.root.clone());
        }
        // Files open from outside the vault are searched beside its notes, with
        // the text their tabs hold; opening, closing or typing in one starts
        // the search again.
        let seen: Vec<_> = guests
            .iter()
            .map(|guest| {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                guest.text.hash(&mut hasher);
                (guest.path.clone(), hasher.finish())
            })
            .collect();
        if self.guests != seen {
            self.invalidate();
            self.guests = seen;
        }
        if self.worker.is_none() {
            match SearchWorker::start() {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        let Some(worker) = &self.worker else { return };
        if self.key.as_deref() != Some(query) {
            self.key = Some(query.into());
            self.paths.clear();
            self.previews.clear();
            self.error = None;
            self.pending = true;
            let index = self
                .index
                .get_or_insert_with(|| {
                    let mut notes = vault.notes.clone();
                    notes.extend(
                        guests
                            .iter()
                            .map(|guest| Note::new(guest.path.clone(), guest.text.clone())),
                    );
                    std::sync::Arc::new(notes)
                })
                .clone();
            let version = worker
                .0
                .version
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
                + 1;
            let mut queue = worker.0.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.done = None;
            queue.latest = Some(SearchJob {
                version,
                query: query.into(),
                index,
                wake: Box::new(wake),
            });
            worker.0.wake.notify_one();
        }
        let done = worker
            .0
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .done
            .take();
        if let Some((version, result)) = done
            && version == worker.0.version.load(std::sync::atomic::Ordering::Acquire)
        {
            self.pending = false;
            match result {
                Ok(results) => {
                    self.paths = results.paths;
                    self.previews = results.previews;
                    if self.previews.iter().all(Option::is_none) {
                        self.previews.clear();
                    }
                    self.error = None;
                }
                Err(error) => {
                    self.paths.clear();
                    self.previews.clear();
                    self.error = Some(error);
                }
            }
        }
    }
}

impl Query {
    pub fn parse(source: &str) -> Result<Self, String> {
        let tokens = tokenize(source)?;
        let mut parser = Parse {
            tokens,
            position: 0,
        };
        let expression = parser.or(None)?;
        if parser.position != parser.tokens.len() {
            return Err("An unexpected closing parenthesis remains.".into());
        }
        Ok(Self {
            source: source.into(),
            expression,
        })
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn matches(&self, note: &Note) -> bool {
        self.expression
            .matches(note, &note.text, note.folded_text())
    }
    pub(crate) fn sort_matches(&self, notes: &mut [&Note]) {
        let mut terms = Vec::new();
        self.expression.title_terms(&mut terms);
        if terms.is_empty() {
            return;
        }
        let phrase = terms.join(" ");
        notes.sort_by_cached_key(|note| {
            let title = note.title().to_lowercase();
            let name = note
                .path
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase());
            if title == phrase || name.as_deref() == Some(phrase.as_str()) {
                0
            } else if terms.iter().all(|term| title.contains(*term)) {
                1
            } else {
                2
            }
        });
    }
    pub fn count(&self, notes: &[Note]) -> usize {
        notes.iter().filter(|note| self.matches(note)).count()
    }
}

impl Expression {
    // Compile once per search, off the UI thread. Metadata and excluded
    // terms must never manufacture a body match.
    fn preview_patterns(&self, patterns: &mut Vec<Regex>) {
        match self {
            Self::And(parts) | Self::Or(parts) => {
                for part in parts {
                    part.preview_patterns(patterns);
                }
            }
            Self::Line(part) => part.preview_patterns(patterns),
            Self::Term(Term::Content(value) | Term::Text(value)) if !value.is_empty() => {
                if let Ok(re) = RegexBuilder::new(&regex::escape(value))
                    .case_insensitive(true)
                    .build()
                {
                    patterns.push(re);
                }
            }
            Self::Term(Term::Regex(re, field)) if field == "content" || field == "line" => {
                patterns.push(re.clone())
            }
            _ => {}
        }
    }

    fn title_terms<'a>(&'a self, terms: &mut Vec<&'a str>) {
        match self {
            Self::And(expressions) => {
                for expression in expressions {
                    expression.title_terms(terms);
                }
            }
            Self::Term(Term::Text(value) | Term::File(value)) => terms.push(value),
            _ => {}
        }
    }

    fn matches(&self, note: &Note, text: &str, folded: &str) -> bool {
        match self {
            Self::And(terms) => terms.iter().all(|term| term.matches(note, text, folded)),
            Self::Or(terms) => terms.iter().any(|term| term.matches(note, text, folded)),
            Self::Not(term) => !term.matches(note, text, folded),
            Self::Line(term) => text
                .lines()
                .any(|line| term.matches(note, line, &line.to_lowercase())),
            Self::Term(term) => term.matches(note, text, folded),
        }
    }
}

impl Term {
    fn new(value: &str, default: Option<&str>) -> Result<Self, String> {
        if value.starts_with('[') && value.ends_with(']') {
            let property = &value[1..value.len() - 1];
            let (key, value) = property
                .split_once(':')
                .map_or((property, None), |(key, value)| {
                    (key, Some(value.trim().trim_matches('"').to_owned()))
                });
            return Ok(Self::Property(key.trim().trim_matches('"').into(), value));
        }
        let (field, value) = match value.split_once(':') {
            Some((field @ ("file" | "path" | "content" | "tag" | "line"), value)) => {
                (Some(field), value)
            }
            _ => (default, value),
        };
        if value.starts_with('/') && value.ends_with('/') && value.len() >= 2 {
            return RegexBuilder::new(&value[1..value.len() - 1])
                .case_insensitive(true)
                .build()
                .map(|regex| Self::Regex(regex, field.unwrap_or("content").into()))
                .map_err(|error| format!("Invalid regular expression: {error}"));
        }
        let value = value.to_lowercase();
        Ok(match field {
            Some("file") => Self::File(value),
            Some("path") => Self::Path(value),
            Some("content" | "line") => Self::Content(value),
            Some("tag") => Self::Tag(value.trim_start_matches('#').to_owned()),
            _ => Self::Text(value),
        })
    }
    fn matches(&self, note: &Note, text: &str, folded: &str) -> bool {
        match self {
            Self::Text(value) => {
                folded.contains(value)
                    || note.path.to_string_lossy().to_lowercase().contains(value)
                    || note
                        .aliases
                        .iter()
                        .any(|alias| alias.to_lowercase().contains(value))
            }
            Self::Content(value) => folded.contains(value),
            Self::Path(value) => note.path.to_string_lossy().to_lowercase().contains(value),
            Self::File(value) => note.title().to_lowercase().contains(value),
            Self::Tag(value) => note.tags.iter().any(|tag| {
                let tag = tag.to_lowercase();
                tag == *value || tag.starts_with(&format!("{value}/"))
            }),
            Self::Regex(regex, field) => match field.as_str() {
                "file" => regex.is_match(&note.title()),
                "path" => regex.is_match(&note.path.to_string_lossy()),
                "tag" => note.tags.iter().any(|tag| regex.is_match(tag)),
                _ => regex.is_match(text),
            },
            Self::Property(key, expected) => crate::metadata::frontmatter(&note.text)
                .ok()
                .flatten()
                .is_some_and(|properties| {
                    properties.values.iter().any(|(name, value)| {
                        name.as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(key))
                            && expected
                                .as_ref()
                                .is_none_or(|expected| property_matches(value, expected))
                    })
                }),
        }
    }
}

fn property_matches(value: &Value, expected: &str) -> bool {
    if let Some(number) = value.as_f64() {
        for operator in [">=", "<=", ">", "<", "!=", "="] {
            if let Some(expected) = expected.strip_prefix(operator)
                && let Ok(expected) = expected.trim().parse::<f64>()
            {
                return match operator {
                    ">=" => number >= expected,
                    "<=" => number <= expected,
                    ">" => number > expected,
                    "<" => number < expected,
                    "!=" => number != expected,
                    _ => number == expected,
                };
            }
        }
    }
    match value {
        Value::Sequence(values) => values.iter().any(|value| property_matches(value, expected)),
        Value::String(value) => value.to_lowercase() == expected.to_lowercase(),
        Value::Null => expected.is_empty(),
        _ => serde_yaml_ng::to_string(value)
            .is_ok_and(|value| value.trim().eq_ignore_ascii_case(expected)),
    }
}

struct Parse {
    tokens: Vec<Token>,
    position: usize,
}
impl Parse {
    fn or(&mut self, default: Option<&str>) -> Result<Expression, String> {
        if self.tokens.is_empty() {
            return Ok(Expression::And(Vec::new()));
        }
        let mut groups = vec![self.and(default)?];
        while self.tokens.get(self.position) == Some(&Token::Or) {
            self.position += 1;
            groups.push(self.and(default)?);
        }
        Ok(if groups.len() == 1 {
            groups.remove(0)
        } else {
            Expression::Or(groups)
        })
    }
    fn and(&mut self, default: Option<&str>) -> Result<Expression, String> {
        let mut terms = Vec::new();
        while let Some(token) = self.tokens.get(self.position).cloned() {
            if matches!(token, Token::Close | Token::Or) {
                break;
            }
            self.position += 1;
            match token {
                Token::Open => terms.push(self.group(default)?),
                Token::Word(word) => {
                    let (negative, word) = word
                        .strip_prefix('-')
                        .map_or((false, word.as_str()), |word| (true, word));
                    let term = if word.is_empty()
                        && negative
                        && self.tokens.get(self.position) == Some(&Token::Open)
                    {
                        self.position += 1;
                        self.group(default)?
                    } else if word.ends_with(':')
                        && self.tokens.get(self.position) == Some(&Token::Open)
                    {
                        self.position += 1;
                        let field = &word[..word.len() - 1];
                        if field == "line" {
                            Expression::Line(Box::new(self.group(Some("content"))?))
                        } else {
                            self.group(Some(field))?
                        }
                    } else {
                        Expression::Term(Term::new(word, default)?)
                    };
                    terms.push(if negative {
                        Expression::Not(Box::new(term))
                    } else {
                        term
                    });
                }
                _ => unreachable!(),
            }
        }
        if terms.is_empty() {
            return Err("Enter a search term on each side of OR and inside groups.".into());
        }
        Ok(Expression::And(terms))
    }
    fn group(&mut self, default: Option<&str>) -> Result<Expression, String> {
        let group = self.or(default)?;
        if self.tokens.get(self.position) != Some(&Token::Close) {
            return Err("Close the search group with a parenthesis.".into());
        }
        self.position += 1;
        Ok(group)
    }
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character.is_whitespace() {
            continue;
        }
        if character == '(' {
            tokens.push(Token::Open);
            continue;
        }
        if character == ')' {
            tokens.push(Token::Close);
            continue;
        }
        let mut word = String::new();
        let mut quote = false;
        let mut quoted = false;
        let mut bracket = false;
        let mut regex = false;
        let mut next = Some(character);
        while let Some(character) = next {
            if character == '"' && !regex {
                quote = !quote;
                quoted = true;
            } else if character == '[' && !quote && word.is_empty() {
                bracket = true;
                word.push(character);
            } else if character == ']' && bracket && !quote {
                bracket = false;
                word.push(character);
            } else if character == '/'
                && !quote
                && !bracket
                && (regex || word.is_empty() || word.ends_with(':') || word == "-")
            {
                regex = !regex;
                word.push(character);
            } else if character == '\\' && regex {
                if let Some(next) = characters.next() {
                    if next != '/' {
                        word.push('\\');
                    }
                    word.push(next);
                }
            } else if character == '\\' && quote {
                if let Some(character) = characters.next() {
                    word.push(character);
                }
            } else {
                word.push(character);
            }
            if !quote
                && !bracket
                && !regex
                && characters.peek().is_none_or(|character| {
                    character.is_whitespace() || matches!(character, '(' | ')')
                })
            {
                break;
            }
            next = characters.next();
        }
        if quote {
            return Err("Close the quoted search phrase.".into());
        }
        if bracket {
            return Err("Close the property search with ].".into());
        }
        if regex {
            return Err("Close the regular expression with /.".into());
        }
        if word == "OR" && !quoted {
            tokens.push(Token::Or);
        } else {
            tokens.push(Token::Word(word));
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod worker_tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::{
            Arc, Barrier,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };

    #[test]
    fn latest_query_and_vault_generation_own_the_results_and_the_snapshot_stays_immutable() {
        let first = tempfile::tempdir().unwrap();
        std::fs::write(first.path().join("Old.md"), "old content").unwrap();
        let mut old_vault = crate::vault::Vault::open(first.path()).unwrap();
        let second = tempfile::tempdir().unwrap();
        std::fs::write(second.path().join("New.md"), "new content").unwrap();
        let new_vault = crate::vault::Vault::open(second.path()).unwrap();
        let mut cache = Cache::default();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let worker_entered = entered.clone();
        let worker_release = release.clone();
        cache.update("old", &old_vault, &[], move || {
            worker_entered.wait();
            worker_release.wait();
        });
        entered.wait(); // The older completion exists, and the worker cannot take another job yet.
        let snapshot = cache.index.clone().unwrap();
        let mut document = old_vault.read(std::path::Path::new("Old.md")).unwrap();
        document.text = "changed".into();
        old_vault.save(&mut document).unwrap();
        assert_eq!(snapshot[0].text, "old content");
        assert_eq!(old_vault.notes[0].text, "changed");
        let obsolete_called = Arc::new(AtomicBool::new(false));
        let obsolete = obsolete_called.clone();
        cache.update("no match", &new_vault, &[], move || {
            obsolete.store(true, Ordering::SeqCst);
        });
        let (wake, done) = mpsc::sync_channel(1);
        cache.update("new", &new_vault, &[], move || {
            let _ = wake.send(());
        });
        release.wait();
        done.recv_timeout(Duration::from_secs(3)).unwrap();
        cache.update("new", &new_vault, &[], || {});
        assert_eq!(cache.paths, [PathBuf::from("New.md")]);
        assert!(cache.error.is_none());
        assert!(!obsolete_called.load(Ordering::SeqCst));
        // A late, already-delivered result from an obsolete generation is also rejected.
        let worker = cache.worker.as_ref().unwrap();
        worker.0.queue.lock().unwrap().done = Some((
            0,
            Ok(super::Results {
                paths: vec![PathBuf::from("Old.md")],
                previews: vec![Some(super::Preview::from_match("old content", 0..3, 12))],
            }),
        ));
        cache.update("new", &new_vault, &[], || {});
        assert_eq!(cache.paths, [PathBuf::from("New.md")]);
        assert_eq!(cache.preview(0).unwrap().matched, "new");
    }
}
