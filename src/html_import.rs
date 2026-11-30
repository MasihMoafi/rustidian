//! Convert an HTML page into an ordinary, editable Markdown note.
use std::path::Path;

pub fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
    })
}

pub fn convert(html: &str) -> crate::vault::Result<String> {
    let markdown = htmd::HtmlToMarkdown::builder()
        .skip_tags(vec![
            "head", "script", "style", "template", "iframe", "object",
        ])
        .build()
        .convert(html)
        .map_err(|error| format!("Cannot convert HTML to Markdown: {error}"))?;
    if markdown.trim().is_empty() {
        return Err("This HTML file has no editable body content.".into());
    }
    Ok(format!("{}\n", restore_plain_ampersands(markdown.trim())))
}

fn restore_plain_ampersands(markdown: &str) -> String {
    let mut restored = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(index) = rest.find("\\&") {
        restored.push_str(&rest[..index]);
        let after = &rest[index + 2..];
        let escaped_backslash = restored
            .bytes()
            .rev()
            .take_while(|byte| *byte == b'\\')
            .count()
            % 2
            == 1;
        if escaped_backslash || starts_entity_reference(after) {
            restored.push_str("\\&");
        } else {
            restored.push('&');
        }
        rest = after;
    }
    restored.push_str(rest);
    restored
}

fn starts_entity_reference(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut start = 0;
    if bytes.first() == Some(&b'#') {
        index = 1;
        if matches!(bytes.get(index), Some(b'x' | b'X')) {
            index += 1;
            start = index;
            while bytes.get(index).is_some_and(u8::is_ascii_hexdigit) {
                index += 1;
            }
        } else {
            start = index;
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
        }
    } else {
        if !bytes.first().is_some_and(u8::is_ascii_alphabetic) {
            return false;
        }
        while bytes.get(index).is_some_and(u8::is_ascii_alphanumeric) {
            index += 1;
        }
    }
    index > start && bytes.get(index) == Some(&b';')
}
