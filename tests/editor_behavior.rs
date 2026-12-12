use rustidian::editor::{Markdown, find_matches, wrap};

#[test]
fn wiki_alias_visibility_uses_original_byte_offsets_for_escaped_table_delimiters() {
    let source = "[[Home\\|Home note]] and `[[Home\\|Literal]]`";
    let parsed = Markdown::parse(source);
    let visible: String = parsed
        .spans
        .iter()
        .filter(|span| !span.style.hidden)
        .map(|span| &source[span.range.clone()])
        .collect();
    assert_eq!(visible, "Home note and [[Home\\|Literal]]");
    assert!(
        parsed
            .spans
            .iter()
            .all(|span| source.get(span.range.clone()).is_some())
    );
}

#[test]
fn toggling_native_tasks_preserves_source_and_ignores_code_and_properties() {
    use rustidian::editor::toggle_task;
    let source = "---\nexample: '- [ ] Property'\n---\n\n- [ ] فارسی task\n- [X] Done\n\n`- [ ] Inline`\n```md\n- [ ] Code\n```\n";
    let mut text = source.to_owned();
    assert!(toggle_task(&mut text, 0));
    assert!(text.contains("- [x] فارسی task"));
    assert!(toggle_task(&mut text, 1));
    assert!(text.contains("- [ ] Done"));
    assert!(!toggle_task(&mut text, 2));
    assert!(text.contains("example: '- [ ] Property'"));
    assert!(text.contains("`- [ ] Inline`"));
    assert!(text.contains("```md\n- [ ] Code\n```"));
    assert!(toggle_task(&mut text, 0));
    assert!(text.contains("- [ ] فارسی task"));
}
use rustidian::editor::{complete_link, link_completion};

#[test]
fn link_under_cursor_uses_character_offsets_and_ignores_code() {
    use rustidian::editor::link_at;
    assert_eq!(
        link_at("你好 [[Home|Go home]]", 9).as_deref(),
        Some("Home|Go home")
    );
    assert_eq!(
        link_at("Click [site](https://example.com)", 9).as_deref(),
        Some("https://example.com")
    );
    assert!(link_at("`[[Home]]`", 5).is_none());
    assert!(link_at("```\n[[Home]]\n```", 8).is_none());
    assert!(link_at("Plain text", 3).is_none());
}

#[test]
fn link_completion_handles_unicode_and_existing_closing_brackets() {
    let mut text = "你好 [[Fir]] and more".to_owned();
    let completion = link_completion(&text, 8).unwrap();
    assert_eq!(completion.query, "Fir");
    let caret = complete_link(&mut text, &completion, "Notes/First steps");
    assert_eq!(text, "你好 [[Notes/First steps]] and more");
    assert_eq!(text.chars().nth(caret), Some(' '));
    assert!(link_completion("`[[code", 7).is_none());
    assert!(link_completion("```\n[[code", 10).is_none());
    assert!(link_completion("[[done]]", 8).is_none());
    assert!(link_completion("plain text", 5).is_none());
}

#[test]
fn link_completion_inside_an_existing_link_replaces_the_whole_link() {
    for caret in 2..=4 {
        let mut text = "[[nod]]".to_owned();
        let completion = link_completion(&text, caret).unwrap();
        complete_link(&mut text, &completion, "node");
        assert_eq!(text, "[[node]]", "caret {caret}");
    }

    let mut aliased = "[[no|Shown name]]".to_owned();
    let completion = link_completion(&aliased, 4).unwrap();
    complete_link(&mut aliased, &completion, "node");
    assert_eq!(aliased, "[[node|Shown name]]");
}

#[test]
fn inline_preview_styles_prose_and_preserves_every_source_byte() {
    let source = "# Heading\n\n**Bold** and *soft* with [[Notes/你好|你好]] and `**literal**`.\n\n```rust\n**not bold**\n```\n";
    let parsed = Markdown::parse(source);
    assert_eq!(
        parsed
            .spans
            .iter()
            .map(|span| &source[span.range.clone()])
            .collect::<String>(),
        source
    );
    let style_at = |needle: &str| {
        parsed
            .spans
            .iter()
            .find(|span| span.range.contains(&source.find(needle).unwrap()))
            .unwrap()
            .style
    };
    assert_eq!(style_at("Heading").heading, 1);
    assert!(style_at("Bold").strong);
    assert!(style_at("soft").italic);
    assert!(!style_at("and *soft").strong);
    assert!(style_at("你好]]").link);
    assert!(style_at("literal").code);
    assert!(!style_at("literal").strong);
    assert!(style_at("not bold").code);
    assert!(!style_at("not bold").strong);
    assert!(parsed.spans.iter().any(|span| span.style.hidden));
}

