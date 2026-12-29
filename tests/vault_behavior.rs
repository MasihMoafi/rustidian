use rustidian::vault::{Document, Vault, wiki_links};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;

#[test]
fn outgoing_links_include_markdown_and_wiki_notes_but_not_code_or_urls() {
    let text = "[Home](Home.md) [Study Plan](../Study%20Plan.md) [[Other|Alias]]\n`[hidden](Hidden.md)`\n```md\n[hidden](Hidden.md)\n```\n[web](https://example.com) [http](http://example.com) [mail](mailto:a@example.com)";
    assert_eq!(
        rustidian::vault::outgoing_links(text),
        [
            ("Home.md".into(), "Home".into()),
            ("../Study%20Plan.md".into(), "Study Plan".into()),
            ("Other|Alias".into(), "Alias".into()),
        ]
    );
    let folder = tempdir().unwrap();
    fs::create_dir(folder.path().join("nested")).unwrap();
    fs::write(folder.path().join("Study Plan.md"), "").unwrap();
    let vault = Vault::open(folder.path()).unwrap();
    assert_eq!(
        vault.resolve(Path::new("nested/current.md"), "../Study%20Plan.md"),
        Some(PathBuf::from("Study Plan.md"))
    );
}

#[test]
fn conflict_copy_preserves_disk_and_never_replaces_an_existing_copy() {
    let folder = tempdir().unwrap();
    fs::write(folder.path().join("Note.md"), "original").unwrap();
    fs::write(folder.path().join("Note conflict copy.md"), "existing copy").unwrap();
    let mut vault = Vault::open(folder.path()).unwrap();
    let mut document = vault.open_document(Path::new("Note.md")).unwrap();
    document.text = "my edits".into();
    fs::write(folder.path().join("Note.md"), "external").unwrap();
    assert!(
        vault
            .save(&mut document)
            .unwrap_err()
            .contains("changed outside")
    );
    let copy = vault.resolve_save_conflict(&document, true).unwrap();
    assert_eq!(copy.path, Path::new("Note conflict copy 1.md"));
    assert_eq!(
        fs::read_to_string(folder.path().join(&copy.path)).unwrap(),
        "my edits"
    );
    assert_eq!(
        fs::read_to_string(folder.path().join("Note.md")).unwrap(),
        "external"
    );
    assert_eq!(
        fs::read_to_string(folder.path().join("Note conflict copy.md")).unwrap(),
        "existing copy"
    );
    assert!(!copy.dirty());
}

#[test]
fn conflict_overwrite_explicitly_saves_edits_and_clears_dirty_state() {
    let folder = tempdir().unwrap();
    fs::write(folder.path().join("Note.md"), "original").unwrap();
    let mut vault = Vault::open(folder.path()).unwrap();
    let mut document = vault.open_document(Path::new("Note.md")).unwrap();
    document.text = "my edits".into();
    fs::write(folder.path().join("Note.md"), "external").unwrap();
    assert!(
        vault
            .save(&mut document)
            .unwrap_err()
            .contains("changed outside")
    );
    let saved = vault.resolve_save_conflict(&document, false).unwrap();
    assert_eq!(
        fs::read_to_string(folder.path().join("Note.md")).unwrap(),
        "my edits"
    );
    assert!(!saved.dirty());
}

#[test]
fn immediate_notes_are_empty_indexed_and_never_replace_existing_files_or_directories() {
    let folder = tempdir().unwrap();
    fs::write(folder.path().join("Untitled.md"), "Keep original bytes\n").unwrap();
    fs::create_dir(folder.path().join("Untitled 1.md")).unwrap();
    let mut vault = Vault::open(folder.path()).unwrap();
    for name in ["Untitled 2.md", "Untitled 3.md"] {
        let document = vault.create_untitled().unwrap();
        assert_eq!(document.path, Path::new(name));
        assert!(document.text.is_empty() && !document.dirty());
        assert_eq!(fs::read(folder.path().join(name)).unwrap(), b"");
        assert!(vault.notes.iter().any(|note| note.path == document.path));
    }
    assert_eq!(
        fs::read_to_string(folder.path().join("Untitled.md")).unwrap(),
        "Keep original bytes\n"
    );
    assert!(folder.path().join("Untitled 1.md").is_dir());
    // A root that disappears while the app is open must report failure.
    let gone = tempdir().unwrap();
    let mut missing = Vault::open(gone.path()).unwrap();
    drop(gone);
    assert!(missing.create_untitled().is_err());
}

