//! Vault index benchmarks on a seeded generated fixture.
//!
//! Two fixture classes: the standard class (a few thousand notes) and the
//! large class (the 39,000-note private-agent scale). Fixture creation warms
//! the page cache, so the rebuild cases below measure warm-cache rebuilds;
//! the cold-start numbers come from the app's `RUSTIDIAN_PHASE_LOG` run.
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    notes: usize,
    bytes: usize,
}

/// Generate a deterministic vault: folder depth/fan-out, file-size
/// distribution, tag/alias density and notes without frontmatter.
fn fixture(notes: usize) -> Fixture {
    let dir = tempfile::tempdir().expect("temporary fixture directory");
    let root = dir.path().join("Vault");
    std::fs::create_dir_all(&root).expect("fixture root");
    let mut rng = fastrand::Rng::with_seed(0x5eed_2026);
    let folders: Vec<PathBuf> = (0..150)
        .map(|group| {
            let top = match group % 5 {
                0 => "10 Projects",
                1 => "20 Areas",
                2 => "25 Tasks",
                3 => "60 Notes",
                _ => "70 Archive",
            };
            let depth = 1 + group % 3;
            let mut folder = PathBuf::from(top);
            for level in 1..depth {
                folder.push(format!("Group{group:03}/Level{level}"));
            }
            folder
        })
        .collect();
    for folder in &folders {
        std::fs::create_dir_all(root.join(folder)).expect("fixture folder");
    }
    let mut bytes = 0usize;
    for number in 0..notes {
        let folder = &folders[number % folders.len()];
        // Mixed case so the lowercased path sort has work to do.
        let name = match number % 7 {
            0 => format!("Note{number:05}.md"),
            1 => format!("note-{number:05}.md"),
            2 => format!("Task {number} — follow up.md"),
            3 => format!("Daily {number}.md"),
            4 => format!("Idea_{number}.md"),
            5 => format!("Project {number} Notes.md"),
            _ => format!("Reference {number}.md"),
        };
        // 60% small (1-3 KiB), 30% medium (4-12 KiB), 10% large (16-32 KiB).
        let size = match number % 10 {
            0..=5 => 1024 + rng.usize(0..2048),
            6..=8 => 4096 + rng.usize(0..8192),
            _ => 16384 + rng.usize(0..16384),
        };
        let mut text = String::with_capacity(size + 256);
        // About a third of the notes carry frontmatter with tags and aliases.
        if number % 3 == 0 {
            text.push_str("---\ntags:\n");
            for tag in 0..(1 + number % 4) {
                text.push_str(&format!("  - area/tag{tag}\n"));
            }
            text.push_str(&format!(
                "aliases:\n  - Alias {number}\n  - Short name {}\n---\n\n",
                number % 97
            ));
        }
        text.push_str(&format!("# Note {number}\n\n"));
        text.push_str("[[Note00000]] and #tag/reference and **bold** words.\n\n");
        let mut line = 0usize;
        while text.len() < size {
            text.push_str(&format!(
                "Paragraph {line} of note {number}: ordinary Markdown prose with a [link](Note00001.md), `code`, and a list item.\n\n"
            ));
            line += 1;
        }
        let path = root.join(folder).join(name);
        std::fs::write(&path, &text).expect("fixture note");
        bytes += text.len();
    }
    Fixture {
        _dir: dir,
        root,
        notes,
        bytes,
    }
}

fn assert_same_index(first: &rustidian::vault::Vault, second: &rustidian::vault::Vault) {
    assert_eq!(first.notes.len(), second.notes.len(), "same note count");
    for (left, right) in first.notes.iter().zip(second.notes.iter()) {
        assert_eq!(left.path, right.path, "same ordered paths");
        assert_eq!(left.text, right.text, "same note text");
        assert_eq!(left.aliases, right.aliases, "same aliases");
        assert_eq!(left.tags, right.tags, "same tags");
    }
    assert_eq!(first.folders, second.folders, "same folders");
    assert_eq!(first.attachments, second.attachments, "same attachments");
    assert_eq!(first.warnings, second.warnings, "same warnings");
    // Note 0 is generated as 10 Projects/Note00000.md and every note links
    // [[Note00000]]; the lookup must resolve to that real note and find its
    // backlinks, not pass on two misses.
    let target = PathBuf::from("10 Projects/Note00000.md");
    assert!(first.notes.iter().any(|note| note.path == target));
    let resolved = first.resolve(Path::new("20 Areas/x.md"), "Note00000");
    assert_eq!(
        resolved.as_deref(),
        Some(target.as_path()),
        "the link target resolves"
    );
    let backlinks: Vec<PathBuf> = first
        .backlinks(&target)
        .iter()
        .map(|note| note.path.clone())
        .collect();
    assert!(!backlinks.is_empty(), "the link target has backlinks");
    // Note 1 is generated as 20 Areas/Group001/Level1/note-00001.md and links
    // [[Note00000]], so the backlink source is a known generated note.
    let source = PathBuf::from("20 Areas/Group001/Level1/note-00001.md");
    assert!(
        backlinks.contains(&source),
        "the generated source note is a backlink of {target:?}"
    );
    assert_eq!(
        resolved,
        second.resolve(Path::new("20 Areas/x.md"), "Note00000"),
        "same lookup contents"
    );
    let second_backlinks: Vec<PathBuf> = second
        .backlinks(&target)
        .iter()
        .map(|note| note.path.clone())
        .collect();
    assert_eq!(backlinks, second_backlinks, "same ordered backlinks");
}

