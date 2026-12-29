use pulldown_cmark::Alignment;
use rustidian::{
    editor::Markdown,
    tables::{Action, Table},
};

fn table(source: &str) -> Table {
    let mut parsed = Markdown::parse(source);
    assert_eq!(parsed.tables.len(), 1, "{source:?}");
    parsed.tables.remove(0)
}

#[test]
fn titles_round_trip_with_containers_and_survive_structural_changes() {
    let title = r"π | **Q1** \ <code> [[alias]]";
    for original in [
        "Intro\r\n\r\n| A | B |\r\n| --- | --- |\r\n| α | β |\r\n\r\nEnd",
        "- | A | B |\n  | --- | --- |\n  | α | β |\n",
        "> | A | B |\n> | --- | --- |\n> | α | β |\n",
        "| A |\n| --- |",
    ] {
        let mut source = original.to_owned();
        let start = table(&source).range.start;
        table(&source)
            .apply(&mut source, Action::SetTitle(Some(title.into())))
            .unwrap();
        let model = table(&source);
        assert_eq!(model.range.start, start);
        assert_eq!(model.title.as_deref(), Some(title), "{source:?}");
        assert_eq!(
            model.copy(&source, 0..model.rows.len(), 0..model.alignments.len()),
            source[model.range.clone()]
        );
        assert_eq!(model.cell(&source, 0, 0), "A");
        assert!(source.contains(
            r"**π \| \*\*Q1\*\* \\ \<code\> \[\[alias\]\]** <!--rustidian:table-title-->"
        ));
        let mut edited = source.clone();
        model.apply(&mut edited, Action::InsertRow(1)).unwrap();
        assert_eq!(table(&edited).title.as_deref(), Some(title));
        model
            .apply(&mut source, Action::SetTitle(Some("New".into())))
            .unwrap();
        assert_eq!(table(&source).title.as_deref(), Some("New"));
        table(&source)
            .apply(&mut source, Action::SetTitle(None))
            .unwrap();
        assert_eq!(source, original);
    }
}

#[test]
fn resizing_one_row_keeps_markup_drafts_and_every_other_line() {
    let original = "A|B|C|D\r\n:--|--:|:--:|---\r\n**α** | [[Page\\|Alias]] | γ | δ\r\nx|y|z|w";
    let mut source = original.to_owned();
    let apply = |text: &mut String, row, columns| {
        table(text)
            .apply(text, Action::SetRowColumns { row, columns })
            .unwrap();
    };
    apply(&mut source, 1, 2);
    assert_eq!(
        source,
        original.replace(
            "**α** | [[Page\\|Alias]] | γ | δ",
            "| <!--rustidian:cells=2-->**α**<br>[[Page\\|Alias]] | γ<br>δ |  |  |"
        )
    );
    let model = table(&source);
    assert_eq!(model.cell_text(&source, 1, 0), "**α**\n[[Page|Alias]]");
    assert_eq!(model.cell_at(source.find("\r\nx").unwrap()), (1, 1));
    assert!(
        model
            .edit_cell(&mut source, 1, 2, "hidden".into(), None)
            .is_err()
    );
    let mut draft = None;
    for text in ["", "  ", " new ", "π | λ"] {
        draft = Some(
            table(&source)
                .edit_cell(&mut source, 1, 0, text.into(), draft.as_ref())
                .unwrap(),
        );
        let model = table(&source);
        assert_eq!(model.row_columns(1), 2);
        assert_eq!(model.cell_text(&source, 1, 0), text.trim());
    }
    apply(&mut source, 0, 1);
    apply(&mut source, 1, 4);
    let model = table(&source);
    assert_eq!(model.row_columns(0), 1);
    assert_eq!(model.cell_text(&source, 0, 0), "A\nB\nC\nD");
    assert_eq!(model.row_columns(1), 4);
    assert_eq!(model.cell_text(&source, 1, 0), "π | λ");
    assert_eq!(model.cell_text(&source, 1, 1), "γ\nδ");
    assert_eq!(model.cell(&source, 1, 2), "");
    assert!(source.ends_with("\r\nx|y|z|w"));
}