#[test]
fn setext_headings_keep_the_first_word_and_show_a_plain_marker() {
    let source = "How are you?!\n---\n";
    let parsed = Markdown::parse(source);
    assert!(!parsed.spans[0].style.hidden);
    assert_eq!(parsed.spans[0].style.heading, 2);
    assert!(parsed.spans.iter().any(|span| !span.style.hidden
        && span.style.heading == 0
        && source[span.range.clone()].contains("---")));
}

#[test]
fn quote_prefixes_preserve_prose_and_literal_code_markers() {
    let source = "> Plain **warm** prose\n> > Nested\n>\n> ```text\n> > literal\n> ```\n\n```\n> outside\n```\n";
    let parsed = Markdown::parse(source);
    let prefixes: Vec<_> = parsed
        .quotes
        .iter()
        .map(|quote| (&source[quote.range.clone()], quote.depth))
        .collect();
    assert_eq!(
        prefixes,
        vec![
            ("> ", 1),
            ("> > ", 2),
            (">", 1),
            ("> ", 1),
            ("> ", 1),
            ("> ", 1),
        ]
    );
    let style_at = |offset| {
        parsed
            .spans
            .iter()
            .find(|span| span.range.contains(&offset))
            .unwrap()
            .style
    };
    assert!(style_at(source.find("warm").unwrap()).quote);
    assert!(!style_at(source.find("warm").unwrap()).quote_marker);
    let literal = source.find("> literal").unwrap();
    assert!(style_at(literal).code);
    assert!(!style_at(literal).quote_marker);
    assert!(!style_at(source.find("> outside").unwrap()).quote_marker);
    assert_eq!(
        parsed
            .spans
            .iter()
            .map(|span| &source[span.range.clone()])
            .collect::<String>(),
        source
    );
}

#[test]
fn fenced_code_decorations_keep_literal_text_and_handle_unclosed_blocks() {
    for (source, closed, content) in [
        (
            "```rust\n**literal** [[No link]] 你好\n```\n",
            true,
            "**literal** [[No link]] 你好\n",
        ),
        (
            "  ~~~~text\n``` is literal\n  ~~~~\n",
            true,
            "``` is literal\n",
        ),
        ("```text\n    ```\nstill code", false, "    ```\nstill code"),
        ("```text", false, ""),
        ("```text\r\ncode π\r\n```\r\n", true, "code π\r\n"),
    ] {
        let parsed = Markdown::parse(source);
        assert_eq!(parsed.code_blocks.len(), 1, "{source}");
        let block = &parsed.code_blocks[0];
        assert_eq!(block.closing.is_some(), closed, "{block:?}");
        assert_eq!(block.content(source), Some(content));
        assert!(block.content("").is_none());
        assert!(!block.opening.is_empty());
        assert!(
            parsed
                .spans
                .iter()
                .all(|span| !span.style.strong && !span.style.link)
        );
        assert_eq!(
            parsed
                .spans
                .iter()
                .map(|span| &source[span.range.clone()])
                .collect::<String>(),
            source
        );
    }
    assert!(
        Markdown::parse("`inline` and literal ``` ticks")
            .code_blocks
            .is_empty()
    );
    assert!(
        Markdown::parse("> ```text\n> quoted\n> ```\n")
            .code_blocks
            .is_empty()
    );
    let properties =
        "---\nsample: |\n  ```text\n  YAML value\n  ```\n---\n\n```rust\nlet x = 1;\n```\n";
    let parsed = Markdown::parse(properties);
    assert_eq!(parsed.code_blocks.len(), 1);
    assert_eq!(parsed.code_blocks[0].language, "rust");
}

