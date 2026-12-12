use rustidian::vault::{Document, Vault, wiki_links};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;

#[test]
fn saves_distinguish_body_alias_and_file_changes_without_losing_links() {
    use rustidian::vault::SaveChange;

    fn write(vault: &mut Vault, document: &mut Document, text: &str) -> SaveChange {
        document.text = text.into();
        let pending = vault.prepare_save(document).unwrap();
        pending.write().unwrap();
        vault.commit_save(document, pending.text)
    }

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Home.md"), "").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut note = Document::new("A.md".into());
    let home = Path::new("Home.md");
    assert_eq!(write(&mut vault, &mut note, "[[Home]]"), SaveChange::Files);
    assert_eq!(vault.backlinks(home)[0].path, note.path);
    let revision = vault.revision();
    assert_eq!(write(&mut vault, &mut note, "سلام"), SaveChange::Content);
    assert_ne!(vault.revision(), revision);
    assert_eq!(vault.indexed_text(&note.path), Some("سلام"));
    assert_eq!(vault.indexed_text(home), Some(""));
    assert_eq!(vault.indexed_text(Path::new("Missing.md")), None);
    assert!(vault.backlinks(home).is_empty());
    assert_eq!(vault.resolve(home, "A").as_ref(), Some(&note.path));

    let alias = "---\naliases: [Orchid]\n---\n";
    assert_eq!(write(&mut vault, &mut note, alias), SaveChange::Aliases);
    let mut files = rustidian::search::FileMatcher::from_vault(&vault);
    assert_eq!(files.rank("Orchid", 1), [note.path.clone()]);
    assert_eq!(
        write(&mut vault, &mut note, &format!("{alias}[[Home]]")),
        SaveChange::Content
    );
    assert_eq!(vault.backlinks(home)[0].path, note.path);
    assert_eq!(write(&mut vault, &mut note, ""), SaveChange::Aliases);
    assert!(
        rustidian::search::FileMatcher::from_vault(&vault)
            .rank("Orchid", 1)
            .is_empty()
    );
}

/// Time the in-memory part of a completed save, excluding fixture setup and disk writes.
#[test]
#[ignore = "manual save scaling measurement"]
fn measure_note_commit_scaling() {
    let dir = tempdir().unwrap();
    let mut previous = 0;
    for size in [100, 10_000, 100_000] {
        for index in previous..size {
            fs::write(dir.path().join(format!("{index:06}.md")), "Original").unwrap();
        }
        previous = size;
        let mut vault = Vault::open(dir.path()).unwrap();
        assert_eq!(vault.notes.len(), size);
        let mut note = vault.read(&vault.notes.last().unwrap().path).unwrap();
        let mut samples = Vec::new();
        for index in 0..501 {
            let text = format!("# Entry {index}\n\nSee [[000001]].");
            let started = std::time::Instant::now();
            vault.commit_save(&mut note, text);
            samples.push(started.elapsed());
        }
        samples.sort_unstable();
        println!(
            "{size} notes, median {:?}, 95th percentile {:?}",
            samples[250], samples[475]
        );
        assert_eq!(vault.indexed_text(&note.path), note.saved_text());

        // Include the first lookup after each write. Alternating destinations
        // forces an actual edge change, with one result regardless of vault size.
        assert_eq!(vault.backlinks(Path::new("000001.md")).len(), 1);
        let mut linked = Vec::new();
        for index in 0..31 {
            let target = if index % 2 == 0 {
                "000002.md"
            } else {
                "000001.md"
            };
            let text = format!("# Entry {index}\n\nSee [[{target}]].");
            let started = std::time::Instant::now();
            vault.commit_save(&mut note, text);
            let sources = vault.backlinks(Path::new(target));
            linked.push(started.elapsed());
            assert_eq!(sources.len(), 1);
            assert_eq!(sources[0].path, note.path);
        }
        linked.sort_unstable();
        println!(
            "{size} notes with backlinks, median {:?}, 95th percentile {:?}",
            linked[15], linked[29]
        );
    }
}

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
fn saved_backlinks_match_a_fresh_scan_while_drafts_override_saved_occurrences() {
    fn sources(vault: &Vault, target: &Path) -> Vec<PathBuf> {
        vault
            .backlinks(target)
            .iter()
            .map(|note| note.path.clone())
            .collect()
    }

    let dir = tempdir().unwrap();
    let home = Path::new("Home.md");
    let other = Path::new("Other.md");
    let from = Path::new("B.md");
    for name in ["A.md", "B.md", "Z.md", "Home.md", "Other.md"] {
        fs::write(dir.path().join(name), "[[Home]]").unwrap();
    }
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut note = vault.read(from).unwrap();
    assert_eq!(sources(&vault, home).len(), 4);
    for text in [
        "[[Other]] [[Other]] [[B]]",
        "No links",
        "سلام 👋\r\n[[Home|first]] and [second](Home.md)\r\n![[Other]]",
        "Moved down\n\n[[Home]] and `[[Other]]`",
    ] {
        note.text = text.into();
        vault.save(&mut note).unwrap();
        let fresh = Vault::open(dir.path()).unwrap();
        for target in [home, other, from] {
            assert_eq!(sources(&vault, target), sources(&fresh, target));
            let occurrences = |v: &Vault| {
                v.backlink_mentions(target, &[])
                    .into_iter()
                    .map(|m| (m.path, m.range, m.line, m.link, m.before, m.after))
                    .collect::<Vec<_>>()
            };
            assert_eq!(occurrences(&vault), occurrences(&fresh));
        }
    }
    let draft = [(from, "یک\n[[Other]] [[Other|دو]]")];
    assert!(
        vault
            .backlink_mentions(home, &draft)
            .iter()
            .all(|m| m.path != from)
    );
    let mentions = vault.backlink_mentions(other, &draft);
    assert_eq!(mentions.len(), 2);
    assert_eq!(mentions[1].line, 2);
    assert_eq!(&draft[0].1[mentions[1].range.clone()], "[[Other|دو]]");
    assert!(vault.backlink_mentions(other, &[]).is_empty());
    assert_eq!(vault.backlink_mentions(home, &[])[1].line, 3);
}

#[test]
fn adding_an_attachment_resolves_existing_embeds_in_a_warm_index() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("Source.md"), "![[photo.png]]").unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let image = Path::new("photo.png");
    assert!(vault.backlinks(image).is_empty());
    vault
        .import_attachment_from(Path::new("Source.md"), image, b"image")
        .unwrap();
    assert_eq!(vault.backlinks(image)[0].path, Path::new("Source.md"));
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