#[test]
fn compact_rows_follow_sort_and_move_without_losing_content_to_column_changes() {
    let mut source = "| A | B | C |\n| --- | --- | --- |\n| x | y | z |\n| a |  | b |\n".to_owned();
    let mut row = 2;
    for action in [
        Action::SetRowColumns { row: 2, columns: 2 },
        Action::Sort {
            column: 2,
            descending: false,
        },
        Action::MoveRow { from: 1, to: 2 },
        Action::InsertColumn(0),
        Action::MoveColumn { from: 1, to: 3 },
        Action::RemoveColumn(0),
    ] {
        match &action {
            Action::Sort { .. } => row = 1,
            Action::MoveRow { .. } => row = 2,
            _ => {}
        }
        table(&source).apply(&mut source, action).unwrap();
        let model = table(&source);
        assert_eq!(model.row_columns(row), 2, "{source:?}");
        assert_eq!(model.cell(&source, row, 0), "a");
        assert_eq!(model.cell(&source, row, 1), "b");
    }
    table(&source)
        .apply(&mut source, Action::RemoveColumns(0..2))
        .unwrap();
    assert_eq!(table(&source).cell_text(&source, 2, 0), "a\nb");
}

#[test]
fn invalid_layouts_never_hide_content_or_consume_unrelated_text() {
    use rustidian::tables::{parse_row_columns, parse_title};
    assert_eq!(
        parse_title("Other **Title** <!--rustidian:table-title-->"),
        None
    );
    assert_eq!(
        parse_row_columns("> | <!--rustidian:cells=1-->A |  |", 2),
        1
    );
    for body in [
        "<!--rustidian:cells=1-->A | B",
        "<!--rustidian:cells=0-->A | ",
        "<!--rustidian:cells=3-->A | ",
        "<!--rustidian:cells=x-->A | ",
    ] {
        let mut source = format!("**Other**\n\n| A | B |\n| --- | --- |\n| {body} |\n");
        let original = source.clone();
        let model = table(&source);
        assert!(model.title.is_none());
        assert_eq!(model.row_columns(1), 2);
        assert!(
            model
                .cell(&source, 1, 0)
                .starts_with("<!--rustidian:cells=")
        );
        for action in [
            Action::SetTitle(Some("one\ntwo".into())),
            Action::SetRowColumns { row: 1, columns: 0 },
            Action::SetRowColumns { row: 1, columns: 3 },
            Action::SetRowColumns { row: 2, columns: 1 },
        ] {
            assert!(model.apply(&mut source, action).is_err());
            assert_eq!(source, original);
        }
    }
}

#[test]
fn cell_edit_preserves_unicode_markup_escapes_crlf_and_every_other_byte() {
    let mut source = "Before π\r\n\r\n| Item | Value |\r\n| :--- | ---: |\r\n| **Alpha** | `a\\|b` |\r\n| [[Home\\|Alias]] | |\r\n\r\nAfter سلام\r\n".to_owned();
    let original = source.clone();
    let model = table(&source);
    assert_eq!(model.rows.len(), 3);
    assert_eq!(model.cell_text(&source, 1, 1), "`a|b`");
    assert_eq!(model.cell_text(&source, 2, 0), "[[Home|Alias]]");
    model
        .apply(
            &mut source,
            Action::Cell {
                row: 1,
                column: 0,
                text: "سلام | π".into(),
            },
        )
        .unwrap();
    assert_eq!(source, original.replace("**Alpha**", "سلام \\| π"));
    assert!(
        model.apply(&mut source, Action::RemoveRow(1)).is_err(),
        "stale snapshot must refuse"
    );
    let model = table(&source);
    let before = source.clone();
    for action in [
        Action::Cell {
            row: 8,
            column: 0,
            text: "lost".into(),
        },
        Action::Cell {
            row: 1,
            column: 8,
            text: "lost".into(),
        },
        Action::RemoveRow(0),
        Action::MoveRow { from: 0, to: 1 },
        Action::RemoveColumn(9),
    ] {
        assert!(model.apply(&mut source, action).is_err());
        assert_eq!(source, before);
    }
}

