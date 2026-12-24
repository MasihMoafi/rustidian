use chrono::{DateTime, FixedOffset};
use rustidian::{
    note_aids::{Config, Periodicity, moment_format},
    vault::Vault,
};
use std::{fs, path::Path};

fn clock() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-10-21T13:05:09.123+03:30").unwrap()
}

#[test]
fn date_formats_match_the_observed_obsidian_clock() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/obsidian-date-formats.json")).unwrap();
    assert_eq!(fixture["reference"], "1.13.7");
    let mut checked = 0;
    for sample in fixture["samples"].as_array().unwrap() {
        let now = DateTime::parse_from_rfc3339(sample["input"].as_str().unwrap()).unwrap();
        for format in sample["formats"].as_array().unwrap() {
            let pattern = format["pattern"].as_str().unwrap();
            assert_eq!(
                moment_format(now, pattern, "YYYY-MM-DD"),
                format["expected"].as_str().unwrap(),
                "{} / {pattern}",
                sample["input"]
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 50,
        "The reference matrix must not silently become empty"
    );
}

#[test]
fn template_expansion_preserves_unicode_crlf_and_unknown_variables() {
    let config = Config::default();
    let source = "# {{title}}\r\n{{date}} {{time}} {{time:YYYY/MM/DD}}\r\n{{content}} {{title:custom}} {{unclosed\n";
    assert_eq!(
        config.expand(source, "یادداشت {{date}}", clock()),
        "# یادداشت {{date}}\r\n2026-10-21 13:05 2026/10/21\r\n{{content}} {{title:custom}} {{unclosed\n"
    );
}

#[test]
fn daily_note_defaults_to_empty_and_never_replaces_an_existing_file() {
    let base = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let config = Config::default();
    let path = config.create_daily(&mut vault, clock()).unwrap();
    assert_eq!(path, Path::new("2026-10-21.md"));
    assert_eq!(fs::read(base.path().join(&path)).unwrap(), b"");
    fs::write(base.path().join(&path), "# Already written\nسلام\n").unwrap();
    assert_eq!(config.create_daily(&mut vault, clock()).unwrap(), path);
    assert_eq!(
        fs::read_to_string(base.path().join(&path)).unwrap(),
        "# Already written\nسلام\n"
    );
}

#[test]
fn daily_note_uses_custom_subfolders_and_the_template_without_rewriting_it() {
    let base = tempfile::tempdir().unwrap();
    fs::create_dir(base.path().join("Templates")).unwrap();
    let original = "# {{title}}\n\n{{date:dddd, MMMM Do}}\n\n- [ ] Review\n";
    fs::write(base.path().join("Templates/Daily.md"), original).unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    config.daily.folder = "یادداشت‌ها".into();
    config.daily.format = "YYYY/MMMM/YYYY-MMM-DD".into();
    config.daily.template = "Templates/Daily".into();
    let path = config.create_daily(&mut vault, clock()).unwrap();
    assert_eq!(path, Path::new("یادداشت‌ها/2026/October/2026-Oct-21.md"));
    assert_eq!(
        fs::read_to_string(base.path().join(&path)).unwrap(),
        "# 2026-Oct-21\n\nWednesday, October 21st\n\n- [ ] Review\n"
    );
    assert_eq!(
        fs::read_to_string(base.path().join("Templates/Daily.md")).unwrap(),
        original
    );
}

#[test]
fn missing_template_and_unsafe_names_cannot_create_a_daily_note() {
    let base = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    config.daily.folder = "Journal".into();
    config.daily.template = "Templates/Missing".into();
    assert!(config.create_daily(&mut vault, clock()).is_err());
    assert!(!base.path().join("Journal").exists());
    config.daily.template.clear();
    for name in [
        "../Outside",
        "/absolute",
        ".hidden",
        "target",
        "__pycache__",
    ] {
        config.daily.folder = name.into();
        assert!(config.create_daily(&mut vault, clock()).is_err(), "{name}");
    }
    config.daily.folder.clear();
    config.daily.format = "[../Outside]".into();
    assert!(config.create_daily(&mut vault, clock()).is_err());
}

#[test]
fn template_list_is_bounded_to_the_configured_folder() {
    let base = tempfile::tempdir().unwrap();
    for folder in ["Templates", "Templates/Nested", "Templates other"] {
        fs::create_dir_all(base.path().join(folder)).unwrap();
    }
    for path in [
        "Home.md",
        "Templates/One.md",
        "Templates/Nested/Two.md",
        "Templates other/Outside.md",
    ] {
        fs::write(base.path().join(path), "Template").unwrap();
    }
    let vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    assert!(config.template_paths(&vault).is_err());
    config.templates.folder = "Templates".into();
    assert_eq!(
        config.template_paths(&vault).unwrap(),
        vec![
            Path::new("Templates/Nested/Two.md").to_owned(),
            Path::new("Templates/One.md").to_owned()
        ]
    );
    config.templates.folder = "../Templates".into();
    assert!(config.template_paths(&vault).is_err());
}

#[test]
fn existing_obsidian_settings_are_imported_without_writing_to_the_vault() {
    let base = tempfile::tempdir().unwrap();
    fs::create_dir(base.path().join(".obsidian")).unwrap();
    let template = r#"{"folder":"Templates","dateFormat":"DD/MM/YYYY","timeFormat":"h:mm A"}"#;
    let daily = r#"{"folder":"Journal","format":"YYYY/MM/DD","template":"Templates/Daily","autorun":false}"#;
    let unique =
        r#"{"folder":"Unique","format":"[Pair-]YYYYMMDDHHmm","template":"Templates/Meeting.md"}"#;
    fs::write(base.path().join(".obsidian/templates.json"), template).unwrap();
    fs::write(base.path().join(".obsidian/daily-notes.json"), daily).unwrap();
    fs::write(base.path().join(".obsidian/zk-prefixer.json"), unique).unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    assert_eq!(config.templates.folder, "Templates");
    assert_eq!(config.daily.template, "Templates/Daily");
    assert_eq!(config.unique.folder, "Unique");
    assert_eq!(config.unique.format, "[Pair-]YYYYMMDDHHmm");
    assert_eq!(config.unique.template, "Templates/Meeting.md");
    assert_eq!(
        config.expand("{{date}} {{time}}", "Home", clock()),
        "21/10/2026 1:05 PM"
    );
    assert_eq!(
        fs::read_to_string(base.path().join(".obsidian/templates.json")).unwrap(),
        template
    );
    assert_eq!(
        fs::read_to_string(base.path().join(".obsidian/daily-notes.json")).unwrap(),
        daily
    );
    assert_eq!(
        fs::read_to_string(base.path().join(".obsidian/zk-prefixer.json")).unwrap(),
        unique
    );
    fs::write(base.path().join(".obsidian/templates.json"), "broken").unwrap();
    assert!(Config::from_obsidian(base.path()).is_err());
}

#[test]
fn independent_settings_failures_preserve_usable_templates_and_original_files() {
    for broken in ["daily-notes.json", "zk-prefixer.json"] {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir(base.path().join(".obsidian")).unwrap();
        fs::create_dir(base.path().join("Templates")).unwrap();
        let template_settings =
            br#"{"folder":"Templates","dateFormat":"DD/MM/YYYY","timeFormat":"HH:mm"}"#;
        let source = "# {{title}}\r\n{{date}} {{time}}\r\nیادداشت {{unknown}}\r\n";
        let files: [(&str, &[u8]); 4] = [
            (".obsidian/templates.json", template_settings),
            (
                ".obsidian/daily-notes.json",
                if broken == "daily-notes.json" {
                    b"{broken\r\n"
                } else {
                    b"{}\r\n"
                },
            ),
            (
                ".obsidian/zk-prefixer.json",
                if broken == "zk-prefixer.json" {
                    b"{broken\r\n"
                } else {
                    b"{}\r\n"
                },
            ),
            ("Templates/Meeting.md", source.as_bytes()),
        ];
        for (path, bytes) in files {
            fs::write(base.path().join(path), bytes).unwrap();
        }
        let (config, errors) = Config::from_obsidian_partial(base.path());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with(&format!("{broken}: ")), "{errors:?}");
        let vault = Vault::open(base.path()).unwrap();
        let paths = config.template_paths(&vault).unwrap();
        assert_eq!(paths, vec![Path::new("Templates/Meeting.md").to_owned()]);
        assert_eq!(
            config
                .render_template(&vault, &paths[0], "Meeting", clock())
                .unwrap(),
            "# Meeting\r\n21/10/2026 13:05\r\nیادداشت {{unknown}}\r\n"
        );
        for (path, bytes) in files {
            assert_eq!(fs::read(base.path().join(path)).unwrap(), bytes, "{path}");
        }
    }
}

