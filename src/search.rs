use nucleo_matcher::{
    Config, Matcher,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};
use std::path::PathBuf;

struct Entry {
    path: PathBuf,
    label: String,
}
impl AsRef<str> for Entry {
    fn as_ref(&self) -> &str {
        &self.label
    }
}

pub struct FileMatcher {
    entries: Vec<Entry>,
    matcher: Matcher,
    generation: u64,
}

impl FileMatcher {
    fn with_entries(entries: Vec<Entry>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            entries,
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            generation: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// Different for every list built, so ranked results can be kept until the list changes.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn folders(vault: &crate::vault::Vault, current: &std::path::Path) -> Self {
        let mut paths = vec![current.to_owned(), PathBuf::new()];
        paths.extend(vault.folders.iter().cloned());
        let mut seen = std::collections::HashSet::new();
        let entries = paths
            .into_iter()
            .filter(|path| seen.insert(path.clone()))
            .map(|path| Entry {
                label: if path.as_os_str().is_empty() {
                    "/".into()
                } else {
                    path.to_string_lossy().into_owned()
                },
                path,
            })
            .collect();
        Self::with_entries(entries)
    }

    pub fn from_vault(vault: &crate::vault::Vault) -> Self {
        let mut matcher = if vault.busy_notes().is_empty() {
            Self::from_notes(&vault.notes)
        } else {
            let mut matcher = Self::new(vault.note_paths());
            matcher.add_aliases(&vault.notes);
            matcher
        };
        matcher
            .entries
            .extend(vault.attachments.iter().map(|path| Entry {
                path: path.clone(),
                label: path.to_string_lossy().into_owned(),
            }));
        matcher
    }

    /// Filename search from note and attachment paths alone, before the content
    /// index has parsed any aliases.
    pub fn from_paths(notes: &[PathBuf], attachments: &[PathBuf]) -> Self {
        let mut matcher = Self::new(notes.iter().cloned());
        matcher.entries.extend(attachments.iter().map(|path| Entry {
            path: path.clone(),
            label: path.to_string_lossy().into_owned(),
        }));
        matcher
    }

    pub fn new(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let entries = paths
            .into_iter()
            .map(|path| Entry {
                label: path.with_extension("").to_string_lossy().into_owned(),
                path,
            })
            .collect();
        Self::with_entries(entries)
    }

    /// Files outside the vault, matched by their path below `root`.
    pub fn elsewhere(root: &std::path::Path, paths: Vec<PathBuf>) -> Self {
        let entries = paths
            .into_iter()
            .map(|path| Entry {
                label: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned(),
                path,
            })
            .collect();
        Self::with_entries(entries)
    }

    pub fn from_notes(notes: &[crate::vault::Note]) -> Self {
        let mut matcher = Self::new(notes.iter().map(|note| note.path.clone()));
        matcher.add_aliases(notes);
        matcher
    }

    fn add_aliases(&mut self, notes: &[crate::vault::Note]) {
        for note in notes {
            for alias in &note.aliases {
                self.entries.push(Entry {
                    path: note.path.clone(),
                    label: alias.clone(),
                });
            }
        }
    }

    pub fn rank(&mut self, query: &str, limit: usize) -> Vec<PathBuf> {
        self.rank_matching(query, limit, |_| true)
    }

    pub fn rank_folders(&mut self, query: &str, limit: usize) -> Vec<PathBuf> {
        let mut paths = self.rank(query, usize::MAX);
        if !query.is_empty()
            && let Some(index) = paths.iter().position(|path| {
                if path.as_os_str().is_empty() {
                    query == "/"
                } else {
                    path == std::path::Path::new(query)
                }
            })
        {
            paths[..=index].rotate_right(1);
        }
        paths.truncate(limit);
        paths
    }

    pub fn rank_links(&mut self, query: &str, limit: usize) -> Vec<PathBuf> {
        self.rank_matching(query, limit, crate::paths::wiki_path_supported)
    }

    fn rank_matching(
        &mut self,
        query: &str,
        limit: usize,
        include: impl Fn(&std::path::Path) -> bool,
    ) -> Vec<PathBuf> {
        // An exact name or path matches whatever its letter case: "agents.md"
        // finds AGENTS.md.
        let lower = query.to_lowercase();
        let mut exact: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                !query.is_empty()
                    && include(&entry.path)
                    && (entry.path.to_string_lossy().to_lowercase() == lower
                        || entry
                            .path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().to_lowercase() == lower))
            })
            .collect();
        // A qualified path selects that file even when other folders contain
        // the same filename; among files of one name the least deeply nested
        // comes first ("agents.md" means ~/code/AGENTS.md, not one in each project).
        // Keep fuzzy order for every remaining candidate.
        exact.sort_by_key(|entry| {
            (
                entry.path != std::path::Path::new(query),
                entry.path.components().count(),
            )
        });
        let fuzzy = Atom::new(
            query,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
            false,
        )
        .match_list(
            self.entries.iter().filter(|entry| include(&entry.path)),
            &mut self.matcher,
        )
        .into_iter()
        .map(|(entry, _)| entry);
        exact
            .into_iter()
            .chain(fuzzy)
            .map(|entry| entry.path.clone())
            .scan(std::collections::HashSet::new(), |seen, path| {
                Some(if seen.insert(path.clone()) {
                    Some(path)
                } else {
                    None
                })
            })
            .flatten()
            .take(limit)
            .collect()
    }
}
