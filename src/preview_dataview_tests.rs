//! Exercise Dataview TABLE rendering through the Reading renderer.
use chrono::{Datelike, NaiveDate};
use eframe::egui;
use egui_commonmark::CommonMarkCache;
use rustidian::vault::Vault;
use rustidian::{tab::Tab, vault::Document};
use std::fs;

fn document(path: &str, text: &str) -> Document {
    let mut document = Document::new(path.into());
    document.text = text.into();
    document
}

fn text_shapes(shape: &egui::Shape, result: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => result.push((
            text.galley.job.text.clone(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        egui::Shape::Vec(children) => {
            for child in children {
                text_shapes(child, result);
            }
        }
        _ => {}
    }
}

fn frame(
    ctx: &egui::Context,
    tab: &mut Tab,
    vault: &Vault,
    events: Vec<egui::Event>,
) -> (Vec<(String, egui::Rect)>, Option<String>) {
    let mut cache = CommonMarkCache::default();
    let mut follow = None;
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 900.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            follow = super::show(ui, &mut cache, tab, None, Some(vault));
        },
    );
    let mut result = Vec::new();
    for shape in &output.shapes {
        text_shapes(&shape.shape, &mut result);
    }
    output.drop_without_applying_deltas();
    (result, follow)
}

fn render(source: &str) -> (egui::Context, TempVault, Tab, Vec<(String, egui::Rect)>) {
    let (temp, vault, today) = fixture();
    let _ = today;
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut tab = Tab::new(document(
        "10 Dashboards/Dashboard.md",
        &format!("Intro.\n\n```dataview\n{source}\n```\n"),
    ));
    let (rendered, _) = frame(&ctx, &mut tab, &vault, vec![]);
    (ctx, TempVault { temp, vault }, tab, rendered)
}

struct TempVault {
    temp: tempfile::TempDir,
    vault: Vault,
}

fn texts(rendered: &[(String, egui::Rect)]) -> Vec<&str> {
    rendered.iter().map(|(text, _)| text.as_str()).collect()
}

fn row_order(rendered: &[(String, egui::Rect)], labels: &[&str]) -> Vec<String> {
    let mut found: Vec<(f32, String)> = Vec::new();
    for label in labels {
        let rect = rendered
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("missing rendered cell {label}: {:?}", texts(rendered)))
            .1;
        found.push((rect.top(), (*label).to_owned()));
    }
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    found.into_iter().map(|(_, label)| label).collect()
}

fn day(offset: i64) -> String {
    (chrono::Local::now().date_naive() + chrono::Duration::days(offset))
        .format("%Y-%m-%d")
        .to_string()
}