#[test]
fn unique_notes_preserve_collisions_and_advance_the_clock_across_year_end() {
    let base = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let config = Config::default();
    let now = DateTime::parse_from_rfc3339("2026-12-31T23:59:09+03:30").unwrap();
    let first = config.create_unique(&mut vault, now).unwrap();
    assert_eq!(first, Path::new("202612312359.md"));
    fs::write(base.path().join(&first), "Keep the first note\n").unwrap();
    let second = config.create_unique(&mut vault, now).unwrap();
    assert_eq!(second, Path::new("202701010000.md"));
    assert_eq!(fs::read(base.path().join(&second)).unwrap(), b"");
    assert_eq!(
        fs::read_to_string(base.path().join(first)).unwrap(),
        "Keep the first note\n"
    );
}

#[test]
fn unique_notes_apply_a_template_and_reject_missing_folders_templates_and_constant_collisions() {
    let base = tempfile::tempdir().unwrap();
    fs::create_dir(base.path().join("Templates")).unwrap();
    let source = "# {{title}}\r\n{{date}} {{time}}\r\n{{content}}\r\n";
    fs::write(base.path().join("Templates/Unique.md"), source).unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    config.unique.folder = "یادداشت‌ها".into();
    config.unique.template = "Templates/Unique".into();
    config.unique.format = "[Pair-]YYYYMMDDHHmm".into();
    assert!(config.create_unique(&mut vault, clock()).is_err());
    assert!(!base.path().join("یادداشت‌ها").exists());
    fs::create_dir(base.path().join("یادداشت‌ها")).unwrap();
    let path = config.create_unique(&mut vault, clock()).unwrap();
    assert_eq!(path, Path::new("یادداشت‌ها/Pair-202610211305.md"));
    assert_eq!(
        fs::read_to_string(base.path().join(&path)).unwrap(),
        "# Pair-202610211305\r\n2026-10-21 13:05\r\n{{content}}\r\n"
    );
    config.unique.template = "Templates/Missing".into();
    assert!(config.create_unique(&mut vault, clock()).is_err());
    assert!(!base.path().join("یادداشت‌ها/Pair-202610211306.md").exists());
    assert_eq!(
        fs::read_to_string(base.path().join("Templates/Unique.md")).unwrap(),
        source
    );
    config.unique.template.clear();
    config.unique.format = "[Literal]".into();
    let literal = config.create_unique(&mut vault, clock()).unwrap();
    fs::write(base.path().join(&literal), "Keep literal\n").unwrap();
    assert!(
        config
            .create_unique(&mut vault, clock())
            .unwrap_err()
            .contains("Failed to generate")
    );
    assert_eq!(
        fs::read_to_string(base.path().join(literal)).unwrap(),
        "Keep literal\n"
    );
}