#[test]
fn structural_operations_reparse_with_alignment_empty_cells_and_surroundings() {
    let mut source = "Prefix\n\nA | B\n:-- | --:\nπ | 10\nBeta | 2\nEmpty |\n\nSuffix\n".to_owned();
    let apply = |source: &mut String, action| table(source).apply(source, action).unwrap();
    apply(&mut source, Action::InsertRow(2));
    assert_eq!(table(&source).rows.len(), 5);
    apply(&mut source, Action::RemoveRow(2));
    apply(
        &mut source,
        Action::Cell {
            row: 3,
            column: 1,
            text: "3".into(),
        },
    );
    apply(
        &mut source,
        Action::Sort {
            column: 1,
            descending: false,
        },
    );
    assert_eq!(table(&source).cell(&source, 1, 0), "Beta");
    assert_eq!(table(&source).cell(&source, 3, 0), "π");
    apply(&mut source, Action::MoveRow { from: 3, to: 1 });
    assert_eq!(table(&source).cell(&source, 1, 0), "π");
    apply(&mut source, Action::InsertColumn(1));
    assert_eq!(table(&source).alignments.len(), 3);
    assert_eq!(table(&source).cell(&source, 1, 2), "10");
    apply(&mut source, Action::MoveColumn { from: 2, to: 0 });
    assert_eq!(table(&source).cell(&source, 1, 0), "10");
    apply(
        &mut source,
        Action::Align {
            column: 0,
            alignment: Alignment::Center,
        },
    );
    assert_eq!(table(&source).alignments[0], Alignment::Center);
    apply(&mut source, Action::RemoveColumn(1));
    assert_eq!(table(&source).alignments.len(), 2);
    assert!(source.starts_with("Prefix\n\n"));
    assert!(source.ends_with("\n\nSuffix\n"));
}

#[test]
fn nested_quotes_lists_and_header_only_tables_keep_their_containers() {
    for original in [
        "> | A | B |\r\n> | --- | --- |\r\n> | α | β |\r\n",
        "- | A | B |\n  | --- | --- |\n  | α | β |\n",
        "> > A | B\n> > --- | ---\n> > α | β\n",
        "| A |\n| --- |",
    ] {
        let mut source = original.to_owned();
        let original_model = table(&source);
        original_model
            .apply(&mut source, Action::InsertRow(1))
            .unwrap();
        let model = table(&source);
        assert_eq!(
            model.rows.len(),
            original_model.rows.len() + 1,
            "{source:?}"
        );
        assert_eq!(model.cell(&source, 0, 0), "A");
        assert_eq!(source.ends_with('\n'), original.ends_with('\n'));
        if original.starts_with("> ") {
            assert!(source.lines().all(|line| line.starts_with("> ")));
        }
        if original.starts_with("- ") {
            assert!(source.starts_with("- |"));
            assert!(source.lines().skip(1).all(|line| line.starts_with("  |")));
        }
        assert_eq!(source.contains("\r\n"), original.contains("\r\n"));
    }
}

#[test]
fn parser_excludes_literal_tables_and_edits_never_discard_extra_columns() {
    for source in [
        "```md\n| A |\n| --- |\n| B |\n```\n",
        "---\nvalue: |\n  A | B\n  --- | ---\n---\n",
        "<table><tr><td>A | B</td></tr></table>",
    ] {
        assert!(Markdown::parse(source).tables.is_empty());
    }
    let mut source = "| A | B |\n| --- | --- |\n| one | two | extra |\n| short |\n".to_owned();
    assert_eq!(table(&source).rows[1].cells.len(), 3);
    table(&source)
        .apply(
            &mut source,
            Action::Cell {
                row: 2,
                column: 1,
                text: "filled".into(),
            },
        )
        .unwrap();
    assert!(source.contains("| one | two | extra |"));
    assert_eq!(table(&source).cell(&source, 2, 1), "filled");
    table(&source)
        .apply(&mut source, Action::InsertColumn(1))
        .unwrap();
    assert_eq!(table(&source).cell(&source, 1, 3), "extra");
    let model = table("| A |\n| --- |\n| value |\n");
    let mut one = "| A |\n| --- |\n| value |\n".to_owned();
    assert!(model.apply(&mut one, Action::RemoveColumn(0)).is_err());
}