fn fixture() -> (tempfile::TempDir, Vault, NaiveDate) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let write = |path: &str, text: &str| {
        let full = root.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, text).unwrap();
    };
    write(
        "25 Tasks/Alpha.md",
        &format!(
            "---\nstatus: in_progress\npriority: 1\ndue_date: \"{}\"\nplanned_date: \"{}\"\ncategory: work\nassignee: bborbe\ndefer_date: \"{}\"\n---\nBody\n",
            day(-1),
            day(0),
            day(-10),
        ),
    );
    write(
        "25 Tasks/Beta.md",
        "---\nstatus: next\npriority: 2\ncategory: home\nassignee: bborbe\n---\nBody\n",
    );
    write(
        "25 Tasks/Gamma.md",
        &format!(
            "---\nstatus: hold\npriority: 3\ndefer_date: \"{}\"\ncategory: work\nassignee: bborbe\n---\nBody\n",
            day(5),
        ),
    );
    write(
        "25 Tasks/Delta.md",
        "---\nstatus: completed\npriority: 4\nassignee: bborbe\n---\nBody\n",
    );
    write(
        "25 Tasks/Other.md",
        "---\nstatus: in_progress\npriority: 1\nassignee: someone-else\n---\nBody\n",
    );
    write(
        "24 Goals/Goal One.md",
        "---\nstatus: in_progress\npriority: 1\nobjectives:\n    - '[[Obj One]]'\nthemes:\n    - '[[Administration]]'\n---\nBody\n",
    );
    write(
        "24 Goals/Goal Two.md",
        &format!(
            "---\nstatus: hold\npriority: 2\ndefer_date: \"{}\"\nthemes:\n    - '[[Other]]'\n---\nBody\n",
            day(2),
        ),
    );
    write(
        "24 Goals/Goal Three.md",
        "---\nstatus: todo\npriority: 3\nobjectives:\n    - '[[Obj Two]]'\n---\nBody\n",
    );
    write(
        "22 Objectives/Obj One.md",
        "---\nstatus: in_progress\npriority: 2\nvision: \"[[Vision One]]\"\n---\nBody\n",
    );
    write(
        "50 Knowledge Base/Computer One.md",
        "---\ntype: computer\nrole: server\nhostname: box1\n---\nBody\n",
    );
    write(
        "50 Knowledge Base/Other Note.md",
        "---\ntype: note\n---\nBody\n",
    );
    write(
        "71 Inventory/Office Equipment.md",
        "---\npage_type: hub\ncategory: Inventory\n---\nCategory MOC for office equipment.\n",
    );
    write(
        "71 Inventory/Item A.md",
        &format!(
            "---\nstatus: owned\ntype: Laptop\ncategory: Electronics\npurchase_price: 500\nestimated_value: \"600 EUR\"\ncondition: good\npurchase_date: \"{}\"\n---\nRelated: [[Office Equipment]]\n",
            day(-5),
        ),
    );
    write(
        "71 Inventory/Item B.md",
        &format!(
            "---\nstatus: owned\ntype: Chair\ncategory: Furniture\npurchase_price: 200\npurchase_date: \"{}\"\n---\nBody\n",
            day(-60),
        ),
    );
    write(
        "71 Inventory/Item C.md",
        "---\nstatus: sold\ntype: Monitor\npurchase_price: 300\nsale_price: 250\nsale_date: \"2026-11-01\"\n---\nBody\n",
    );
    let vault = Vault::open(root).unwrap();
    (temp, vault, chrono::Local::now().date_naive())
}