#[test]
fn plain_text_documents_open_and_save_without_bulk_indexing_or_overwriting_external_changes() {
    let folder = tempdir().unwrap();
    fs::write(folder.path().join("Home.md"), "# Home\n").unwrap();
    let names = [
        "Notes سلام.TXT",
        "main.rs",
        "script.py",
        "app.ts",
        "page.html",
        "config.json",
        "drawing.excalidraw",
        "project.toml",
        "Makefile",
    ];
    for name in names {
        fs::write(folder.path().join(name), "// Literal text\r\nسلام\r\n").unwrap();
    }
    let mut vault = Vault::open(folder.path()).unwrap();
    for name in names {
        let filename = Path::new(name);
        let path = folder.path().join(filename);
        assert!(
            vault.attachments.iter().any(|entry| entry == filename),
            "{name} must appear in navigation"
        );
        let mut document = vault.open_document(filename).unwrap();
        assert!(document.is_plain_text());
        assert_eq!(document.text, "// Literal text\r\nسلام\r\n");
        document.text.push_str("Saved text\r\n");
        vault.save(&mut document).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            "// Literal text\r\nسلام\r\nSaved text\r\n".as_bytes()
        );
        assert!(!document.dirty());
        document.text.push_str("Unsaved text\n");
        fs::write(&path, "External change\n").unwrap();
        assert!(vault.save(&mut document).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "External change\n");
        assert!(document.dirty());
    }
    assert_eq!(
        vault.notes.len(),
        2,
        "Source code stays outside the note index; saved .txt files keep their existing indexing behavior"
    );
    assert_eq!(vault.notes[0].path, Path::new("Home.md"));
    assert!(
        vault
            .notes
            .iter()
            .any(|note| note.path == Path::new(names[0]))
    );
    fs::write(folder.path().join("binary.rs"), b"text\0binary").unwrap();
    assert!(vault.open_document(Path::new("binary.rs")).is_err());
    fs::write(folder.path().join("invalid.py"), [0xff, 0xfe]).unwrap();
    assert!(vault.open_document(Path::new("invalid.py")).is_err());
    assert_eq!(
        fs::read(folder.path().join("binary.rs")).unwrap(),
        b"text\0binary"
    );
    assert!(vault.read(Path::new("../escape.rs")).is_err());
}

#[test]
fn backlink_cache_tracks_saved_created_moved_and_externally_changed_notes() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Home.md"), "[[Home]]").unwrap();
    fs::write(dir.path().join("A.md"), "[[Home]] [[Home]]\n`[[Home]]`").unwrap();
    fs::write(dir.path().join("Code.md"), "```md\n[[Home]]\n```").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.backlinks(Path::new("Home.md")).len(), 1);
    assert!(vault.backlinks(Path::new("Missing.md")).is_empty());
    let mut a = vault.read(Path::new("A.md")).unwrap();
    a.text = "No links".into();
    vault.save(&mut a).unwrap();
    assert!(vault.backlinks(Path::new("Home.md")).is_empty());
    let mut new = Document::new("New.md".into());
    new.text = "[[Home]]".into();
    vault.save(&mut new).unwrap();
    assert_eq!(
        vault.backlinks(Path::new("Home.md"))[0].path,
        Path::new("New.md")
    );
    let plan = vault
        .plan_rename(Path::new("New.md"), Path::new("Deep/Moved.md"))
        .unwrap();
    vault.rename_note(plan).unwrap();
    assert_eq!(
        vault.backlinks(Path::new("Home.md"))[0].path,
        Path::new("Deep/Moved.md")
    );
    assert_eq!(
        vault.resolve(Path::new("A.md"), "Moved"),
        Some("Deep/Moved.md".into())
    );
    assert!(vault.resolve(Path::new("A.md"), "New").is_none());
    fs::write(dir.path().join("Deep/Moved.md"), "No links now").unwrap();
    vault = Vault::open(dir.path()).unwrap();
    assert!(vault.backlinks(Path::new("Home.md")).is_empty());
}

#[test]
fn discovers_markdown_without_indexing_dependencies_or_hidden_data() {
    let dir = tempdir().unwrap();
    for path in [
        "Notes",
        "node_modules",
        ".obsidian-data",
        ".git",
        "__pycache__",
        "target",
    ] {
        fs::create_dir(dir.path().join(path)).unwrap();
    }
    for path in [
        "Home.md",
        "Notes/سلام.MD",
        "node_modules/no.md",
        ".obsidian-data/no.md",
        "target/no.md",
        "__pycache__/no.md",
        ".git/no.md",
        ".gitignore.md",
    ] {
        fs::write(dir.path().join(path), "# note").unwrap();
    }
    let vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.notes.len(), 2);
    assert_eq!(vault.folders, vec![PathBuf::from("Notes")]);
    assert!(
        vault
            .notes
            .iter()
            .any(|note| note.path == Path::new("Notes/سلام.MD"))
    );
}