#[test]
fn focused_drafts_preserve_typed_padding_and_do_not_reuse_another_cells_range() {
    let original =
        "Outside\r\n\r\n| A | B |\r\n| --- | --- |\r\n| old | other |\r\n| short |\r\n\r\nEnd\r\n";
    let mut source = original.to_owned();
    let mut draft = None;
    for text in ["A ", "A π ", "A π | B", " A π | B "] {
        draft = Some(
            table(&source)
                .edit_cell(&mut source, 1, 0, text.into(), draft.as_ref())
                .unwrap(),
        );
        assert_eq!(source, original.replace("old", &text.replace('|', "\\|")));
    }
    let other = table(&source)
        .edit_cell(&mut source, 1, 1, "updated".into(), draft.as_ref())
        .unwrap();
    assert!(other.is_current(&source));
    assert!(source.contains("|  A π \\| B  | updated |"));
    table(&source)
        .edit_cell(&mut source, 2, 1, " new | cell ".into(), None)
        .unwrap();
    assert!(source.contains("| short |  new \\| cell  |\r\n"));
    assert!(source.starts_with("Outside\r\n\r\n"));
    assert!(source.ends_with("\r\n\r\nEnd\r\n"));
    table(&source)
        .edit_cell(&mut source, 1, 1, "new\nline".into(), Some(&other))
        .unwrap();
    assert!(source.contains("|  A π \\| B  | new<br>line |"));
    let mut empty = "| A | B |\r\n| --- | --- |\r\n|  |  |\r\n".to_owned();
    table(&empty)
        .edit_cell(&mut empty, 1, 1, "4".into(), None)
        .unwrap();
    assert!(empty.ends_with("|  | 4 |\r\n"), "{empty:?}");
}

#[test]
fn clearing_an_unbordered_last_cell_keeps_the_draft_in_its_column() {
    let mut source = "A | B\n--- | ---\nx | y".to_owned();
    let mut draft = None;
    for text in ["", " ", " π ", " π more"] {
        draft = Some(
            table(&source)
                .edit_cell(&mut source, 1, 1, text.into(), draft.as_ref())
                .unwrap(),
        );
        assert_eq!(source, format!("A | B\n--- | ---\nx | {text}|"));
        let model = table(&source);
        assert_eq!(model.rows[1].cells.len(), 2);
        assert_eq!(model.cell(&source, 1, 0), "x");
        assert_eq!(model.cell(&source, 1, 1), text.trim());
    }
}

#[test]
fn clearing_the_first_cell_keeps_its_neighbor_and_existing_borders() {
    for (before, after, retyped) in [
        ("x | β", "| | β", "|α | β"),
        ("| x | β |", "|  | β |", "| α | β |"),
    ] {
        let original = format!("Before\r\n\r\nA | B\r\n--- | ---\r\n{before}\r\n\r\nAfter");
        let mut source = original.clone();
        let draft = table(&source)
            .edit_cell(&mut source, 1, 0, String::new(), None)
            .unwrap();
        assert_eq!(source, original.replace(before, after));
        let model = table(&source);
        assert_eq!(model.cell(&source, 1, 0), "");
        assert_eq!(model.cell(&source, 1, 1), "β");
        model
            .edit_cell(&mut source, 1, 0, "α".into(), Some(&draft))
            .unwrap();
        assert_eq!(source, original.replace(before, retyped));
    }
}

#[test]
fn leading_draft_padding_in_an_unbordered_header_stays_editable() {
    let mut source = "A | B\n--- | ---\nx | y".to_owned();
    let draft = table(&source)
        .edit_cell(&mut source, 0, 0, " A".into(), None)
        .unwrap();
    table(&source)
        .edit_cell(&mut source, 0, 0, "New".into(), Some(&draft))
        .unwrap();
    assert_eq!(source, "|New | B\n--- | ---\nx | y");
}

#[test]
fn multiline_cells_round_trip_without_splitting_markdown_rows() {
    for tag in ["<br>", "<br/>", "<br />", "<BR>", "<Br />"] {
        let mut source = format!("| Head | Other |\n| --- | --- |\n| α{tag}β | intact |\n");
        let model = table(&source);
        assert_eq!(model.cell_text(&source, 1, 0), "α\nβ");
        model
            .edit_cell(&mut source, 1, 0, "α\r\nβ\rγ\nδ | end".into(), None)
            .unwrap();
        assert_eq!(
            source,
            "| Head | Other |\n| --- | --- |\n| α<br>β<br>γ<br>δ \\| end | intact |\n"
        );
        let parsed = table(&source);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.cell_text(&source, 1, 0), "α\nβ\nγ\nδ | end");
        assert_eq!(parsed.cell_text(&source, 1, 1), "intact");
    }
}

