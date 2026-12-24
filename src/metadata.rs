use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex::Regex;
use serde_yaml_ng::{Mapping, Value};
use std::{collections::HashSet, ops::Range, sync::OnceLock};

pub struct Frontmatter {
    pub range: Range<usize>,
    pub values: Mapping,
}
#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
}

pub fn frontmatter(text: &str) -> Result<Option<Frontmatter>, String> {
    let mut lines = text.split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|line| line.trim_end_matches(['\r', '\n']) != "---")
    {
        return Ok(None);
    }
    let first_end = text.find('\n').map_or(text.len(), |position| position + 1);
    let mut offset = first_end;
    for line in lines {
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            let yaml = &text[first_end..offset];
            let mut options = serde_saphyr::Options::default();
            options.strict_booleans = true;
            let value: Value = serde_saphyr::from_str_with_options(yaml, options)
                .map_err(|error| format!("Invalid YAML properties: {error}"))?;
            let values = match value {
                Value::Mapping(values) => values,
                Value::Null => Mapping::new(),
                _ => return Err("Properties must be a YAML mapping.".into()),
            };
            return Ok(Some(Frontmatter {
                range: 0..offset + line.len(),
                values,
            }));
        }
        offset += line.len();
    }
    Err("The opening properties block has no closing --- line.".into())
}

pub fn set_property(text: &mut String, name: &str, value: Value) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['\r', '\n']) {
        return Err("Use a nonempty property name on one line.".into());
    }
    edit_property(text, name, Some(value))
}

pub fn remove_property(text: &mut String, name: &str) -> Result<(), String> {
    edit_property(text, name, None)
}

const SOURCE_EDIT: &str = "This property cannot be changed safely here. Edit it in Source mode.";

// Find an ordinary block mapping entry. Indentless sequences belong to the
// preceding key. Leave trailing blank lines and comments with the next entry.
fn property_range(yaml: &str, name: &str) -> Option<Range<usize>> {
    let mut offset = 0;
    let mut found: Option<Range<usize>> = None;
    for line in yaml.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let content = line.trim_end();
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        if content.starts_with(char::is_whitespace) || content == "-" || content.starts_with("- ") {
            if let Some(range) = &mut found {
                range.end = offset;
            }
            continue;
        }
        if found.is_some() {
            break;
        }
        let matches = content.match_indices(':').any(|(i, _)| {
            let key = content[..i].trim_end();
            let rest = &content[i + 1..];
            (rest.is_empty() || rest.starts_with(char::is_whitespace))
                && (key == name
                    || (key.starts_with(['\'', '"'])
                        && serde_yaml_ng::from_str::<String>(key).is_ok_and(|s| s == name)))
        });
        if matches {
            found = Some(start..offset);
        }
    }
    found
}

fn inline_comment(line: &str) -> Option<&str> {
    // A hash inside a quoted scalar is data. Only split at a comment
    // following a complete key/value pair, including a block scalar header.
    line.match_indices('#').find_map(|(i, _)| {
        let prefix = &line[..i];
        (prefix.ends_with(char::is_whitespace)
            && serde_yaml_ng::from_str::<Mapping>(prefix).is_ok())
        .then(|| &line[prefix.trim_end().len()..])
    })
}

fn edit_property(text: &mut String, name: &str, value: Option<Value>) -> Result<(), String> {
    let newline = if text
        .split_inclusive('\n')
        .next()
        .is_some_and(|s| s.ends_with("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    };
    let (end, mut expected) =
        frontmatter(text)?.map_or((0, Mapping::new()), |fm| (fm.range.end, fm.values));
    let key = Value::String(name.into());
    let old = expected.get(&key);
    if old == value.as_ref() {
        return Ok(());
    }
    let mut header = if end == 0 {
        format!("---{newline}---{newline}")
    } else {
        text[..end].to_owned()
    };
    let start = 3 + newline.len();
    let close = header.trim_end_matches(['\r', '\n']).len() - 3;
    let range = if old.is_some() {
        let span = property_range(&header[start..close], name).ok_or(SOURCE_EDIT)?;
        start + span.start..start + span.end
    } else {
        close..close
    };
    let comment = header[range.clone()]
        .lines()
        .next()
        .and_then(inline_comment);
    let mut replacement = String::new();
    if let Some(value) = value {
        let mut entry = Mapping::new();
        entry.insert(key, value);
        replacement = serde_yaml_ng::to_string(&entry).map_err(|error| error.to_string())?;
        if let Some(comment) = comment {
            replacement.insert_str(replacement.find('\n').unwrap_or(replacement.len()), comment);
        }
        expected.extend(entry);
    } else {
        expected.remove(&key);
        if let Some(comment) = comment {
            replacement = format!("{}\n", comment.trim_start());
        }
    }
    header.replace_range(range, &replacement.replace('\n', newline));

    // Refuse ambiguous boundaries, broken aliases or scalar type changes.
    // Never reserialize the rest of the header as a fallback.
    let parsed = frontmatter(&header)
        .map_err(|_| SOURCE_EDIT)?
        .ok_or(SOURCE_EDIT)?;
    if parsed.range.end != header.len() || parsed.values != expected {
        return Err(SOURCE_EDIT.into());
    }
    text.replace_range(..end, &header);
    Ok(())
}

pub(crate) fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(value)) => vec![value.clone()],
        Some(Value::Sequence(values)) => values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn analyze(text: &str) -> Metadata {
    let properties = frontmatter(text).ok().flatten();
    let mut metadata = Metadata::default();
    let mut body = text;
    if let Some(properties) = &properties {
        metadata.aliases = strings(properties.values.get(Value::String("aliases".into())));
        metadata.tags = strings(properties.values.get(Value::String("tags".into())))
            .into_iter()
            .map(|tag| tag.trim_start_matches('#').to_owned())
            .collect();
        body = &text[properties.range.end..];
    }
    static TAG: OnceLock<Regex> = OnceLock::new();
    let tag = TAG.get_or_init(|| {
        Regex::new(r"(?:^|[^\p{L}\p{N}\p{M}_/:-])#([\p{L}\p{N}\p{M}\p{S}_/-]+)").unwrap()
    });
    // Most notes have no hashtags; avoid parsing all Markdown just to establish that.
    if tag.is_match(body) {
        let mut in_code = false;
        for event in Parser::new(body) {
            match &event {
                Event::Start(Tag::CodeBlock(_)) => in_code = true,
                Event::End(TagEnd::CodeBlock) => in_code = false,
                _ => {}
            }
            if let Event::Text(value) = event
                && !in_code
            {
                for captures in tag.captures_iter(&value) {
                    let value = captures[1].to_owned();
                    if value.chars().any(|character| !character.is_numeric()) {
                        metadata.tags.push(value);
                    }
                }
            }
        }
    }
    let mut seen = HashSet::new();
    metadata.tags.retain(|tag| seen.insert(tag.to_lowercase()));
    metadata
}