#[test]
fn unique_creation_rejects_hidden_traversal_and_linked_paths_without_writes() {
    let base = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    for folder in ["../Outside", "/absolute", "__pycache__", ".hidden"] {
        config.unique.folder = folder.into();
        assert!(
            config.create_unique(&mut vault, clock()).is_err(),
            "{folder}"
        );
    }
    config.unique.folder.clear();
    for pattern in [
        "[../Outside]",
        "[/absolute]",
        "[__pycache__/Hidden]",
        "[.hidden]",
    ] {
        config.unique.format = pattern.into();
        assert!(
            config.create_unique(&mut vault, clock()).is_err(),
            "{pattern}"
        );
    }
    assert!(fs::read_dir(base.path()).unwrap().next().is_none());
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), base.path().join("Linked")).unwrap();
        config.unique.folder = "Linked".into();
        config.unique.format = "YYYYMMDDHHmm".into();
        assert!(config.create_unique(&mut vault, clock()).is_err());
        assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    }
}

#[test]
fn concurrent_unique_creations_keep_two_distinct_files() {
    let base = tempfile::tempdir().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let root = base.path().to_owned();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut vault = Vault::open(&root).unwrap();
                barrier.wait();
                Config::default()
                    .create_unique(&mut vault, clock())
                    .unwrap()
            })
        })
        .collect();
    let created: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert_ne!(created[0], created[1]);
    for path in created {
        assert_eq!(fs::read(base.path().join(path)).unwrap(), b"");
    }
}