#[test]
fn refresh_reads_same_size_rewrites_and_drops_missing_notes() {
    let dir = tempdir().unwrap();
    let write = |name: &str, body: &str| fs::write(dir.path().join(name), body).unwrap();
    write("Stable.md", "unchanged");
    write("Changed.md", "old #red");
    write("Removed.md", "gone");
    let original = Vault::open(dir.path()).unwrap();
    write("Changed.md", "new #sky");
    fs::rename(dir.path().join("Removed.md"), dir.path().join("Moved.md")).unwrap();
    let current = Vault::open_with_snapshot(dir.path(), false, &original.notes, || false).unwrap();
    assert_eq!(
        current.indexed_text(Path::new("Stable.md")),
        Some("unchanged")
    );
    assert_eq!(current.indexed_text(Path::new("Removed.md")), None);
    assert_eq!(current.indexed_text(Path::new("Moved.md")), Some("gone"));
    assert_eq!(
        current.indexed_text(Path::new("Changed.md")),
        Some("new #sky")
    );
    assert_eq!(
        original.indexed_text(Path::new("Changed.md")),
        Some("old #red")
    );
    let fresh = Vault::open(dir.path()).unwrap();
    for (note, expected) in current.notes.iter().zip(&fresh.notes) {
        assert_eq!(note.path, expected.path);
        assert_eq!(note.tags, expected.tags);
    }
}

#[test]
fn edits_and_reopens_unicode_without_changing_other_files() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Note.md"), "# Original\n").unwrap();
    fs::write(dir.path().join("Other.md"), "leave me alone").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut document = vault.read(Path::new("Note.md")).unwrap();
    document.text = "# سلام\nRust 🦀\n".into();
    assert!(document.dirty());
    vault.save(&mut document).unwrap();
    assert!(!document.dirty());
    assert_eq!(
        vault.read(Path::new("Note.md")).unwrap().text,
        document.text
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("Other.md")).unwrap(),
        "leave me alone"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn refuses_external_edits_deletion_and_new_note_collisions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Note.md"), "original").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut document = vault.read(Path::new("Note.md")).unwrap();
    document.text = "my change".into();
    fs::write(dir.path().join("Note.md"), "someone else's change").unwrap();
    assert!(
        vault
            .save(&mut document)
            .unwrap_err()
            .contains("changed outside")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("Note.md")).unwrap(),
        "someone else's change"
    );
    assert!(document.dirty());
    fs::remove_file(dir.path().join("Note.md")).unwrap();
    assert!(vault.save(&mut document).is_err());
    assert!(!dir.path().join("Note.md").exists());
    let mut new = Document::new("Fresh.md".into());
    fs::write(dir.path().join("Fresh.md"), "taken").unwrap();
    assert!(vault.save(&mut new).is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("Fresh.md")).unwrap(),
        "taken"
    );
}

#[test]
fn creates_nested_notes_and_rejects_paths_outside_the_vault() {
    let dir = tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut new = Document::new("Work/Today.md".into());
    new.text = "# Today\n".into();
    vault.save(&mut new).unwrap();
    assert_eq!(
        vault.read(Path::new("Work/Today.md")).unwrap().text,
        "# Today\n"
    );
    assert!(vault.read(Path::new("../escape.md")).is_err());
    assert!(
        vault
            .save(&mut Document::new("../escape.md".into()))
            .is_err()
    );
    assert!(
        vault
            .save(&mut Document::new("/tmp/escape.md".into()))
            .is_err()
    );
    assert!(
        vault
            .save(&mut Document::new("not-a-text-document.bin".into()))
            .is_err()
    );
}

#[test]
fn resolves_links_and_backlinks_without_guessing_ambiguous_names() {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("Notes")).unwrap();
    fs::create_dir(dir.path().join("Other")).unwrap();
    fs::write(
        dir.path().join("Home.md"),
        "[[Notes/Idea|idea]] [[Unique#Heading]]",
    )
    .unwrap();
    fs::write(dir.path().join("Notes/Idea.md"), "[[Home]]").unwrap();
    fs::write(dir.path().join("Other/Idea.md"), "unrelated").unwrap();
    fs::write(dir.path().join("Unique.md"), "# Heading").unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    assert_eq!(
        vault.resolve(Path::new("Home.md"), "Notes/Idea|idea"),
        Some("Notes/Idea.md".into())
    );
    assert_eq!(
        vault.resolve(Path::new("Home.md"), "Unique#Heading"),
        Some("Unique.md".into())
    );
    assert_eq!(vault.resolve(Path::new("Home.md"), "Idea"), None);
    assert_eq!(
        vault.resolve(Path::new("Notes/Idea.md"), "Idea"),
        Some("Notes/Idea.md".into())
    );
    assert_eq!(vault.backlinks(Path::new("Notes/Idea.md")).len(), 1);
}