#[test]
fn formatting_and_find_keep_unicode_and_reject_empty_search() {
    let mut text = "Hello 你好 and hello 👋".to_owned();
    let selected = wrap(&mut text, 6..8, "**", "**");
    assert_eq!(text, "Hello **你好** and hello 👋");
    assert_eq!(selected, 8..10);
    let selected = wrap(&mut text, selected, "**", "**");
    assert_eq!(text, "Hello 你好 and hello 👋");
    assert_eq!(selected, 6..8);
    assert_eq!(find_matches(&text, "hello"), vec![0..5, 13..18]);
    assert_eq!(find_matches(&text, "你好"), vec![6..8]);
    // Hits never overlap, so Replace all cannot rewrite one match inside another.
    assert_eq!(find_matches("----", "--"), vec![0..2, 2..4]);
    assert_eq!(find_matches("aaa", "aa"), vec![0..2]);
    assert!(find_matches(&text, "").is_empty());
    assert!(find_matches(&text, "missing").is_empty());
}

#[test]
fn enter_continues_lists_tasks_quotes_and_exits_empty_items() {
    use rustidian::editor::markdown_enter;
    for (source, expected) in [
        ("- First", "- First\n- "),
        ("  * Nested", "  * Nested\n  * "),
        ("9. Ninth", "9. Ninth\n10. "),
        ("- [x] Finished", "- [x] Finished\n- [ ] "),
        ("> - Item", "> - Item\n> - "),
        ("> Quote", "> Quote\n> "),
        ("- ", ""),
        ("  - [ ] ", "  "),
        ("> - ", "> "),
        ("> ", "\n"),
        ("- فارسی 🦀", "- فارسی 🦀\n- "),
    ] {
        let mut text = source.to_owned();
        let end = text.chars().count();
        let cursor = markdown_enter(&mut text, end..end).unwrap();
        assert_eq!(text, expected, "{source}");
        assert_eq!(cursor, text.chars().count()..text.chars().count());
    }
    for source in [
        "Normal paragraph",
        "    - Code item",
        "```md\n- Code item",
        "`- Inline code`",
    ] {
        let mut text = source.to_owned();
        let end = text.chars().count();
        assert!(markdown_enter(&mut text, end..end).is_none(), "{source}");
        assert_eq!(text, source);
    }
    let mut text = "- First and second".to_owned();
    assert_eq!(markdown_enter(&mut text, 7..12), Some(10..10));
    assert_eq!(text, "- First\n- second");
}

#[test]
fn leaving_a_quote_inserts_a_markdown_blank_line_before_new_text() {
    use rustidian::editor::markdown_enter;
    let mut text = "> Quote\n> ".to_owned();
    let end = text.chars().count();
    let cursor = markdown_enter(&mut text, end..end).unwrap();
    assert_eq!(text, "> Quote\n\n");
    assert_eq!(cursor, text.chars().count()..text.chars().count());
    text.insert_str(cursor.start, "Outside");
    assert_eq!(text, "> Quote\n\nOutside");

    let mut nested = "> > Quote\n> > ".to_owned();
    let end = nested.chars().count();
    markdown_enter(&mut nested, end..end).unwrap();
    assert_eq!(nested, "> > Quote\n> ");
}

#[test]
fn live_heading_positions_exclude_yaml_and_setext_underlines() {
    let source = "---\ntitle: Metadata\n---\n\n# Body\n\nSetext\n======\n";
    let parsed = rustidian::editor::Markdown::parse(source);
    assert_eq!(
        parsed.heading_starts,
        vec![
            source.find("# Body").unwrap(),
            source.find("Setext").unwrap()
        ]
    );
    assert!(
        parsed
            .heading_starts
            .iter()
            .all(|&start| start > source.find("title:").unwrap())
    );
}