#[test]
fn sorting_uses_displayed_markdown_and_stably_orders_numeric_cells() {
    let mut source = "| Name | Value |\n| --- | --- |\n| **Zulu** | `10` |\n| [[Home\\|Alpha]] | **2** |\n| beta | 3 |\n| Beta | 3 |\n".to_owned();
    table(&source)
        .apply(
            &mut source,
            Action::Sort {
                column: 0,
                descending: false,
            },
        )
        .unwrap();
    assert_eq!(table(&source).cell(&source, 1, 0), "[[Home\\|Alpha]]");
    assert_eq!(table(&source).cell(&source, 2, 0), "beta");
    assert_eq!(table(&source).cell(&source, 3, 0), "Beta");
    table(&source)
        .apply(
            &mut source,
            Action::Sort {
                column: 1,
                descending: true,
            },
        )
        .unwrap();
    assert_eq!(table(&source).cell(&source, 1, 1), "`10`");
    assert_eq!(table(&source).cell(&source, 4, 1), "**2**");
}

#[test]
fn a_caret_inside_the_source_maps_to_the_cell_it_is_in() {
    let source = "Intro\n\n| day | AW (h) | subject |\n| :-- | --: | :-- |\n| Fri · Oct 23 | 3h | SDD, Study |\n| Total | 0 | |\n";
    let model = table(source);
    let at = |needle: &str, offset: usize| source.find(needle).unwrap() + offset;
    assert_eq!(model.cell_at(at("3h", 1)), (1, 1));
    assert_eq!(model.cell_at(at("Fri", 0)), (1, 0));
    assert_eq!(model.cell_at(at("| Fri", 0)), (1, 0));
    assert_eq!(model.cell_at(at("Study", 2)), (1, 2));
    assert_eq!(model.cell_at(at("subject", 0)), (0, 2));
    assert_eq!(model.cell_at(at("--: |", 1)), (0, 1));
    assert_eq!(model.cell_at(at("Total", 0)), (2, 0));
    assert_eq!(model.cell_at(source.len() - 2), (2, 2));
}

#[test]
fn range_selection_clears_deletes_and_copies_whole_rows_and_columns() {
    let source = "Before\n\n| A | B | C |\n| :- | -: | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n| 7 | 8 | 9 |\n\nAfter\n";
    let run = |action| {
        let mut text = source.to_owned();
        table(&text).apply(&mut text, action).unwrap();
        text
    };
    let cleared = run(Action::Clear {
        rows: 1..3,
        columns: 1..3,
    });
    let model = table(&cleared);
    assert_eq!(
        (0..4)
            .map(|r| (0..3)
                .map(|c| model.cell(&cleared, r, c))
                .collect::<Vec<_>>()
                .join(","))
            .collect::<Vec<_>>(),
        ["A,B,C", "1,,", "4,,", "7,8,9"]
    );
    assert!(cleared.starts_with("Before\n\n") && cleared.ends_with("\n\nAfter\n"));

    let rows = run(Action::RemoveRows(1..3));
    assert_eq!(table(&rows).rows.len(), 2);
    assert_eq!(table(&rows).cell(&rows, 1, 0), "7");

    let columns = run(Action::RemoveColumns(0..2));
    let model = table(&columns);
    assert_eq!(model.alignments, [Alignment::None]);
    assert_eq!(model.cell(&columns, 0, 0), "C");

    let mut text = source.to_owned();
    let model = table(&text);
    for refused in [
        Action::RemoveRows(0..2),
        Action::RemoveColumns(0..3),
        Action::Clear {
            rows: 0..9,
            columns: 0..1,
        },
    ] {
        assert!(model.apply(&mut text, refused).is_err());
        assert_eq!(text, source);
    }
    assert_eq!(
        model.copy(&text, 1..3, 1..3),
        "| 2 | 3 |\n| --- | --- |\n| 5 | 6 |\n"
    );
    assert_eq!(model.copy(&text, 0..1, 0..1), "| A |\n| --- |\n");
}