#[test]
fn rename_updates_prose_but_preserves_code_in_markdown_containers() {
    let dir = tempdir().unwrap();
    let source = concat!(
        "    [[Old]]\n\n",
        "> ~~~md\n> [[Old]]\n> ~~~\n> [[Old|quoted]]\n\n",
        "Inline ``literal `\n[[Old]]`` and [[Old#Heading]].\n\n",
        "- item\n    [[Old|continued]]\n",
    );
    fs::write(dir.path().join("Old.md"), "# Heading\n").unwrap();
    fs::write(dir.path().join("Links.md"), source).unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(
        wiki_links(source),
        ["Old|quoted", "Old#Heading", "Old|continued"]
    );
    let plan = vault
        .plan_rename(Path::new("Old.md"), Path::new("New.md"))
        .unwrap();
    vault.rename_note(plan).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("Links.md")).unwrap(),
        source
            .replace("[[Old|", "[[New|")
            .replace("[[Old#", "[[New#")
    );
}

#[test]
fn generated_wiki_links_open_the_markdown_note_even_when_its_stem_is_a_file() {
    let dir = tempdir().unwrap();
    let cases = [
        ("Board.excalidraw.md", "Board.excalidraw.md"),
        ("example.rs.md", "example.rs.md"),
        ("Makefile.md", "Makefile.md"),
        ("chapter.two.md", "chapter.two"),
    ];
    for (name, _) in cases {
        fs::write(dir.path().join(name), name).unwrap();
    }
    fs::write(dir.path().join("example.rs"), "different file").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    for (name, expected) in cases {
        let target = rustidian::paths::wiki_destination(Path::new(name));
        assert_eq!(target, expected);
        let document = vault.open_link(Path::new("From.md"), &target).unwrap();
        assert_eq!(document.path, Path::new(name));
        assert_eq!(document.text, name);
    }
}

#[test]
fn wiki_links_ignore_fenced_code() {
    let source = "# Title\n[[Real|label]]\n```rust\n# Not a heading\n[[Fake]]\n```\n## Second\n";
    assert_eq!(wiki_links(source), vec!["Real|label"]);
}

#[test]
fn wiki_links_ignore_inline_code_and_escaped_openers() {
    assert_eq!(
        wiki_links("`[[Example]]` and [[Real]] and \\[[Escaped]]"),
        vec!["Real"]
    );
    assert_eq!(wiki_links("``a ` [[Example]]`` and [[Real]]"), vec!["Real"]);
    assert_eq!(
        wiki_links("an unmatched ` is literal: [[Real]]"),
        vec!["Real"]
    );
}