#[test]
fn random_note_selects_only_markdown_even_after_saving_text_documents() {
    use rustidian::{note_aids::random_note, vault::Document};
    let base = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    assert!(random_note(&vault).is_none());
    vault.save(&mut Document::new("Plain.txt".into())).unwrap();
    assert!(random_note(&vault).is_none());
    let mut note = Document::new("Only.md".into());
    note.text = "Do not change this\r\nسلام\r\n".into();
    vault.save(&mut note).unwrap();
    fastrand::seed(7);
    for _ in 0..32 {
        assert_eq!(random_note(&vault).as_deref(), Some(Path::new("Only.md")));
    }
    assert_eq!(
        fs::read_to_string(base.path().join("Only.md")).unwrap(),
        note.text
    );
    assert_eq!(fs::read(base.path().join("Plain.txt")).unwrap(), b"");
}

#[test]
fn unique_links_skip_existing_ids_and_ignore_creation_only_settings_without_creating_files() {
    let base = tempfile::tempdir().unwrap();
    let vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    config.unique.folder = "IDs".into();
    config.unique.template = "Missing template".into();
    assert_eq!(
        config.unique_link(&vault, clock()).unwrap(),
        "[[202610211305]]"
    );
    assert!(fs::read_dir(base.path()).unwrap().next().is_none());
    fs::create_dir(base.path().join("IDs")).unwrap();
    fs::write(base.path().join("IDs/202610211305.md"), "Keep original\n").unwrap();
    assert_eq!(
        config.unique_link(&vault, clock()).unwrap(),
        "[[202610211306]]"
    );
    assert_eq!(fs::read_dir(base.path().join("IDs")).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(base.path().join("IDs/202610211305.md")).unwrap(),
        "Keep original\n"
    );
    config.unique.format = "[Literal]".into();
    fs::write(base.path().join("IDs/Literal.md"), "Keep literal\n").unwrap();
    assert!(config.unique_link(&vault, clock()).is_err());
    assert_eq!(
        fs::read_to_string(base.path().join("IDs/Literal.md")).unwrap(),
        "Keep literal\n"
    );
}

#[cfg(unix)]
#[test]
fn linked_settings_and_template_folders_cannot_read_outside_the_vault() {
    use std::os::unix::fs::symlink;
    let base = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("Secret.md"), "Private").unwrap();
    symlink(outside.path(), base.path().join(".obsidian")).unwrap();
    assert!(Config::from_obsidian(base.path()).is_err());
    symlink(outside.path(), base.path().join("Templates")).unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    let mut config = Config::default();
    config.templates.folder = "Templates".into();
    assert!(config.template_paths(&vault).is_err());
    config.daily.template = "Templates/Secret".into();
    assert!(config.create_daily(&mut vault, clock()).is_err());
    assert!(!base.path().join("2026-10-21.md").exists());
    assert_eq!(
        fs::read_to_string(outside.path().join("Secret.md")).unwrap(),
        "Private"
    );
}

