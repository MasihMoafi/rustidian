use rustidian::home_note::configured_path;
use std::path::Path;

#[test]
fn an_empty_home_note_is_disabled() {
    assert_eq!(configured_path("").unwrap(), None);
    assert_eq!(configured_path("  \t").unwrap(), None);
}

#[test]
fn home_note_paths_are_markdown_inside_the_vault() {
    assert_eq!(
        configured_path("Notes/Home dashboard").unwrap(),
        Some(Path::new("Notes/Home dashboard.md").to_owned())
    );
    assert_eq!(
        configured_path("Home.md").unwrap(),
        Some(Path::new("Home.md").to_owned())
    );
    assert_eq!(
        configured_path("یادداشت‌ها/خانه").unwrap(),
        Some(Path::new("یادداشت‌ها/خانه.md").to_owned())
    );
}

#[test]
fn unsafe_or_non_markdown_home_notes_are_rejected() {
    for value in [
        "../Outside",
        "/absolute",
        "Notes/../Outside",
        ".hidden/Home",
        "target/Home",
        "dist/Home",
        "Home.txt",
        "Home.",
    ] {
        assert!(configured_path(value).is_err(), "{value}");
    }
}