#[test]
fn autosave_writes_on_its_thread_and_text_typed_meanwhile_stays_unsaved() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Note.md");
    fs::write(&path, "original").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut document = vault.read(Path::new("Note.md")).unwrap();
    document.text = "first edit".into();
    let mut writer = rustidian::autosave::Writer::default();
    writer.submit(7, vault.prepare_save(&document).unwrap(), || {});
    assert!(writer.busy(7));
    document.text.push_str(" and more");
    let mut finished = writer.wait();
    assert!(!writer.busy(7));
    let done = finished.pop().unwrap();
    assert!(finished.is_empty() && done.tab == 7);
    done.result.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "first edit");
    vault.commit_save(&mut document, done.save.text);
    assert_eq!(document.saved_text(), Some("first edit"));
    assert!(document.dirty());
    assert_eq!(vault.notes[0].text, "first edit");
    vault.save(&mut document).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "first edit and more");

    document.text = "mine".into();
    let pending = vault.prepare_save(&document).unwrap();
    fs::write(&path, "theirs").unwrap();
    writer.submit(7, pending, || {});
    let error = writer.wait().pop().unwrap().result.unwrap_err();
    assert!(error.contains("changed outside"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
}

#[cfg(unix)]
#[test]
fn ignores_and_refuses_symlink_files_and_preserves_save_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("Secret.md"), "secret").unwrap();
    symlink(outside.path(), dir.path().join("Linked")).unwrap();
    symlink(
        outside.path().join("Secret.md"),
        dir.path().join("Secret.md"),
    )
    .unwrap();
    fs::write(dir.path().join("Own.md"), "own").unwrap();
    fs::set_permissions(dir.path().join("Own.md"), fs::Permissions::from_mode(0o640)).unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.notes.len(), 1);
    assert!(vault.read(Path::new("Secret.md")).is_err());
    assert!(
        vault
            .save(&mut Document::new("Linked/New.md".into()))
            .is_err()
    );
    let mut document = vault.read(Path::new("Own.md")).unwrap();
    document.text = "updated".into();
    vault.save(&mut document).unwrap();
    assert_eq!(
        fs::metadata(dir.path().join("Own.md"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    assert_eq!(
        fs::read_to_string(outside.path().join("Secret.md")).unwrap(),
        "secret"
    );
}

#[test]
fn opening_a_vault_is_read_only_and_invalid_utf8_is_reported() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Good.md"), "hello").unwrap();
    fs::write(dir.path().join("Broken.md"), [0xff, 0xfe]).unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.notes.len(), 1);
    assert_eq!(vault.warnings.len(), 1);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert!(Vault::open(&dir.path().join("missing")).is_err());
}
#[test]
fn follows_or_creates_links_without_overwriting_or_guessing_ambiguous_names() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("Home.md"), "# Existing\n").unwrap();
    let mut vault = rustidian::vault::Vault::open(root.path()).unwrap();
    let existing = vault.open_link("Home.md".as_ref(), "Home").unwrap();
    assert_eq!(existing.text, "# Existing\n");
    let created = vault
        .open_link("Home.md".as_ref(), "Notes/你好.v1|Read this")
        .unwrap();
    assert_eq!(created.path.to_str(), Some("Notes/你好.v1.md"));
    assert!(root.path().join("Notes/你好.v1.md").is_file());
    assert!(vault.open_link("Home.md".as_ref(), "../Outside").is_err());
    std::fs::create_dir(root.path().join("Other")).unwrap();
    std::fs::write(root.path().join("Other/你好.v1.md"), "# Other\n").unwrap();
    vault = Vault::open(root.path()).unwrap();
    assert!(vault.open_link("Home.md".as_ref(), "你好.v1").is_err());
    assert!(!root.path().join("你好.v1.md").exists());
}

#[test]
fn markdown_backlinks_include_references_and_embeds_but_exclude_code_and_external_urls() {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("Notes")).unwrap();
    fs::write(dir.path().join("Home page.md"), "[Self](Home%20page.md)").unwrap();
    fs::write(
        dir.path().join("Notes/Relative.md"),
        "[Home](../Home%20page.md#Title) [[Home page]]",
    )
    .unwrap();
    fs::write(
        dir.path().join("Reference.md"),
        "[Home][ref]\n\n[ref]: <Home page.md> \"Title\"\n",
    )
    .unwrap();
    fs::write(dir.path().join("Embed.md"), "![Home](Home%20page.md)").unwrap();
    fs::write(dir.path().join("Excluded.md"), "`[Home](Home%20page.md)`\n\n```md\n[Home](Home%20page.md)\n```\n\n[External](https://example.org/Home%20page.md)\n[Missing](Missing.md)").unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let paths: Vec<_> = vault
        .backlinks(Path::new("Home page.md"))
        .iter()
        .map(|note| note.path.clone())
        .collect();
    assert_eq!(
        paths,
        [
            Path::new("Embed.md"),
            Path::new("Notes/Relative.md"),
            Path::new("Reference.md")
        ]
    );
    assert!(vault.backlinks(Path::new("Missing.md")).is_empty());
}

#[test]
fn text_links_resolve_relative_encoded_paths_without_creating_markdown_copies() {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("Notes")).unwrap();
    fs::write(
        dir.path().join("Notes/From.md"),
        "[Text](../Plain%20text.txt)",
    )
    .unwrap();
    fs::write(dir.path().join("Plain text.txt"), "Original text\r\n").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(
        vault.notes.len(),
        1,
        "Unopened text files must not expand the note index"
    );
    let document = vault
        .open_link(Path::new("Notes/From.md"), "../Plain%20text.txt")
        .unwrap();
    assert_eq!(document.path, Path::new("Plain text.txt"));
    assert_eq!(document.text, "Original text\r\n");
    assert_eq!(vault.notes.len(), 1);
    assert!(!dir.path().join("Plain text.txt.md").exists());
    assert!(
        vault
            .open_link(Path::new("Notes/From.md"), "../../Outside.txt")
            .is_err()
    );
}