#[test]
fn a_link_to_a_missing_day_in_the_daily_folder_names_that_day() {
    let mut config = Config::default();
    config.daily.folder = "Journal".into();
    config.daily.format = "YYYY-MM-DD".into();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 14);
    let dash = Path::new("planning-dashboard.md");
    assert_eq!(config.linked_daily_date(dash, "Journal/2026-11-14.md"), day);
    assert_eq!(config.linked_daily_date(dash, "2026-11-14"), day);
    assert_eq!(
        config.linked_daily_date(Path::new("Journal/2026-11-13.md"), "2026-11-14.md"),
        day
    );
    assert_eq!(config.linked_daily_date(dash, "Other/2026-11-14.md"), None);
    assert_eq!(config.linked_daily_date(dash, "Journal/Ideas.md"), None);
    assert_eq!(
        config.linked_daily_date(dash, "Journal/2026-13-40.md"),
        None
    );
}

/// 7 Nov: a window on a vault without daily notes opened an empty note of its own; today's
/// note comes from the vault that has them, from its template, and is never rewritten.
#[test]
fn today_in_another_vault_uses_that_vaults_folder_and_template() {
    let main = tempfile::tempdir().unwrap();
    fs::create_dir_all(main.path().join(".obsidian")).unwrap();
    fs::create_dir_all(main.path().join("Templates")).unwrap();
    fs::write(
        main.path().join(".obsidian/daily-notes.json"),
        r#"{"folder":"Journal","format":"YYYY-MM-DD","template":"Templates/Daily"}"#,
    )
    .unwrap();
    fs::write(
        main.path().join("Templates/Daily.md"),
        "# {{title}}\n\nReview priorities.\n",
    )
    .unwrap();
    let other = tempfile::tempdir().unwrap();
    assert!(Config::has_daily_setup(main.path()));
    assert!(!Config::has_daily_setup(other.path()));

    let file = Config::daily_in(main.path(), clock()).unwrap();
    assert_eq!(file, main.path().join("Journal/2026-10-21.md"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# 2026-10-21\n\nReview priorities.\n"
    );
    fs::write(&file, "my plan\n").unwrap();
    assert_eq!(Config::daily_in(main.path(), clock()).unwrap(), file);
    assert_eq!(fs::read_to_string(&file).unwrap(), "my plan\n");
    assert!(fs::read_dir(other.path()).unwrap().next().is_none());
}

#[test]
fn native_daily_preferences_take_precedence_without_an_obsidian_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::default();
    assert!(!config.uses_daily_setup(dir.path()));
    config.daily.folder = "Journal".into();
    assert!(config.uses_daily_setup(dir.path()));
    config.daily.folder.clear();
    config.daily.template = "Agenda".into();
    assert!(config.uses_daily_setup(dir.path()));
}