fn metadata_parse(criterion: &mut Criterion) {
    let sample = "---\ntags:\n  - area/tag0\n  - area/tag1\naliases:\n  - Alias 12\n---\n\n# Note 12\n\n[[Note00001]] #tag/reference **bold** prose and a [link](Note00001.md).\n\n"
        .repeat(24);
    let mut group = criterion.benchmark_group("metadata_parse");
    group.throughput(Throughput::Bytes(sample.len() as u64));
    group.bench_function("analyze_in_memory", |bencher| {
        bencher.iter(|| {
            let metadata = rustidian::metadata::analyze(black_box(&sample));
            black_box(metadata.tags.len() + metadata.aliases.len())
        });
    });
    group.finish();
}

fn vault_listing(criterion: &mut Criterion, class: &str, fixture: &Fixture) {
    let mut group = criterion.benchmark_group(format!("vault_listing/{class}"));
    group.throughput(Throughput::Elements(fixture.notes as u64));
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));
    group.bench_function("walk_paths_only", |bencher| {
        bencher.iter(|| {
            let listing =
                rustidian::vault::Vault::list_cancellable(black_box(&fixture.root), false, || {
                    false
                })
                .expect("fixture listing");
            black_box((listing.notes.len(), listing.folders.len()))
        });
    });
    group.finish();
}

fn vault_index_build(criterion: &mut Criterion, class: &str, fixture: &Fixture) {
    let available = rustidian::vault::index_workers();
    let first = rustidian::vault::Vault::open_with_workers(&fixture.root, false, &[], || false, 1)
        .expect("one-worker index");
    let parallel =
        rustidian::vault::Vault::open_with_workers(&fixture.root, false, &[], || false, available)
            .expect("production-worker index");
    assert_same_index(&first, &parallel);
    // On a 1-2 CPU machine `available` is 1, so compare a multi-worker run too.
    let multi = rustidian::vault::Vault::open_with_workers(
        &fixture.root,
        false,
        &[],
        || false,
        available.max(4),
    )
    .expect("multi-worker index");
    assert_same_index(&first, &multi);
    assert_eq!(first.notes.len(), fixture.notes);
    assert_eq!(parallel.notes.len(), fixture.notes);
    assert_eq!(multi.notes.len(), fixture.notes);
    let indexed_bytes: usize = first.notes.iter().map(|note| note.text.len()).sum();
    assert_eq!(
        indexed_bytes, fixture.bytes,
        "every fixture byte is indexed"
    );

    let mut group = criterion.benchmark_group(format!("vault_index_build/{class}"));
    group.throughput(Throughput::Elements(fixture.notes as u64));
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));
    // Alternate the case order across trials so neither worker setting
    // always runs first on the fixture.
    let cases = [(1usize, "workers_1"), (available, "workers_available")];
    for trial in 0..2 {
        let order: Vec<_> = if trial % 2 == 0 {
            cases.to_vec()
        } else {
            cases.iter().rev().copied().collect()
        };
        for (workers, label) in order {
            group.bench_with_input(
                BenchmarkId::new(format!("trial{trial}"), label),
                &workers,
                |bencher, &workers| {
                    // Return the vault so Criterion drops it outside the timed region.
                    bencher.iter_with_large_drop(|| {
                        rustidian::vault::Vault::open_with_workers(
                            black_box(&fixture.root),
                            false,
                            &[],
                            || false,
                            workers,
                        )
                        .expect("fixture index")
                    });
                },
            );
        }
    }
    // Warm rebuild reuses parsed notes when the saved bytes match.
    for (workers, label) in cases {
        group.bench_with_input(
            BenchmarkId::new("warm_rebuild", label),
            &workers,
            |bencher, &workers| {
                bencher.iter_with_large_drop(|| {
                    rustidian::vault::Vault::open_with_workers(
                        black_box(&fixture.root),
                        false,
                        &first.notes,
                        || false,
                        workers,
                    )
                    .expect("fixture rebuild")
                });
            },
        );
    }
    group.finish();
}

fn vault_index(criterion: &mut Criterion) {
    metadata_parse(criterion);
    let standard = fixture(4_000);
    vault_listing(criterion, "standard", &standard);
    vault_index_build(criterion, "standard", &standard);
    // The large class covers the 39,000-note private-agent vault scale. Build
    // it only for an actual bench run, not for `cargo test --all-targets` or
    // `cargo bench -- --test`.
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--bench") && !args.iter().any(|arg| arg == "--test") {
        let large = fixture(39_000);
        vault_listing(criterion, "large", &large);
        vault_index_build(criterion, "large", &large);
    }
}

criterion_group! {
    name = benches;
    config = Criterion::default();
    targets = vault_index
}
criterion_main!(benches);