#[test]
fn dataview_table_without_id_renders_headers_rows_and_file_links() {
    let query = "TABLE WITHOUT ID\n  file.link as \"Task\",\n  status as \"Status\",\n  priority as \"Priority\",\n  due_date as \"Due\",\n  planned_date as \"Planned\",\n  category as \"Category\"\nFROM \"25 Tasks\"\nWHERE status != \"completed\" AND status != \"aborted\"\n  AND (assignee = \"bborbe\" OR !assignee)\n  AND (!defer_date OR defer_date <= date(today))\n  AND ((due_date AND due_date <= date(today)) OR (planned_date AND planned_date <= date(today)))\nSORT due_date ASC, priority ASC, planned_date ASC";
    let (ctx, TempVault { temp: _temp, vault }, mut tab, rendered) = render(query);
    let rendered_texts = texts(&rendered);
    for header in ["Task", "Status", "Priority", "Due", "Planned", "Category"] {
        assert!(
            rendered_texts.contains(&header),
            "header {header} missing: {rendered_texts:?}"
        );
    }
    for value in ["Alpha", "in_progress", "work", &day(-1), &day(0)] {
        assert!(
            rendered_texts.iter().any(|text| text == &value),
            "cell {value} missing: {rendered_texts:?}"
        );
    }
    assert!(
        !rendered_texts
            .iter()
            .any(|text| text.contains("TABLE WITHOUT ID")),
        "raw query source must not render: {rendered_texts:?}"
    );
    assert!(
        !rendered_texts.iter().any(|text| *text == "Beta"),
        "future/undated rows stay out: {rendered_texts:?}"
    );
    let alpha = rendered
        .iter()
        .find(|(text, _)| text == "Alpha")
        .expect("the file.link cell renders the note title")
        .1
        .center();
    let mut follow = None;
    for events in [
        vec![egui::Event::PointerMoved(alpha)],
        vec![egui::Event::PointerButton {
            pos: alpha,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerButton {
            pos: alpha,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        let (_, clicked) = frame(&ctx, &mut tab, &vault, events);
        if clicked.is_some() {
            follow = clicked;
        }
    }
    assert_eq!(follow.as_deref(), Some("25 Tasks/Alpha.md"));
}

#[test]
fn dataview_table_with_id_adds_the_implicit_file_column_and_raw_headers() {
    let query = "TABLE\n  role as \"Role\",\n  hostname as \"Hostname\"\nFROM \"50 Knowledge Base\"\nWHERE type = \"computer\"\nSORT file.name ASC";
    let (_ctx, _vault, _tab, rendered) = render(query);
    let rendered_texts = texts(&rendered);
    for value in ["File", "Role", "Hostname", "Computer One", "server", "box1"] {
        assert!(
            rendered_texts.contains(&value),
            "expected {value}: {rendered_texts:?}"
        );
    }
    assert!(
        !rendered_texts.iter().any(|text| *text == "Other Note"),
        "WHERE type = \"computer\" excludes other notes: {rendered_texts:?}"
    );

    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE status, priority FROM \"25 Tasks\" WHERE assignee = \"bborbe\" SORT priority ASC",
    );
    let rendered_texts = texts(&rendered);
    for value in [
        "File", "status", "priority", "Alpha", "Beta", "Gamma", "Delta",
    ] {
        assert!(
            rendered_texts.contains(&value),
            "expected {value}: {rendered_texts:?}"
        );
    }
    assert!(
        !rendered_texts.iter().any(|text| *text == "Other"),
        "assignee filter excludes other owners: {rendered_texts:?}"
    );
}

#[test]
fn dataview_choice_filter_flat_list_and_contains_render_cell_values() {
    let query = "TABLE WITHOUT ID\n  file.link as \"Goal\",\n  choice(status = \"hold\", \"hold\", defer_date) as \"Until\",\n  filter(flat(list(objectives, themes)), (x) => x) as \"Linked To\"\nFROM \"24 Goals\"\nSORT priority ASC";
    let (_ctx, _vault, _tab, rendered) = render(query);
    let rendered_texts = texts(&rendered);
    for value in [
        "Goal One",
        "Goal Two",
        "Goal Three",
        "Obj One, Administration",
        "Other",
        "Obj Two",
        "hold",
    ] {
        assert!(
            rendered_texts.contains(&value),
            "expected {value}: {rendered_texts:?}"
        );
    }
    // `choice(status = "hold", "hold", defer_date)` yields `hold` only for the held goal.
    assert_eq!(
        rendered_texts
            .iter()
            .filter(|text| **text == "hold")
            .count(),
        1
    );

    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Goal\"\nFROM \"24 Goals\"\nWHERE contains(string(themes), \"Administration\")\nSORT file.name ASC",
    );
    let rendered_texts = texts(&rendered);
    assert!(rendered_texts.contains(&"Goal One"), "{rendered_texts:?}");
    assert!(
        !rendered_texts.iter().any(|text| *text == "Goal Two"),
        "contains(string(themes), \"Administration\") excludes other themes: {rendered_texts:?}"
    );
}

#[test]
fn dataview_from_folder_or_and_wikilink_sources_select_notes() {
    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Note\"\nFROM \"25 Tasks\" OR \"24 Goals\"\nWHERE status = \"hold\"\nSORT file.name ASC",
    );
    let rendered_texts = texts(&rendered);
    assert!(rendered_texts.contains(&"Gamma"), "{rendered_texts:?}");
    assert!(rendered_texts.contains(&"Goal Two"), "{rendered_texts:?}");
    assert!(
        !rendered_texts.iter().any(|text| *text == "Alpha"),
        "status = \"hold\" excludes in-progress tasks: {rendered_texts:?}"
    );

    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE\n  type as Type,\n  purchase_price as \"Purchase Price\"\nFROM [[Office Equipment]]\nSORT purchase_price DESC",
    );
    let rendered_texts = texts(&rendered);
    for value in ["Item A", "Laptop", "500", "Office Equipment"] {
        assert!(
            rendered_texts.contains(&value),
            "expected {value}: {rendered_texts:?}"
        );
    }
    assert!(
        !rendered_texts.iter().any(|text| *text == "Item B"),
        "notes outside the link source stay out: {rendered_texts:?}"
    );
    assert_eq!(
        row_order(&rendered, &["Item A", "Office Equipment"]),
        ["Item A", "Office Equipment"],
        "SORT purchase_price DESC puts the priced note before the null"
    );
}