#[test]
fn backlink_labels_hide_encoded_destinations_and_keep_exact_navigation_ranges() {
    let folder = tempdir().unwrap();
    fs::write(folder.path().join("Target note.md"), "# Target\n").unwrap();
    let source = "[**Article** `title`](Target%20note.md)\n[[Target note|Wiki alias]]\n![Image label](Target%20note.md)\n[Reference label][target]\n\n[target]: Target%20note.md\n";
    fs::write(folder.path().join("Index.md"), source).unwrap();
    let vault = Vault::open(folder.path()).unwrap();
    let mentions = vault.backlink_mentions(Path::new("Target note.md"), &[]);
    assert_eq!(
        mentions
            .iter()
            .map(|mention| mention.label())
            .collect::<Vec<_>>(),
        [
            "Article title",
            "Wiki alias",
            "Image label",
            "Reference label"
        ]
    );
    for mention in mentions {
        assert_eq!(&source[mention.range], mention.link);
    }
}

#[test]
fn preparing_a_new_save_does_no_disk_work_and_the_writer_never_clobbers_a_creation() {
    let dir = tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let mut document = rustidian::vault::Document::new(Path::new("Nested/New.md").to_owned());
    document.text = "\u{feff}Exact bytes\r\nفارسی\r\n".into();
    let save = vault.prepare_save(&document).unwrap();
    let collision = vault.prepare_save(&document).unwrap();
    assert!(!dir.path().join("Nested").exists());
    assert_eq!(save.expected_saved_text(), None);
    let mut writer = rustidian::autosave::Writer::default();
    writer.submit(1, save, || {});
    writer.wait().pop().unwrap().result.unwrap();
    assert_eq!(
        fs::read(dir.path().join("Nested/New.md")).unwrap(),
        document.text.as_bytes()
    );
    writer.submit(2, collision, || {});
    assert!(writer.wait().pop().unwrap().result.is_err());
    assert_eq!(
        fs::read(dir.path().join("Nested/New.md")).unwrap(),
        document.text.as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn a_save_revalidates_parent_symlinks_on_the_writer_not_only_when_prepared() {
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    fs::create_dir(dir.path().join("Nested")).unwrap();
    fs::write(dir.path().join("Nested/Note.md"), "original").unwrap();
    fs::write(outside.path().join("Note.md"), "outside").unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let mut document = vault.read(Path::new("Nested/Note.md")).unwrap();
    document.text = "mine".into();
    let save = vault.prepare_save(&document).unwrap();
    fs::rename(dir.path().join("Nested"), dir.path().join("Before")).unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("Nested")).unwrap();
    assert!(save.write().unwrap_err().contains("Linked folders"));
    assert_eq!(
        fs::read_to_string(outside.path().join("Note.md")).unwrap(),
        "outside"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("Before/Note.md")).unwrap(),
        "original"
    );
}

#[test]
fn a_restored_note_reads_current_bytes_only_on_activation() {
    let dir = tempdir().unwrap();
    let name = Path::new("Saved.md");
    let path = dir.path().join(name);
    fs::write(&path, "old").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut tab = vault.deferred_tab(name).unwrap();
    assert!(vault.prepare_save(&tab).is_err());
    let actual = "current سلام\r\n";
    fs::write(&path, actual).unwrap();
    tab.finish_loading();
    if let Some(load) = tab.loading() {
        load.result.wait().as_ref().unwrap();
        tab.finish_loading();
    }
    assert_eq!(tab.text, actual);
    tab.text.push('!');
    fs::write(&path, "elsewhere").unwrap();
    assert!(vault.save(&mut tab).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"elsewhere");
}

#[cfg(unix)]
#[test]
fn replacing_an_unopened_folder_with_a_link_keeps_the_tab_unreadable() {
    let dir = tempdir().unwrap();
    let elsewhere = tempdir().unwrap();
    let folder = dir.path().join("Notes");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Target.md"), "inside").unwrap();
    fs::write(elsewhere.path().join("Target.md"), "outside").unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let mut tab = vault.deferred_tab(Path::new("Notes/Target.md")).unwrap();
    fs::rename(&folder, dir.path().join("Moved")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), folder).unwrap();
    tab.finish_loading();
    assert!(tab.loading().unwrap().result.wait().is_err());
    assert!(vault.prepare_save(&tab).is_err());
}