#[test]
fn cross_vault_daily_creation_keeps_an_occupied_directory_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("2026-10-21.md");
    fs::create_dir(&path).unwrap();
    assert!(Config::daily_in(dir.path(), clock()).is_err());
    assert!(path.is_dir());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn periodic_notes_read_plugin_settings_and_resolve_plugin_default_formats() {
    let base = tempfile::tempdir().unwrap();
    fs::create_dir_all(base.path().join(".obsidian/plugins/periodic-notes")).unwrap();
    fs::write(
        base.path().join(".obsidian/plugins/periodic-notes/data.json"),
        r#"{
            "showGettingStartedBanner": false,
            "daily": {"format": "YYYY-MM-DD", "template": "90 Templates/Daily Note Template.md", "folder": "60 Periodic Notes/Daily", "enabled": true},
            "weekly": {"format": "", "template": "90 Templates/Weekly Note Template.md", "folder": "60 Periodic Notes/Weekly", "enabled": true},
            "monthly": {"format": "", "template": "90 Templates/Monthly Note Template.md", "folder": "60 Periodic Notes/Monthly", "enabled": true},
            "quarterly": {"format": "", "template": "90 Templates/Quarterly Note Template.md", "folder": "60 Periodic Notes/Quarterly", "enabled": true},
            "yearly": {"format": "", "template": "90 Templates/Yearly Note Template.md", "folder": "60 Periodic Notes/Yearly", "enabled": true}
        }"#,
    )
    .unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    let expected = [
        (
            Periodicity::Weekly,
            "gggg-[W]ww",
            "60 Periodic Notes/Weekly/2026-W43.md",
        ),
        (
            Periodicity::Monthly,
            "YYYY-MM",
            "60 Periodic Notes/Monthly/2026-10.md",
        ),
        (
            Periodicity::Quarterly,
            "YYYY-[Q]Q",
            "60 Periodic Notes/Quarterly/2026-Q4.md",
        ),
        (
            Periodicity::Yearly,
            "YYYY",
            "60 Periodic Notes/Yearly/2026.md",
        ),
    ];
    for (periodicity, format, path) in expected {
        let settings = config.periodic_settings(periodicity);
        assert!(settings.enabled, "{periodicity:?}");
        assert_eq!(settings.format, format, "{periodicity:?}");
        assert_eq!(
            config.periodic_path(periodicity, clock()).unwrap(),
            Path::new(path),
            "{periodicity:?}"
        );
    }
    // The Sunday before New Year belongs to the next week-year, as Moment's gggg names it.
    let sunday = DateTime::parse_from_rfc3339("2026-12-27T09:00:00+01:00").unwrap();
    assert_eq!(
        config.periodic_path(Periodicity::Weekly, sunday).unwrap(),
        Path::new("60 Periodic Notes/Weekly/2027-W01.md")
    );
    // A date inside the same week keeps that week's name.
    let saturday = DateTime::parse_from_rfc3339("2026-12-26T23:00:00+01:00").unwrap();
    assert_eq!(
        config.periodic_path(Periodicity::Weekly, saturday).unwrap(),
        Path::new("60 Periodic Notes/Weekly/2026-W52.md")
    );
}

#[test]
fn periodic_notes_non_default_fixture_config_drives_paths_and_creation() {
    let base = tempfile::tempdir().unwrap();
    fs::create_dir_all(base.path().join(".obsidian/plugins/periodic-notes")).unwrap();
    fs::create_dir_all(base.path().join("Templates")).unwrap();
    fs::write(
        base.path().join("Templates/Week.md"),
        "# {{title}}\n\n{{date}}\n",
    )
    .unwrap();
    fs::write(base.path().join("Templates/Month.md"), "Month {{title}}\n").unwrap();
    fs::write(
        base.path().join("Templates/Quarter.md"),
        "Quarter {{title}}\n",
    )
    .unwrap();
    fs::write(base.path().join("Templates/Year.md"), "Year {{title}}\n").unwrap();
    fs::write(
        base.path().join(".obsidian/plugins/periodic-notes/data.json"),
        r#"{
            "weekly": {"format": "[Plan] YYYY-[W]ww", "template": "Templates/Week.md", "folder": "Custom/Week", "enabled": true},
            "monthly": {"format": "YYYY.MM", "template": "Templates/Month.md", "folder": "Custom/Month", "enabled": true},
            "quarterly": {"format": "[Q]Q-YYYY", "template": "Templates/Quarter.md", "folder": "Custom/Quarter", "enabled": true},
            "yearly": {"format": "[Year] YYYY", "template": "Templates/Year.md", "folder": "Custom/Year", "enabled": false}
        }"#,
    )
    .unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    let settings = config.periodic_settings(Periodicity::Weekly);
    assert_eq!(settings.format, "[Plan] YYYY-[W]ww");
    assert_eq!(settings.folder, "Custom/Week");
    assert_eq!(settings.template, "Templates/Week.md");
    let mut vault = Vault::open(base.path()).unwrap();
    let weekly = config
        .create_periodic(&mut vault, Periodicity::Weekly, clock())
        .unwrap();
    assert_eq!(weekly, Path::new("Custom/Week/Plan 2026-W43.md"));
    assert_eq!(
        fs::read_to_string(base.path().join(&weekly)).unwrap(),
        "# Plan 2026-W43\n\n2026-10-21\n"
    );
    fs::write(base.path().join(&weekly), "Keep my notes\n").unwrap();
    assert_eq!(
        config
            .create_periodic(&mut vault, Periodicity::Weekly, clock())
            .unwrap(),
        weekly
    );
    assert_eq!(
        fs::read_to_string(base.path().join(&weekly)).unwrap(),
        "Keep my notes\n"
    );
    let monthly = config
        .create_periodic(&mut vault, Periodicity::Monthly, clock())
        .unwrap();
    assert_eq!(monthly, Path::new("Custom/Month/2026.10.md"));
    assert_eq!(
        fs::read_to_string(base.path().join(&monthly)).unwrap(),
        "Month 2026.10\n"
    );
    let quarterly = config
        .create_periodic(&mut vault, Periodicity::Quarterly, clock())
        .unwrap();
    assert_eq!(quarterly, Path::new("Custom/Quarter/Q4-2026.md"));
    assert_eq!(
        fs::read_to_string(base.path().join(&quarterly)).unwrap(),
        "Quarter Q4-2026\n"
    );
    assert!(
        config
            .create_periodic(&mut vault, Periodicity::Yearly, clock())
            .is_err()
    );
    assert!(!base.path().join("Custom/Year").exists());
}