#[test]
fn dataview_where_date_today_and_duration_arithmetic_filter_rows() {
    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Item\",\n  purchase_date as \"Purchase Date\"\nFROM \"71 Inventory\"\nWHERE status = \"owned\" AND purchase_date >= date(today) - dur(30 days)\nSORT purchase_date DESC",
    );
    let rendered_texts = texts(&rendered);
    assert!(rendered_texts.contains(&"Item A"), "{rendered_texts:?}");
    assert!(
        !rendered_texts.iter().any(|text| *text == "Item B"),
        "purchases older than dur(30 days) stay out: {rendered_texts:?}"
    );
    assert!(
        !rendered_texts.iter().any(|text| *text == "Item C"),
        "sold items stay out: {rendered_texts:?}"
    );

    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Task\"\nFROM \"25 Tasks\"\nWHERE defer_date AND defer_date > date(today)\nSORT file.name ASC",
    );
    let rendered_texts = texts(&rendered);
    assert!(rendered_texts.contains(&"Gamma"), "{rendered_texts:?}");
    assert!(
        !rendered_texts.iter().any(|text| *text == "Alpha"),
        "past defer dates stay out: {rendered_texts:?}"
    );
}

#[test]
fn dataview_sort_orders_rows_by_multiple_keys_with_directions() {
    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Task\",\n  category as \"Category\",\n  priority as \"Priority\"\nFROM \"25 Tasks\"\nWHERE assignee = \"bborbe\"\nSORT category ASC, priority DESC",
    );
    assert_eq!(
        row_order(&rendered, &["Beta", "Gamma", "Alpha", "Delta"]),
        ["Beta", "Gamma", "Alpha", "Delta"],
        "category ASC then priority DESC, with a missing category last"
    );
}

#[test]
fn dataview_file_ctime_and_dateformat_render_a_formatted_date() {
    let today = chrono::Local::now().date_naive();
    let expected = format!(
        "{:04}-{:02}-{:02}",
        today.year(),
        today.month(),
        today.day()
    );
    let (_ctx, _vault, _tab, rendered) = render(
        "TABLE WITHOUT ID\n  file.link as \"Note\",\n  file.name as \"Name\",\n  dateformat(file.ctime, \"yyyy-MM-dd\") as \"Created\"\nFROM \"25 Tasks\"\nWHERE file.name = \"Beta\"\nSORT file.name ASC",
    );
    let rendered_texts = texts(&rendered);
    for value in ["Beta", expected.as_str()] {
        assert!(
            rendered_texts.contains(&value),
            "expected {value}: {rendered_texts:?}"
        );
    }
}

#[test]
fn dataview_unsupported_queries_render_an_explicit_notice() {
    for source in [
        "LIST FROM \"25 Tasks\"",
        "TASK FROM \"25 Tasks\"",
        "CALENDAR FROM \"25 Tasks\"",
        "TABLE status FROM \"25 Tasks\" GROUP BY status",
        "TABLE status FROM \"25 Tasks\" FLATTEN status AS s",
        "TABLE status FROM \"25 Tasks\" LIMIT 5",
    ] {
        let (_ctx, _vault, _tab, rendered) = render(source);
        let rendered_texts = texts(&rendered);
        assert!(
            rendered_texts
                .iter()
                .any(|text| text.contains("Dataview query not supported")),
            "{source}: unsupported notice missing: {rendered_texts:?}"
        );
        assert!(
            !rendered_texts
                .iter()
                .any(|text| text.contains("FROM \"25 Tasks\"")),
            "{source}: raw query source must not render: {rendered_texts:?}"
        );
    }
}

#[test]
fn dataviewjs_block_renders_an_explicit_notice() {
    let (temp, vault, _today) = fixture();
    let _temp = temp;
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut tab = Tab::new(document(
        "10 Dashboards/Dashboard.md",
        "Intro.\n\n```dataviewjs\ndv.list(vault.pages)\n```\n",
    ));
    let (rendered, _) = frame(&ctx, &mut tab, &vault, vec![]);
    let rendered_texts = texts(&rendered);
    assert!(
        rendered_texts
            .iter()
            .any(|text| text.contains("dataviewjs is not supported")),
        "unsupported notice missing: {rendered_texts:?}"
    );
    assert!(
        !rendered_texts.iter().any(|text| text.contains("dv.list")),
        "raw dataviewjs source must not render: {rendered_texts:?}"
    );
}