#[test]
fn large_tab_never_saves_a_preview_or_overwrites_a_concurrent_change() {
    let dir = tempdir().unwrap();
    let name = Path::new("source.js");
    let file = dir.path().join(name);
    let source = "let token = 'سلام';\r\n".repeat(20_000);
    fs::write(&file, &source).unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut tab = vault.open_tab(name).unwrap();
    assert!(tab.loading().unwrap().preview.get().is_none());
    assert!(!tab.dirty());
    assert!(vault.prepare_save(&tab).is_err());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while tab.loading().is_some() {
        tab.finish_loading();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(tab.text, source);
    assert_eq!(tab.saved_text(), Some(source.as_str()));
    tab.text.push_str("edited");
    fs::write(&file, "other editor").unwrap();
    assert!(vault.save(&mut tab).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "other editor");
}

#[test]
fn invalid_tail_never_becomes_an_editable_prefix() {
    let dir = tempdir().unwrap();
    let name = Path::new("source.txt");
    let mut bytes = vec![b'a'; rustidian::paged::THRESHOLD];
    bytes.push(0xff);
    fs::write(dir.path().join(name), &bytes).unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let mut tab = vault.open_tab(name).unwrap();
    tab.finish_loading();
    let load = tab.loading().unwrap();
    assert!(load.result.wait().is_err());
    tab.finish_loading();
    assert!(tab.text.is_empty());
    assert!(vault.prepare_save(&tab).is_err());
    assert_eq!(fs::read(dir.path().join(name)).unwrap(), bytes);
}

#[test]
fn a_path_only_listing_makes_the_vault_usable_before_any_note_is_read() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("Notes")).unwrap();
    fs::create_dir_all(dir.path().join("Assets")).unwrap();
    fs::create_dir_all(dir.path().join("node_modules")).unwrap();
    fs::write(dir.path().join("Notes/Home.md"), "# Home\n\n[[Other]]\n").unwrap();
    fs::write(dir.path().join("Notes/Other.md"), "# Other\n\nbody\n").unwrap();
    fs::write(dir.path().join("Assets/diagram.png"), [0u8; 8]).unwrap();
    fs::write(dir.path().join("node_modules/ignored.md"), "ignored\n").unwrap();

    let listing = Vault::list_cancellable(dir.path(), false, || false).unwrap();
    assert_eq!(
        listing.notes,
        vec![
            PathBuf::from("Notes/Home.md"),
            PathBuf::from("Notes/Other.md")
        ]
    );
    assert_eq!(
        listing.attachments,
        vec![PathBuf::from("Assets/diagram.png")]
    );
    assert_eq!(
        listing.folders,
        vec![PathBuf::from("Assets"), PathBuf::from("Notes")]
    );
    assert_eq!(listing.first_note(), Some(PathBuf::from("Notes/Home.md")));

    // The listing vault carries paths and lookups only; no note text was read.
    let vault = Vault::from_listing(&listing);
    assert_eq!(vault.notes.len(), 2);
    assert!(vault.notes.iter().all(|note| note.text.is_empty()));
    assert_eq!(vault.indexed_text(Path::new("Notes/Other.md")), None);

    // Filename search and opening the active note work from the listing alone.
    let mut matcher =
        rustidian::search::FileMatcher::from_paths(&listing.notes, &listing.attachments);
    assert_eq!(
        matcher.rank("Other", 1),
        vec![PathBuf::from("Notes/Other.md")]
    );
    let tab = vault.open_tab(Path::new("Notes/Other.md")).unwrap();
    assert_eq!(tab.text, "# Other\n\nbody\n");

    // The full index keeps the listing's note order.
    let mut opened = Vault::open(dir.path()).unwrap();
    assert_eq!(opened.indexed_text(&tab.path), Some(tab.text.as_str()));
    let mut emptied = tab;
    emptied.text.clear();
    opened.save(&mut emptied).unwrap();
    assert_eq!(opened.indexed_text(&emptied.path), Some(""));
    let paths: Vec<PathBuf> = opened.notes.iter().map(|note| note.path.clone()).collect();
    assert_eq!(listing.notes, paths);
    assert!(listing.warnings.is_empty());
}

#[test]
fn parallel_index_reuses_unchanged_notes_and_keeps_the_sorted_order() {
    let dir = tempdir().unwrap();
    for group in ["Beta", "alpha", "Gamma"] {
        fs::create_dir(dir.path().join(group)).unwrap();
        for number in 0..24 {
            fs::write(
                dir.path().join(group).join(format!("Note{number:02}.md")),
                format!("# {group} {number}\n\nbody [[Home]]\n"),
            )
            .unwrap();
        }
    }
    fs::write(dir.path().join("Home.md"), "# Home\n").unwrap();
    let first = Vault::open(dir.path()).unwrap();
    assert_eq!(first.notes.len(), 73);

    let changed = dir.path().join("alpha/Note07.md");
    fs::write(&changed, "# alpha 7 changed\n").unwrap();
    let progress = rustidian::vault::IndexProgress::new();
    let second = Vault::open_with_snapshot_progress(
        dir.path(),
        false,
        &first.notes,
        || false,
        Some(&progress),
    )
    .unwrap();

    let first_paths: Vec<PathBuf> = first.notes.iter().map(|note| note.path.clone()).collect();
    let second_paths: Vec<PathBuf> = second.notes.iter().map(|note| note.path.clone()).collect();
    assert_eq!(
        first_paths, second_paths,
        "the parallel merge keeps the sorted order"
    );
    let mut expected = first_paths.clone();
    expected.sort_by_cached_key(|path| (path.to_string_lossy().to_lowercase(), path.clone()));
    assert_eq!(second_paths, expected);
    assert_eq!(progress.total(), 73);
    assert_eq!(progress.processed(), 73);

    for (before, after) in first.notes.iter().zip(second.notes.iter()) {
        if after.path == Path::new("alpha/Note07.md") {
            assert_eq!(after.text, "# alpha 7 changed\n");
            assert!(!after.shares_data(before));
        } else {
            assert!(
                after.shares_data(before),
                "{} was unchanged and must be reused",
                after.path.display()
            );
        }
    }
}