#[test]
fn periodic_notes_missing_broken_and_unsafe_settings_never_create_files() {
    let base = tempfile::tempdir().unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    for periodicity in Periodicity::ALL {
        assert!(!config.periodic_settings(periodicity).enabled);
        assert!(config.periodic_path(periodicity, clock()).is_err());
    }
    fs::create_dir_all(base.path().join(".obsidian/plugins/periodic-notes")).unwrap();
    fs::write(
        base.path().join(".obsidian/daily-notes.json"),
        r#"{"folder":"Journal","format":"YYYY-MM-DD"}"#,
    )
    .unwrap();
    fs::write(
        base.path()
            .join(".obsidian/plugins/periodic-notes/data.json"),
        "{broken",
    )
    .unwrap();
    assert!(Config::from_obsidian(base.path()).is_err());
    let (config, errors) = Config::from_obsidian_partial(base.path());
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("periodic-notes: "), "{errors:?}");
    assert_eq!(config.daily.folder, "Journal");
    fs::write(
        base.path()
            .join(".obsidian/plugins/periodic-notes/data.json"),
        r#"{"weekly":{"enabled":true,"folder":"../Outside","template":"Templates/Missing"}}"#,
    )
    .unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    let mut vault = Vault::open(base.path()).unwrap();
    assert!(
        config
            .create_periodic(&mut vault, Periodicity::Weekly, clock())
            .is_err()
    );
    fs::write(
        base.path()
            .join(".obsidian/plugins/periodic-notes/data.json"),
        r#"{"weekly":{"enabled":true,"folder":"Journal","template":"Templates/Missing"}}"#,
    )
    .unwrap();
    let config = Config::from_obsidian(base.path()).unwrap();
    assert!(
        config
            .create_periodic(&mut vault, Periodicity::Weekly, clock())
            .is_err()
    );
    assert!(!base.path().join("Journal").exists());
}

#[cfg(unix)]
#[test]
fn linked_periodic_notes_plugin_folder_cannot_read_outside_the_vault() {
    use std::os::unix::fs::symlink;
    let base = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(base.path().join(".obsidian/plugins")).unwrap();
    fs::create_dir_all(outside.path().join("periodic-notes")).unwrap();
    fs::write(
        outside.path().join("periodic-notes/data.json"),
        r#"{"weekly":{"enabled":true,"folder":"Journal","format":"gggg-[W]ww"}}"#,
    )
    .unwrap();
    symlink(
        outside.path().join("periodic-notes"),
        base.path().join(".obsidian/plugins/periodic-notes"),
    )
    .unwrap();
    assert!(Config::from_obsidian(base.path()).is_err());
    let (config, errors) = Config::from_obsidian_partial(base.path());
    assert_eq!(errors.len(), 1);
    assert!(!config.periodic_settings(Periodicity::Weekly).enabled);
}
