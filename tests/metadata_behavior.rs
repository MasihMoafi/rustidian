use rustidian::metadata::{analyze, frontmatter, remove_property, set_property};
use serde_yaml_ng::Value;

#[test]
fn properties_round_trip_without_touching_body_or_losing_types() {
    let mut text = "---\naliases: [Thinking, 你好]\ntags: [notes/deep, Rust]\ncount: 42\ndone: false\n---\n\n# Title\nBody remains **exact**.\n".to_owned();
    let body = text[text.find("\n\n# Title").unwrap()..].to_owned();
    set_property(&mut text, "done", Value::Bool(true)).unwrap();
    set_property(&mut text, "title", Value::String("Persian فارسی".into())).unwrap();
    assert!(text.ends_with(&body));
    let properties = frontmatter(&text).unwrap().unwrap();
    assert_eq!(
        properties.values[Value::String("done".into())],
        Value::Bool(true)
    );
    assert_eq!(
        properties.values[Value::String("count".into())].as_i64(),
        Some(42)
    );
    remove_property(&mut text, "title").unwrap();
    assert!(text.ends_with(&body));
    let metadata = analyze(&text);
    assert_eq!(metadata.aliases, ["Thinking", "你好"]);
    assert_eq!(metadata.tags, ["notes/deep", "Rust"]);
}

#[test]
fn tags_use_unicode_and_nested_names_and_ignore_code_urls_and_numeric_only_tags() {
    let text = "# Heading\n\n#rust #notes/deep #فارسی #🦀 #123 #123abc #RUST.\n`#inline` and https://example.com/#fragment\n```\n#fenced\n```\n";
    assert_eq!(
        analyze(text).tags,
        ["rust", "notes/deep", "فارسی", "🦀", "123abc"]
    );
}

#[test]
fn malformed_frontmatter_is_reported_and_never_rewritten() {
    let mut text = "---\nbroken: [unfinished\n---\nBody\n".to_owned();
    let original = text.clone();
    assert!(frontmatter(&text).is_err());
    assert!(set_property(&mut text, "title", Value::String("New".into())).is_err());
    assert_eq!(text, original);
    let mut plain = "# Plain\nBody\n".to_owned();
    set_property(
        &mut plain,
        "aliases",
        Value::Sequence(vec![Value::String("Alias".into())]),
    )
    .unwrap();
    assert!(plain.ends_with("# Plain\nBody\n"));
    assert_eq!(analyze(&plain).aliases, ["Alias"]);
}
#[test]
fn common_yaml_scalars_keep_text_booleans_numbers_and_dates_distinct() {
    let text = "---\nyes_word: yes\non_word: on\nflag: true\nleading_zero: 0123\ndate: 2026-10-20\n---\nBody\n";
    let properties = frontmatter(text).unwrap().unwrap();
    assert_eq!(
        properties.values[Value::String("yes_word".into())].as_str(),
        Some("yes")
    );
    assert_eq!(
        properties.values[Value::String("on_word".into())].as_str(),
        Some("on")
    );
    assert_eq!(
        properties.values[Value::String("flag".into())].as_bool(),
        Some(true)
    );
    assert_eq!(
        properties.values[Value::String("leading_zero".into())].as_f64(),
        Some(123.0)
    );
    assert_eq!(
        properties.values[Value::String("date".into())].as_str(),
        Some("2026-10-20")
    );
}

#[test]
fn editing_and_removing_a_property_preserves_neighboring_bytes() {
    let before = "---\r\n# Header\r\naliases: [One, 'Two']  # keep\r\n\r\n";
    let after = "# Other field\r\ncount: 0123\r\n...\r\nBody\r\n";
    let mut text = format!("{before}done: false  # verify\r\n{after}");
    set_property(&mut text, "done", Value::Bool(true)).unwrap();
    assert_eq!(text, format!("{before}done: true  # verify\r\n{after}"));
    remove_property(&mut text, "done").unwrap();
    assert_eq!(text, format!("{before}# verify\r\n{after}"));
    set_property(&mut text, "score", Value::from(42)).unwrap();
    assert_eq!(
        text,
        format!(
            "{before}# verify\r\n{}",
            after.replace("...", "score: 42\r\n...")
        )
    );
}

#[test]
fn multiline_edits_keep_nested_names_quoted_hashes_and_adjacent_comments_distinct() {
    let before = "---\nother:\n  status: nested\n";
    let after = "\n# Next\nsummary: |-\n  status: inside text\n  # also text\n---\nBody";
    let mut text = format!("{before}'status': \"old # value\"  # note\n{after}");
    set_property(&mut text, "status", Value::String("new".into())).unwrap();
    assert_eq!(text, format!("{before}status: new  # note\n{after}"));
    let mut text = format!("{before}tags:\n- old\n- item\n{after}");
    set_property(&mut text, "tags", Value::Sequence(vec![Value::from("new")])).unwrap();
    assert_eq!(analyze(&text).tags, ["new"]);
    remove_property(&mut text, "tags").unwrap();
    assert_eq!(text, format!("{before}{after}"));
    remove_property(&mut text, "summary").unwrap();
    assert_eq!(text, format!("{before}\n# Next\n---\nBody"));
}

#[test]
fn ambiguous_edits_leave_the_original_header_intact() {
    let mut text = "---\n{status: draft, count: 01} # flow\n---\nBody".to_owned();
    let original = text.clone();
    remove_property(&mut text, "missing").unwrap();
    assert_eq!(text, original);
    assert!(remove_property(&mut text, "status").is_err());
    assert_eq!(text, original);
    let mut plain = "# Heading\r\nBody\r\n".to_owned();
    set_property(&mut plain, "done", Value::Bool(true)).unwrap();
    assert_eq!(plain, "---\r\ndone: true\r\n---\r\n# Heading\r\nBody\r\n");
}