#[test]
fn cancelled_index_reports_cancellation_before_publishing_notes() {
    let dir = tempdir().unwrap();
    for number in 0..40 {
        fs::write(
            dir.path().join(format!("Note{number:02}.md")),
            format!("# Note {number}\n"),
        )
        .unwrap();
    }
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    let result = Vault::open_with_snapshot(dir.path(), false, &[], || {
        cancelled.load(std::sync::atomic::Ordering::Relaxed)
    });
    match result {
        Err(error) => assert_eq!(error, "Opening cancelled."),
        Ok(_) => panic!("a cancelled index must not publish a vault"),
    }
}

#[test]
fn parallel_index_with_four_workers_keeps_the_sorted_order() {
    let dir = tempdir().unwrap();
    for number in 0..120 {
        fs::write(
            dir.path().join(format!("Note{number:03}.md")),
            format!("# Note {number}\n\n[[Note000]]\n"),
        )
        .unwrap();
    }
    let single = Vault::open_with_workers(dir.path(), false, &[], || false, 1).unwrap();
    let four = Vault::open_with_workers(dir.path(), false, &[], || false, 4).unwrap();
    let single_paths: Vec<PathBuf> = single.notes.iter().map(|note| note.path.clone()).collect();
    let four_paths: Vec<PathBuf> = four.notes.iter().map(|note| note.path.clone()).collect();
    assert_eq!(single_paths, four_paths);
    assert_eq!(four.notes.len(), 120);
}

#[test]
fn cancelling_inside_the_worker_pool_does_not_publish_a_partial_index() {
    let dir = tempdir().unwrap();
    for number in 0..60 {
        fs::write(
            dir.path().join(format!("Note{number:02}.md")),
            format!("# Note {number}\n"),
        )
        .unwrap();
    }
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let cancelled = || calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 65;
    let result = Vault::open_with_workers(dir.path(), false, &[], cancelled, 4);
    match result {
        Err(error) => assert_eq!(error, "Opening cancelled."),
        Ok(_) => panic!("a cancellation observed inside the pool must not publish a partial index"),
    }
    assert!(
        calls.load(std::sync::atomic::Ordering::Relaxed) > 65,
        "the cancellation flipped after the walk, inside the pool"
    );
}

#[test]
fn a_worker_seeing_cancellation_blocks_publish_even_when_the_predicate_clears() {
    let dir = tempdir().unwrap();
    for number in 0..60 {
        fs::write(
            dir.path().join(format!("Note{number:02}.md")),
            format!("# Note {number}\n"),
        )
        .unwrap();
    }
    let calls = std::sync::atomic::AtomicUsize::new(0);
    // Calls 0..=60 are the walk entries and 61 is the post-walk check; the
    // first pool check gets call 62. Every later call, including the final
    // publish checks, returns false, so only the worker latch rejects it.
    let cancelled = || calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 62;
    let result = Vault::open_with_workers(dir.path(), false, &[], cancelled, 4);
    match result {
        Err(error) => assert_eq!(error, "Opening cancelled."),
        Ok(_) => panic!("a cancellation observed by a worker must not publish a partial index"),
    }
    assert!(
        calls.load(std::sync::atomic::Ordering::Relaxed) > 62,
        "the one-shot cancellation fired inside the worker pool"
    );
}

#[test]
fn listing_and_index_keep_the_same_order_for_case_colliding_names() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.md"), "# a\n").unwrap();
    fs::write(dir.path().join("A.md"), "# A\n").unwrap();
    if fs::read_dir(dir.path()).unwrap().count() < 2 {
        // Case-insensitive filesystem: both names are one file; nothing to order.
        return;
    }
    let listing = Vault::list_cancellable(dir.path(), false, || false).unwrap();
    let opened = Vault::open(dir.path()).unwrap();
    let paths: Vec<PathBuf> = opened.notes.iter().map(|note| note.path.clone()).collect();
    assert_eq!(listing.notes, paths);
    assert_eq!(listing.notes.len(), 2);
}