#[test]
fn a_new_numbered_item_moves_the_items_below_it_up_so_no_number_repeats() {
    use rustidian::editor::markdown_enter;
    // The list runs on across a heading, as in REQUIREMENTS.md.
    let mut text =
        "12. Twelve\n13. Old thirteen\n\n## Machine\n\n14. Fourteen\n15. Fifteen\n".to_owned();
    markdown_enter(&mut text, 10..10).unwrap();
    assert_eq!(
        text,
        "12. Twelve\n13. \n14. Old thirteen\n\n## Machine\n\n15. Fourteen\n16. Fifteen\n"
    );
    // A numbering gap ends the shift; nested items and other lists stay as they are.
    let mut text = "1. A\n   1. nested\n2. B\n7. far\n".to_owned();
    markdown_enter(&mut text, 4..4).unwrap();
    assert_eq!(text, "1. A\n2. \n   1. nested\n3. B\n7. far\n");
    // Enter on the last item changes nothing else.
    let mut text = "1. A\n2. B".to_owned();
    markdown_enter(&mut text, 9..9).unwrap();
    assert_eq!(text, "1. A\n2. B\n3. ");
}

#[test]
fn only_a_cell_that_is_one_whole_link_follows_on_a_plain_click() {
    use rustidian::editor::sole_link;
    assert_eq!(
        sole_link(" [Sat · Nov 7](Journal/2026-11-07.md) ").as_deref(),
        Some("Journal/2026-11-07.md")
    );
    assert_eq!(
        sole_link("[[Journal/2026-11-08|Sun]]").as_deref(),
        // Same target form as link_at; following drops the alias.
        Some("Journal/2026-11-08|Sun")
    );
    assert_eq!(sole_link("see [a](x.md)"), None);
    assert_eq!(sole_link("[a](x.md) [b](y.md)"), None);
    assert_eq!(sole_link("plain"), None);
}

#[test]
fn pointer_links_follow_unicode_labels_boundaries_and_reference_definitions() {
    let source =
        "سلام 👋 [[One|اول]][[Two|دوم]] [**中**](folder/a%20b.md)[next][ref]\n\n[ref]: End.md\n";
    let parsed = Markdown::parse(source);
    for (needle, expected) in [
        ("اول", "One|اول"),
        ("[[Two", "Two|دوم"),
        ("دوم", "Two|دوم"),
        ("中", "folder/a%20b.md"),
        ("[next]", "End.md"),
    ] {
        let byte = source.find(needle).unwrap();
        let character = source[..byte].chars().count();
        assert_eq!(
            parsed.pointer_link(source, character),
            Some((expected, byte))
        );
    }
    for byte in [0, source.find(" [**").unwrap(), source.len()] {
        assert_eq!(
            parsed.pointer_link(source, source[..byte].chars().count()),
            None
        );
    }
}

#[test]
fn pointer_links_ignore_literals_and_refresh_after_same_length_edits() {
    for source in [
        "`[[Home]]`",
        "```\n[Home](a.md)\n```",
        "$[[Home]]$",
        r"\[[Home]]",
    ] {
        let parsed = Markdown::parse(source);
        assert!(
            parsed
                .pointer_link(source, source.find("Home").unwrap())
                .is_none(),
            "{source}"
        );
    }
    for target in ["A.md", "B.md"] {
        let source = format!("[visible]({target})");
        assert_eq!(
            Markdown::parse(&source).pointer_link(&source, 2),
            Some((target, 2))
        );
    }
}

#[test]
#[ignore = "paired lookup timings on an already laid out document"]
fn measure_pointer_link_lookup() {
    use std::{hint::black_box, time::Instant};
    for count in [10, 500, 5_000] {
        let mut source = "فارسی 👋 [[Home|start]] and [next](Next.md)\n\n".repeat(count);
        let cursor = source.chars().count() + 2;
        source.push_str("[last](Last.md)");
        let parsed = Markdown::parse(&source);
        let mut scan = Vec::new();
        let mut indexed = Vec::new();
        for _ in 0..31 {
            let started = Instant::now();
            let original = rustidian::editor::link_at(black_box(&source), black_box(cursor));
            scan.push(started.elapsed());
            let started = Instant::now();
            let current = black_box(&parsed)
                .pointer_link(black_box(&source), black_box(cursor))
                .map(|(target, _)| target.to_owned());
            indexed.push(started.elapsed());
            assert_eq!(original.as_deref(), Some("Last.md"));
            assert_eq!(original, current);
        }
        scan.sort_unstable();
        indexed.sort_unstable();
        println!(
            "{} links, median scan {:?}, indexed {:?}",
            count * 2 + 1,
            scan[15],
            indexed[15]
        );
    }
}
