use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

pub type Result<T> = std::result::Result<T, String>;

/// Navigation and watcher refreshes share the same development-clutter policy.
pub fn is_ignored_path(relative: &Path) -> bool {
    relative.components().any(|part| {
        let Component::Normal(name) = part else {
            return false;
        };
        name.as_encoded_bytes().first() == Some(&b'.')
            || matches!(
                name.to_str(),
                Some("node_modules" | "__pycache__" | "target" | "vendor" | "dist" | "build")
            )
    })
}

#[derive(Clone, Debug)]
pub struct Note(std::sync::Arc<NoteData>);

/// Immutable search snapshots share note data; a move copies only the changed note.
#[derive(Clone, Debug)]
pub struct NoteData {
    pub path: PathBuf,
    pub text: String,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    folded: std::sync::OnceLock<String>,
}

impl std::ops::Deref for Note {
    type Target = NoteData;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Note {
    fn deref_mut(&mut self) -> &mut Self::Target {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

#[derive(Clone, Debug)]
pub struct LinkedMention {
    pub path: PathBuf,
    pub range: std::ops::Range<usize>,
    pub line: usize,
    pub before: String,
    pub link: String,
    pub after: String,
}

impl LinkedMention {
    /// Visible link text, while `link` and `range` retain the exact source for navigation.
    pub fn label(&self) -> String {
        let raw = self.link.strip_prefix('!').unwrap_or(&self.link);
        if let Some(wiki) = raw
            .strip_prefix("[[")
            .and_then(|link| link.strip_suffix("]]"))
        {
            return wiki.split_once('|').map_or(wiki, |(_, label)| label).into();
        }
        use pulldown_cmark::{Event, Options, Parser};
        // Reference-style links need their label even when their definition is elsewhere.
        let mut reference = |_link: pulldown_cmark::BrokenLink<'_>| Some(("".into(), "".into()));
        let mut label = String::new();
        for event in Parser::new_with_broken_link_callback(
            &self.link,
            Options::empty(),
            Some(&mut reference),
        ) {
            match event {
                Event::Text(text) | Event::Code(text) => label.push_str(&text),
                Event::SoftBreak | Event::HardBreak => label.push(' '),
                _ => {}
            }
        }
        if label.is_empty() {
            self.link.clone()
        } else {
            label
        }
    }
}

impl Note {
    pub(crate) fn new(path: PathBuf, text: String) -> Self {
        let metadata = crate::metadata::analyze(&text);
        Self(std::sync::Arc::new(NoteData {
            path,
            text,
            aliases: metadata.aliases,
            tags: metadata.tags,
            folded: std::sync::OnceLock::new(),
        }))
    }

    /// Whether two notes share the same parsed snapshot (an unchanged note
    /// reused from the previous index instead of parsed again).
    pub fn shares_data(&self, other: &Note) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    /// A note known only by its path, before the content index reads its file.
    pub(crate) fn path_only(path: PathBuf) -> Self {
        Self(std::sync::Arc::new(NoteData {
            path,
            text: String::new(),
            aliases: Vec::new(),
            tags: Vec::new(),
            folded: std::sync::OnceLock::new(),
        }))
    }
    pub fn folded_text(&self) -> &str {
        self.folded.get_or_init(|| self.text.to_lowercase())
    }
    pub fn title(&self) -> String {
        file_title(&self.path)
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub path: PathBuf,
    pub text: String,
    original: Option<String>,
    saved_revision: u64,
    kind: DocumentKind,
}

#[derive(Clone, Debug)]
enum DocumentKind {
    Loading(std::sync::Arc<crate::paged::Loading>),
    Note,
    Image,
}

impl Document {
    fn next_revision() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Changes only when saved bytes are loaded or successfully committed.
    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    pub fn saved_text(&self) -> Option<&str> {
        self.original.as_deref()
    }

    pub fn blank() -> Self {
        Self {
            path: PathBuf::new(),
            text: String::new(),
            original: Some(String::new()),
            saved_revision: Self::next_revision(),
            kind: DocumentKind::Note,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            text: String::new(),
            original: None,
            saved_revision: Self::next_revision(),
            kind: DocumentKind::Note,
        }
    }

    /// A note read straight from its own file before the vault index is ready.
    pub fn provisional(path: PathBuf, text: String) -> Self {
        Self {
            path,
            original: Some(text.clone()),
            saved_revision: Self::next_revision(),
            text,
            kind: DocumentKind::Note,
        }
    }

    /// Reconcile a provisional document with the vault's copy once the index is
    /// ready. An unedited note follows the vault's freshly read bytes; edits
    /// made while provisional retain their original bytes for conflict detection.
    pub fn reconcile(&mut self, fresh: Document) {
        if !self.dirty() {
            *self = fresh;
            return;
        }
        self.path = fresh.path;
        if self.original == fresh.original {
            self.saved_revision = fresh.saved_revision;
        }
    }

    pub fn dirty(&self) -> bool {
        matches!(self.kind, DocumentKind::Note) && self.original.as_deref() != Some(&self.text)
    }
    pub fn loading(&self) -> Option<&crate::paged::Loading> {
        match &self.kind {
            DocumentKind::Loading(load) => Some(load),
            _ => None,
        }
    }

    /// A cold launch can start the target read before the vault walk.
    pub fn pending_note(root: &Path, path: &Path) -> Result<Self> {
        if !is_text_document(path) || path.is_absolute() {
            return Err("Choose a note inside the vault.".into());
        }
        let absolute = safe_file_path(root, path, false)?;
        Self::pending_file(root, path, &absolute)
    }

    fn pending_file(root: &Path, path: &Path, absolute: &Path) -> Result<Self> {
        if !absolute.symlink_metadata().is_ok_and(|info| info.is_file()) {
            return Err("This file no longer exists.".into());
        }
        Ok(Self {
            kind: DocumentKind::Loading(crate::paged::Loading::pending(root, path)),
            ..Self::new(path.to_owned())
        })
    }

    pub fn request_contents(&self, ctx: &egui::Context) {
        if let DocumentKind::Loading(load) = &self.kind {
            load.start_with_wake(Some(ctx.clone()));
        }
    }

    pub fn finish_loading(&mut self) {
        let DocumentKind::Loading(load) = &mut self.kind else {
            return;
        };
        load.start();
        if !matches!(load.result.get(), Some(Ok(_))) {
            return;
        }
        let (text, original) = match std::sync::Arc::get_mut(load) {
            Some(load) => load.result.take().unwrap().unwrap(),
            None => load.result.get().unwrap().as_ref().unwrap().clone(),
        };
        self.text = text;
        self.original = Some(original);
        self.kind = DocumentKind::Note;
    }

    pub fn is_image(&self) -> bool {
        matches!(self.kind, DocumentKind::Image)
    }

    pub fn is_plain_text(&self) -> bool {
        !self.is_blank() && !self.is_image() && !is_markdown(&self.path)
    }

    pub fn title(&self) -> String {
        if self.is_blank() {
            "New tab".into()
        } else {
            file_title(&self.path)
        }
    }
}

/// A path-only view of a vault: the notes, attachments and folders found by
/// walking the folder, before any note is read. Opening a vault installs this
/// first so the tree, filename search and the active note are usable while the
/// content index builds in the background.
#[derive(Clone, Debug)]
pub struct VaultListing {
    pub root: PathBuf,
    pub loose: bool,
    pub notes: Vec<PathBuf>,
    pub attachments: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

impl VaultListing {
    /// The note to show when the vault opens with no restored session: `Home.md`
    /// when present, else the first discovered note.
    pub fn first_note(&self) -> Option<PathBuf> {
        self.notes
            .iter()
            .find(|path| path.as_path() == Path::new("Home.md"))
            .or_else(|| self.notes.first())
            .cloned()
    }
}

#[derive(Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub notes: Vec<Note>,
    pub warnings: Vec<String>,
    pub index_time: Duration,
    pub attachments: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    /// A folder around the default vault (Masih's ~/Desktop around ~/Desktop/o)
    /// holds every project below it: 12,249 notes and 1 GB on 3 Nov. Such a
    /// folder loads only its own files, not its subfolders.
    loose: bool,
    /// Files of other vaults this window holds as tabs, by absolute path: an
    /// agent's file opened beside the note being read. They are read and saved
    /// where they are and never enter the index, the tree or the graph.
    guests: std::collections::BTreeSet<PathBuf>,
    paths: HashMap<PathBuf, usize>,
    names: HashMap<String, Vec<usize>>,
    incoming: std::sync::OnceLock<HashMap<PathBuf, Vec<usize>>>,
    revision: u64,
    /// False for a path-only listing until the content index reads the notes.
    content_indexed: bool,
    // Files that refused a nonblocking open still belong in filename navigation.
    // Keep them separate so unknown bytes cannot be mistaken for an empty note.
    busy_notes: Vec<PathBuf>,
}

fn next_vault_revision() -> u64 {
    static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Shared progress of a background content index: Markdown files processed out
/// of the files found by the walk. The listing phase leaves `total` at zero.
#[derive(Default)]
pub struct IndexProgress {
    processed: std::sync::atomic::AtomicUsize,
    total: std::sync::atomic::AtomicUsize,
}

impl IndexProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_total(&self, total: usize) {
        self.total
            .store(total, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn add_processed(&self, count: usize) {
        self.processed
            .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn processed(&self) -> usize {
        self.processed.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn total(&self) -> usize {
        self.total.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Worker threads reading and parsing the content index: one fewer than the
/// available CPUs, leaving a core for the window, and at least one.
pub fn index_workers() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .saturating_sub(1)
        .max(1)
}

/// Read a note under the vault root without following symlinks at any path
/// component, so a file swapped for a link after the walk cannot be read.
fn read_vault_file(root: &Path, relative: &Path) -> std::io::Result<String> {
    std::io::read_to_string(open_vault_file(root, relative)?)
}

pub(crate) fn open_vault_file(root: &Path, relative: &Path) -> std::io::Result<fs::File> {
    #[cfg(unix)]
    {
        use rustix::fs::{CWD, Mode, OFlags, openat};
        let directory = || OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut current = openat(CWD, root, directory(), Mode::empty())?;
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            let std::path::Component::Normal(name) = component else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "note path must stay inside the vault",
                ));
            };
            let last = components.peek().is_none();
            let flags = if last {
                // A path swapped for a FIFO after the walk must not block the
                // worker in open; the regular-file check below rejects it.
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK
            } else {
                directory()
            };
            current = openat(&current, name, flags, Mode::empty())?;
        }
        let file = std::fs::File::from(current);
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "note is not a regular file",
            ));
        }
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        let path = safe_file_path(root, relative, false).map_err(std::io::Error::other)?;
        fs::File::open(path)
    }
}

fn sort_note_paths(paths: &mut [PathBuf]) {
    paths.sort_by_cached_key(|path| (path.to_string_lossy().to_lowercase(), path.clone()));
}

impl Vault {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether every note carries its content (the content index has run).
    pub fn content_indexed(&self) -> bool {
        self.content_indexed
    }

    /// Probe a transiently unavailable note without reading its contents.
    pub fn can_open_note(root: &Path, path: &Path) -> bool {
        open_vault_file(root, path).is_ok()
    }

    pub fn busy_notes(&self) -> &[PathBuf] {
        &self.busy_notes
    }

    /// Explorer and filename search must not move a row while its file is busy.
    pub fn note_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<_> = self.notes.iter().map(|note| note.path.clone()).collect();
        if !self.busy_notes.is_empty() {
            paths.extend_from_slice(&self.busy_notes);
            sort_note_paths(&mut paths);
        }
        paths
    }

    pub fn open(root: &Path) -> Result<Self> {
        Self::open_cancellable(root, false, || false)
    }

    /// `for_file`: the folder opens only to show one file passed on the command line
    /// (`~/Desktop/info.md`). Then a folder around the default vault loads just its own
    /// files. Opening that folder as a vault (the switcher, Open folder) loads it all.
    pub fn open_cancellable(
        root: &Path,
        for_file: bool,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        Self::open_with_snapshot_progress(root, for_file, &[], cancelled, None)
    }

    /// Reuse parsed Markdown on refresh only after comparing the actual saved bytes.
    pub fn open_with_snapshot(
        root: &Path,
        for_file: bool,
        previous: &[Note],
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        Self::open_with_snapshot_progress(root, for_file, previous, cancelled, None)
    }

    /// Open with a shared progress counter for the background content index.
    pub fn open_with_snapshot_progress(
        root: &Path,
        for_file: bool,
        previous: &[Note],
        cancelled: impl Fn() -> bool + Sync,
        progress: Option<&IndexProgress>,
    ) -> Result<Self> {
        let default = for_file
            .then(crate::vaults::default_vault)
            .flatten()
            .and_then(|vault| vault.canonicalize().ok());
        Self::scan(
            root,
            default.as_deref(),
            previous,
            cancelled,
            progress,
            None,
        )
    }

    /// Open with an explicit content-index worker count (benchmarks compare
    /// one worker with the production count on the same fixture).
    pub fn open_with_workers(
        root: &Path,
        for_file: bool,
        previous: &[Note],
        cancelled: impl Fn() -> bool + Sync,
        workers: usize,
    ) -> Result<Self> {
        let default = for_file
            .then(crate::vaults::default_vault)
            .flatten()
            .and_then(|vault| vault.canonicalize().ok());
        Self::scan(
            root,
            default.as_deref(),
            previous,
            cancelled,
            None,
            Some(workers.max(1)),
        )
    }

    /// Open `root` where `default` is the default vault.
    pub fn open_beside(
        root: &Path,
        default: Option<&Path>,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        Self::scan(root, default, &[], cancelled, None, None)
    }

    fn scan(
        root: &Path,
        default: Option<&Path>,
        previous: &[Note],
        cancelled: impl Fn() -> bool + Sync,
        progress: Option<&IndexProgress>,
        workers: Option<usize>,
    ) -> Result<Self> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("Cannot open vault: {e}"))?;
        if !root.is_dir() {
            return Err("Choose a folder for your vault.".into());
        }
        let mut vault = Self {
            loose: crate::vaults::encloses(&root, default),
            root,
            notes: Vec::new(),
            warnings: Vec::new(),
            index_time: Duration::ZERO,
            attachments: Vec::new(),
            folders: Vec::new(),
            guests: std::collections::BTreeSet::new(),
            paths: HashMap::new(),
            names: HashMap::new(),
            incoming: std::sync::OnceLock::new(),
            revision: next_vault_revision(),
            content_indexed: false,
            busy_notes: Vec::new(),
        };
        vault.refresh_cancellable(previous, cancelled, progress, workers)?;
        Ok(vault)
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// Walk the vault and collect only paths: notes, attachments and folders.
    /// No note is read, so the vault is usable while the content index builds.
    pub fn list_cancellable(
        root: &Path,
        for_file: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<VaultListing> {
        let start = Instant::now();
        let root = root
            .canonicalize()
            .map_err(|e| format!("Cannot open vault: {e}"))?;
        if !root.is_dir() {
            return Err("Choose a folder for your vault.".into());
        }
        let default = for_file
            .then(crate::vaults::default_vault)
            .flatten()
            .and_then(|vault| vault.canonicalize().ok());
        let loose = crate::vaults::encloses(&root, default.as_deref());
        let mut notes = Vec::new();
        let mut attachments = Vec::new();
        let mut folders = Vec::new();
        let mut warnings = Vec::new();
        let mut walk_time = Duration::ZERO;
        let mut entries = WalkDir::new(&root)
            .max_depth(if loose { 1 } else { usize::MAX })
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                entry.depth() == 0 || !is_ignored_path(Path::new(entry.file_name()))
            });
        loop {
            let tick = Instant::now();
            let next = entries.next();
            walk_time += tick.elapsed();
            let Some(entry) = next else {
                break;
            };
            if cancelled() {
                return Err("Opening cancelled.".into());
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    warnings.push(error.to_string());
                    continue;
                }
            };
            if entry.file_type().is_dir() && entry.depth() > 0 && !loose {
                folders.push(entry.path().strip_prefix(&root).unwrap().into());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            if !is_markdown(entry.path()) {
                if is_text_document(entry.path()) || crate::assets::is_media(entry.path()) {
                    attachments.push(entry.path().strip_prefix(&root).unwrap().into());
                }
                continue;
            }
            notes.push(entry.path().strip_prefix(&root).unwrap().into());
        }
        if cancelled() {
            return Err("Opening cancelled.".into());
        }
        let sort_started = Instant::now();
        // Same comparator as the content index so a case collision keeps its
        // order when the index replaces the listing.
        sort_note_paths(&mut notes);
        folders.sort();
        let sort_time = sort_started.elapsed();
        crate::phase_log::mark(&format!(
            "listing_phases walk_us={} sort_us={} total_us={} notes={} folders={}",
            walk_time.as_micros(),
            sort_time.as_micros(),
            start.elapsed().as_micros(),
            notes.len(),
            folders.len(),
        ));
        Ok(VaultListing {
            root,
            loose,
            notes,
            attachments,
            folders,
            warnings,
        })
    }

    /// Build a usable vault from a path-only listing. Notes carry their paths
    /// and lookups but no text yet; the content index replaces this vault.
    pub fn from_listing(listing: &VaultListing) -> Self {
        let notes = listing
            .notes
            .iter()
            .map(|path| Note::path_only(path.clone()))
            .collect();
        let mut vault = Self {
            loose: listing.loose,
            root: listing.root.clone(),
            notes,
            warnings: listing.warnings.clone(),
            index_time: Duration::ZERO,
            attachments: listing.attachments.clone(),
            folders: listing.folders.clone(),
            guests: std::collections::BTreeSet::new(),
            paths: HashMap::new(),
            names: HashMap::new(),
            incoming: std::sync::OnceLock::new(),
            revision: next_vault_revision(),
            content_indexed: false,
            busy_notes: Vec::new(),
        };
        vault.rebuild_lookup();
        vault
    }

    fn refresh_cancellable(
        &mut self,
        previous: &[Note],
        cancelled: impl Fn() -> bool + Sync,
        progress: Option<&IndexProgress>,
        workers: Option<usize>,
    ) -> Result<()> {
        if !self.root.is_dir() {
            return Err("The vault folder is no longer available.".into());
        }
        let start = Instant::now();
        let mut saved: HashMap<&std::ffi::OsStr, &Note> = HashMap::with_capacity(previous.len());
        for note in previous {
            saved.insert(note.path.as_os_str(), note);
        }
        let mut markdown: Vec<PathBuf> = Vec::new();
        let mut attachments = Vec::new();
        let mut folders = Vec::new();
        let mut warnings = Vec::new();
        let mut walk_time = Duration::ZERO;
        let mut entries = WalkDir::new(&self.root)
            .max_depth(if self.loose { 1 } else { usize::MAX })
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                entry.depth() == 0 || !is_ignored_path(Path::new(entry.file_name()))
            });
        loop {
            let tick = Instant::now();
            let next = entries.next();
            walk_time += tick.elapsed();
            let Some(entry) = next else {
                break;
            };
            if cancelled() {
                return Err("Opening cancelled.".into());
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    warnings.push(error.to_string());
                    continue;
                }
            };
            if entry.file_type().is_dir() && entry.depth() > 0 && !self.loose {
                folders.push(entry.path().strip_prefix(&self.root).unwrap().into());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            if !is_markdown(entry.path()) {
                if is_text_document(entry.path()) || crate::assets::is_media(entry.path()) {
                    attachments.push(entry.path().strip_prefix(&self.root).unwrap().into());
                }
                continue;
            }
            markdown.push(entry.path().strip_prefix(&self.root).unwrap().into());
        }
        if cancelled() {
            return Err("Opening cancelled.".into());
        }
        // Sort once by (lowercased lossy path, original path) so the parallel
        // workers' ordinal-tagged results merge into the same order every run.
        let sort_started = Instant::now();
        sort_note_paths(&mut markdown);
        folders.sort();
        let sort_time = sort_started.elapsed();
        let total = markdown.len();
        if let Some(progress) = progress {
            progress.set_total(total);
        }
        // Read and parse on a bounded worker pool; results are tagged with the
        // sorted ordinal and merged in that order below.
        let batch = 16usize;
        let workers = workers
            .unwrap_or_else(index_workers)
            .max(1)
            .min(total.div_ceil(batch).max(1));
        let cursor = std::sync::atomic::AtomicUsize::new(0);
        let collected: std::sync::Mutex<Vec<(usize, std::io::Result<Note>)>> =
            std::sync::Mutex::new(Vec::with_capacity(total));
        let read_nanos = std::sync::atomic::AtomicU64::new(0);
        let parse_nanos = std::sync::atomic::AtomicU64::new(0);
        // Any worker seeing cancellation latches it, so the caller cannot
        // publish a partial index when the predicate flips while workers run.
        let cancelled_seen = std::sync::atomic::AtomicBool::new(false);
        let cancelled_ref = &cancelled;
        let cancelled_seen_ref = &cancelled_seen;
        let root = &self.root;
        let saved = &saved;
        let pool_started = Instant::now();
        if total > 0 {
            let work = || {
                let mut local = Vec::new();
                loop {
                    if cancelled_ref() {
                        cancelled_seen_ref.store(true, Ordering::Relaxed);
                        break;
                    }
                    let first = cursor.fetch_add(batch, Ordering::Relaxed);
                    if first >= total {
                        break;
                    }
                    let last = (first + batch).min(total);
                    for (ordinal, path) in markdown.iter().enumerate().take(last).skip(first) {
                        if cancelled_ref() {
                            cancelled_seen_ref.store(true, Ordering::Relaxed);
                            break;
                        }
                        let read_started = Instant::now();
                        let read = read_vault_file(root, path);
                        read_nanos
                            .fetch_add(read_started.elapsed().as_nanos() as u64, Ordering::Relaxed);
                        if cancelled_ref() {
                            cancelled_seen_ref.store(true, Ordering::Relaxed);
                            break;
                        }
                        let outcome = match read {
                            Ok(text) => {
                                let parse_started = Instant::now();
                                let note = match saved.get(path.as_os_str()) {
                                    Some(&note) if note.text == text => note.clone(),
                                    _ => Note::new(path.clone(), text),
                                };
                                parse_nanos.fetch_add(
                                    parse_started.elapsed().as_nanos() as u64,
                                    Ordering::Relaxed,
                                );
                                Ok(note)
                            }
                            Err(error) => Err(error),
                        };
                        if cancelled_ref() {
                            cancelled_seen_ref.store(true, Ordering::Relaxed);
                            break;
                        }
                        local.push((ordinal, outcome));
                        if let Some(progress) = progress {
                            progress.add_processed(1);
                        }
                    }
                }
                if !local.is_empty() {
                    collected
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .extend(local);
                }
            };
            std::thread::scope(|scope| {
                let mut started = 0usize;
                for _ in 0..workers {
                    let spawned = std::thread::Builder::new()
                        .name("rustidian-index-read".into())
                        .spawn_scoped(scope, work);
                    if spawned.is_ok() {
                        started += 1;
                    }
                }
                if started == 0 {
                    // The OS refused every thread: index on the calling thread.
                    work();
                }
            });
        }
        let pool_time = pool_started.elapsed();
        if cancelled() || cancelled_seen.load(Ordering::Relaxed) {
            return Err("Opening cancelled.".into());
        }
        let merge_started = Instant::now();
        let mut merged = collected
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        merged.sort_by_key(|(ordinal, _)| *ordinal);
        let mut notes = Vec::with_capacity(merged.len());
        self.busy_notes.clear();
        for (ordinal, outcome) in merged {
            match outcome {
                Ok(note) => notes.push(note),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    self.busy_notes.push(markdown[ordinal].clone());
                }
                Err(error) => warnings.push(format!(
                    "{}: {error}",
                    root.join(&markdown[ordinal]).display()
                )),
            }
        }
        let merge_time = merge_started.elapsed();
        let lookup_started = Instant::now();
        self.notes = notes;
        self.attachments = attachments;
        self.folders = folders;
        self.content_indexed = true;
        if cancelled() {
            return Err("Opening cancelled.".into());
        }
        self.rebuild_lookup();
        if cancelled() || cancelled_seen.load(Ordering::Relaxed) {
            return Err("Opening cancelled.".into());
        }
        let lookup_time = lookup_started.elapsed();
        self.warnings = warnings;
        let total_elapsed = start.elapsed();
        let total_us = total_elapsed.as_micros();
        // Worker totals are sums across threads and can exceed wall time; they
        // are reported separately from the non-overlapping single-threaded
        // phases (walk, sort, merge, lookup) whose remainder is `other_us`.
        let read_worker_us = u128::from(read_nanos.load(Ordering::Relaxed) / 1000);
        let parse_worker_us = u128::from(parse_nanos.load(Ordering::Relaxed) / 1000);
        let serial_us = walk_time.as_micros()
            + sort_time.as_micros()
            + pool_time.as_micros()
            + merge_time.as_micros()
            + lookup_time.as_micros();
        crate::phase_log::mark(&format!(
            "scan_phases walk_us={} sort_us={} read_worker_us={} parse_worker_us={} pool_us={} merge_us={} lookup_us={} other_us={} total_us={total_us} folders={} workers={}",
            walk_time.as_micros(),
            sort_time.as_micros(),
            read_worker_us,
            parse_worker_us,
            pool_time.as_micros(),
            merge_time.as_micros(),
            lookup_time.as_micros(),
            total_us.saturating_sub(serial_us),
            self.folders.len(),
            workers,
        ));
        self.index_time = total_elapsed;
        Ok(())
    }

    pub(crate) fn safe_path(&self, relative: &Path, create_parents: bool) -> Result<PathBuf> {
        if !is_text_document(relative) {
            return Err("Choose a supported Markdown, text or source-code file.".into());
        }
        self.safe_file_path(relative, create_parents)
    }

    pub(crate) fn safe_file_path(&self, relative: &Path, create_parents: bool) -> Result<PathBuf> {
        safe_file_path(&self.root, relative, create_parents)
    }

    pub fn read(&self, path: &Path) -> Result<Document> {
        let absolute = self.document_path(path, false)?;
        let file = fs::File::open(absolute).map_err(|e| format!("Cannot read note: {e}"))?;
        Self::read_text(path, file)
    }

    fn read_text(path: &Path, file: fs::File) -> Result<Document> {
        let text = std::io::read_to_string(file).map_err(|e| format!("Cannot read note: {e}"))?;
        if text.contains('\0') {
            return Err("This file contains binary data and cannot be edited as text.".into());
        }
        Ok(Document {
            path: path.into(),
            original: Some(text.clone()),
            saved_revision: Document::next_revision(),
            text,
            kind: DocumentKind::Note,
        })
    }

    /// Construct the tab without opening its file. The visible tab starts the read.
    pub fn deferred_tab(&self, path: &Path) -> Result<Document> {
        if !is_text_document(path) {
            return self.open_document(path);
        }
        let absolute = self.document_path(path, false)?;
        Document::pending_file(&self.root, path, &absolute)
    }

    /// Only interactive opens may defer the read. Callers that transform a file
    /// must always receive its complete contents.
    pub fn open_tab(&self, path: &Path) -> Result<Document> {
        if is_text_document(path) && !crate::excalidraw::is_drawing(path, "") {
            let absolute = self.document_path(path, false)?;
            let file = fs::File::open(absolute).map_err(|error| error.to_string())?;
            if file.metadata().map_err(|error| error.to_string())?.len()
                >= crate::paged::THRESHOLD as u64
            {
                return Ok(Document {
                    path: path.into(),
                    text: String::new(),
                    original: None,
                    saved_revision: Document::next_revision(),
                    kind: DocumentKind::Loading(crate::paged::Loading::deferred(file)),
                });
            }
            return Self::read_text(path, file);
        }
        self.open_document(path)
    }

    pub fn open_document(&self, path: &Path) -> Result<Document> {
        if is_text_document(path) {
            return self.read(path);
        }
        if !self.attachments.iter().any(|attachment| attachment == path) {
            return Err("Choose an indexed note or image inside this vault.".into());
        }
        let absolute = self.safe_file_path(path, false)?;
        if !absolute.is_file() {
            return Err("This image no longer exists.".into());
        }
        Ok(Document {
            path: path.to_owned(),
            text: String::new(),
            original: Some(String::new()),
            saved_revision: Document::next_revision(),
            kind: DocumentKind::Image,
        })
    }

    /// Where a vanished note went when something outside Rustidian moved it:
    /// an indexed note with the same file name and the same saved text. Among
    /// identical copies the one sharing the longest path ending wins, so a
    /// folder moved into another folder keeps its tab; a tie finds nothing.
    pub fn find_moved(&self, old: &Path, text: &str) -> Option<PathBuf> {
        let trailing = |path: &Path| {
            path.components()
                .rev()
                .zip(old.components().rev())
                .take_while(|(a, b)| a == b)
                .count()
        };
        let mut best: Option<(usize, &Path)> = None;
        let mut tied = false;
        for note in &self.notes {
            if note.path == old || note.path.file_name() != old.file_name() || note.text != text {
                continue;
            }
            let score = trailing(&note.path);
            match best {
                Some((top, _)) if score < top => {}
                Some((top, _)) if score == top => tied = true,
                _ => {
                    best = Some((score, &note.path));
                    tied = false;
                }
            }
        }
        best.filter(|_| !tied).map(|(_, path)| path.to_owned())
    }

    /// Import the current HTML buffer beside its source without replacing either
    /// the source file or an existing Markdown note. Relative links keep their base.
    pub fn import_html(&mut self, source: &Document) -> Result<Document> {
        if !crate::html_import::is_html(&source.path) || source.is_image() {
            return Err("Choose an HTML file to convert to Markdown.".into());
        }
        self.safe_file_path(&source.path, false)?;
        let text = crate::html_import::convert(&source.text)?;
        let stem = source
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("Invalid HTML file name.")?;
        let parent = source.path.parent().unwrap_or(Path::new(""));
        for number in 0..u64::MAX {
            let name = if number == 0 {
                format!("{stem}.md")
            } else {
                format!("{stem} {number}.md")
            };
            let path = parent.join(name);
            let absolute = self.root.join(&path);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let mut document = Document::new(path);
            document.text.clone_from(&text);
            match self.save(&mut document) {
                Ok(()) => return Ok(document),
                Err(_) if fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => return Err(error),
            }
        }
        Err("Cannot find an unused Markdown note name.".into())
    }

    /// Create an empty note without asking for a name or replacing an existing file.
    pub fn create_untitled(&mut self) -> Result<Document> {
        self.create_untitled_in(Path::new(""))
    }

    /// Create a drawing without replacing an existing file, even across windows.
    pub fn create_drawing(
        &mut self,
        now: chrono::DateTime<chrono::FixedOffset>,
    ) -> Result<Document> {
        let stem = format!("Drawing {}", now.format("%Y-%m-%d %H.%M.%S"));
        for number in 0..u64::MAX {
            let name = if number == 0 {
                format!("{stem}.excalidraw.md")
            } else {
                format!("{stem} {number}.excalidraw.md")
            };
            let path = PathBuf::from(name);
            let absolute = self.root.join(&path);
            let mut document = Document::new(path);
            document.text = "---\nexcalidraw-plugin: parsed\n---\n\n# Drawing\n```json\n{\"type\":\"excalidraw\",\"version\":2,\"source\":\"rustidian\",\"elements\":[],\"appState\":{},\"files\":{}}\n```\n".into();
            match self.save(&mut document) {
                Ok(()) => return Ok(document),
                Err(_) if fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => return Err(error),
            }
        }
        Err("Cannot find an unused drawing name.".into())
    }

    pub fn create_untitled_in(&mut self, folder: &Path) -> Result<Document> {
        let absolute = if folder.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.folder_path(folder)?
        };
        let metadata = fs::symlink_metadata(&absolute)
            .map_err(|error| format!("Cannot create a note in this folder: {error}"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Choose an existing folder inside this vault.".into());
        }
        for number in 0..u64::MAX {
            let name = if number == 0 {
                "Untitled.md".to_owned()
            } else {
                format!("Untitled {number}.md")
            };
            let path = folder.join(name);
            let absolute = self.root.join(&path);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let mut document = Document::new(path);
            match self.save(&mut document) {
                Ok(()) => return Ok(document),
                // Another window may have created this name. save uses noclobber.
                Err(_) if fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => return Err(error),
            }
        }
        Err("Cannot find an unused note name.".into())
    }

    pub fn save(&mut self, document: &mut Document) -> Result<()> {
        let pending = self.prepare_save(document)?;
        pending.write()?;
        self.commit_save(document, pending.text);
        Ok(())
    }

    /// Resolve a conflicting save using an exclusive copy or a checked overwrite.
    pub fn resolve_save_conflict(&mut self, document: &Document, copy: bool) -> Result<Document> {
        let mut resolved = document.clone();
        if copy {
            let parent = if document.path.is_absolute() {
                Path::new("")
            } else {
                document.path.parent().unwrap_or(Path::new(""))
            };
            let stem = document
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let extension = document
                .path
                .extension()
                .unwrap_or_default()
                .to_string_lossy();
            for number in 0..u64::MAX {
                let suffix = if number == 0 {
                    String::new()
                } else {
                    format!(" {number}")
                };
                let name = if extension.is_empty() {
                    format!("{stem} conflict copy{suffix}")
                } else {
                    format!("{stem} conflict copy{suffix}.{extension}")
                };
                let path = parent.join(name);
                if self.root.join(&path).exists() {
                    continue;
                }
                resolved = Document::new(path.clone());
                resolved.text.clone_from(&document.text);
                match self.save(&mut resolved) {
                    Ok(()) => return Ok(resolved),
                    Err(_) if self.root.join(path).exists() => continue,
                    Err(error) => return Err(error),
                }
            }
            return Err("Cannot find an available conflict copy name.".into());
        }
        let absolute = self.document_path(&document.path, false)?;
        resolved.original = Some(fs::read_to_string(absolute).map_err(|error| error.to_string())?);
        self.save(&mut resolved)?;
        Ok(resolved)
    }

    /// Capture save bytes without disk work. The writer validates paths and performs
    /// an atomic create or conflict-checked replacement before the UI commits it.
    pub fn prepare_save(&self, document: &Document) -> Result<PendingSave> {
        if document.loading().is_some() {
            return Err("Wait for the file to finish opening.".into());
        }
        if document.is_image() {
            return Err("Images cannot be edited as Markdown.".into());
        }
        if !is_text_document(&document.path) {
            return Err("Choose a supported Markdown, text or source-code file.".into());
        }
        let guest = document.path.is_absolute();
        if guest && !self.guests.contains(&document.path) {
            return Err("Notes must stay inside the vault. Use a relative Markdown path.".into());
        }
        let original = document.original.clone();
        Ok(PendingSave {
            root: self.root.clone(),
            guest,
            path: document.path.clone(),
            text: document.text.clone(),
            original,
        })
    }

    /// Record that `text`, written by `save` or `PendingSave::write`, is now the
    /// document's saved state.
    pub fn commit_save(&mut self, document: &mut Document, text: String) {
        document.original = Some(text.clone());
        document.saved_revision = Document::next_revision();
        if !self.guests.contains(&document.path) {
            self.index_note(document.path.clone(), text);
        }
    }

    /// Where a document is on disk: inside the vault by its relative path, or
    /// a guest file by its absolute one. Renames, moves and the trash use
    /// `safe_path` and so never touch a guest.
    fn document_path(&self, path: &Path, create_parents: bool) -> Result<PathBuf> {
        if !path.is_absolute() {
            return self.safe_path(path, create_parents);
        }
        if !self.guests.contains(path) {
            return Err("Notes must stay inside the vault. Use a relative Markdown path.".into());
        }
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                Err("Linked files cannot be edited.".into())
            }
            Ok(metadata) if metadata.is_file() => Ok(path.to_owned()),
            _ => Err("This file no longer exists.".into()),
        }
    }

    /// Open a file outside this vault as a guest: the document keeps its
    /// absolute path, which is how the window tells it from the vault's notes.
    pub fn open_guest(&mut self, file: &Path) -> Result<Document> {
        self.guest_tab(file, Self::open_tab)
    }

    pub fn deferred_guest(&mut self, file: &Path) -> Result<Document> {
        self.guest_tab(file, Self::deferred_tab)
    }

    fn guest_tab(
        &mut self,
        file: &Path,
        open: fn(&Self, &Path) -> Result<Document>,
    ) -> Result<Document> {
        let absolute = file
            .canonicalize()
            .map_err(|error| format!("Cannot open {}: {error}", file.display()))?;
        if absolute.starts_with(&self.root) {
            return Err("This file belongs to the open vault.".into());
        }
        if !is_text_document(&absolute) {
            return Err("Choose a supported Markdown, text or source-code file.".into());
        }
        self.guests.insert(absolute.clone());
        let document = open(self, &absolute);
        if document.is_err() {
            self.guests.remove(&absolute);
        }
        document
    }

    /// Carry over the guest files `before` held, so a rescan of the same
    /// vault still reads and saves them.
    pub fn keep_guests(&mut self, before: &Vault) {
        self.guests.extend(before.guests.iter().cloned());
    }

    /// Whether `path` is a guest file held by this window.
    pub fn is_guest(&self, path: &Path) -> bool {
        self.guests.contains(path)
    }

    fn index_note(&mut self, path: PathBuf, text: String) {
        self.busy_notes.retain(|busy| busy != &path);
        let legacy_text = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
        if !is_markdown(&path) && !legacy_text {
            if !self.attachments.contains(&path) {
                self.attachments.push(path);
                self.attachments.sort();
            }
            return;
        }
        self.attachments.retain(|attachment| attachment != &path);
        let note = Note::new(path.clone(), text);
        if let Some(existing) = self.notes.iter_mut().find(|note| note.path == path) {
            *existing = note;
        } else {
            self.notes.push(note);
            self.notes
                .sort_by_key(|note| note.path.to_string_lossy().to_lowercase());
        }
        self.rebuild_lookup();
    }

    pub fn duplicate_file(&mut self, from: &Path) -> Result<PathBuf> {
        self.copy_file_into(from, from.parent().unwrap_or(Path::new("")))
    }

    pub fn copy_file_into(&mut self, from: &Path, parent: &Path) -> Result<PathBuf> {
        if is_ignored_path(from) || !(is_text_document(from) || crate::assets::is_image(from)) {
            return Err("Choose a visible note or supported image inside this vault.".into());
        }
        let source = self.safe_file_path(from, false)?;
        let bytes =
            fs::read(&source).map_err(|error| format!("Cannot read the file to copy: {error}"))?;
        let text = is_text_document(from)
            .then(|| {
                std::str::from_utf8(&bytes)
                    .map(str::to_owned)
                    .map_err(|error| error.to_string())
            })
            .transpose()?;
        let stem = from
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or("Invalid file name.")?;
        let extension = from
            .extension()
            .and_then(|value| value.to_str())
            .ok_or("Add a filename extension before copying this file.")?;
        self.safe_file_path(&parent.join("Untitled.md"), false)?;
        for counter in 0_u64.. {
            let path = if counter == 0 {
                parent.join(from.file_name().ok_or("Invalid file name.")?)
            } else {
                parent.join(format!("{stem} {counter}.{extension}"))
            };
            match fs::symlink_metadata(self.root.join(&path)) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let absolute = self.safe_file_path(&path, false)?;
            let prepared = prepare_file(&absolute, &bytes, None)?;
            match prepared.persist_noclobber(&absolute) {
                Ok(_) => {
                    if let Some(text) = text {
                        self.index_note(path.clone(), text);
                    } else {
                        self.attachments.push(path.clone());
                        self.attachments.sort();
                    }
                    return Ok(path);
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("Cannot create the copy: {}", error.error)),
            }
        }
        Err("Cannot find an available copy name.".into())
    }

    pub fn matches_saved_bytes(&self, path: &Path, expected: &str) -> bool {
        read_vault_file(&self.root, path).is_ok_and(|bytes| bytes == expected)
    }

    /// A listing knows the path, but its placeholder is not a saved empty file.
    pub fn indexed_text(&self, path: &Path) -> Option<&str> {
        if !self.content_indexed {
            return None;
        }
        self.paths
            .get(path)
            .map(|&index| self.notes[index].text.as_str())
    }

    pub(crate) fn rebuild_lookup(&mut self) {
        self.revision = next_vault_revision();
        self.paths.clear();
        self.names.clear();
        for (index, note) in self.notes.iter().enumerate() {
            self.paths.insert(note.path.clone(), index);
            if let Some(name) = note.path.file_name().and_then(|name| name.to_str()) {
                self.names.entry(name.into()).or_default().push(index);
            }
        }
        self.incoming.take();
    }

    /// Save a new image without replacing an existing vault entry.
    pub fn import_attachment(&mut self, name: &Path, bytes: &[u8]) -> Result<PathBuf> {
        self.import_attachment_from(Path::new(""), name, bytes)
    }

    pub fn import_attachment_from(
        &mut self,
        from: &Path,
        name: &Path,
        bytes: &[u8],
    ) -> Result<PathBuf> {
        if name.components().count() != 1
            || !matches!(name.components().next(), Some(Component::Normal(_)))
            || is_ignored_path(name)
            || !crate::assets::is_image(name)
        {
            return Err("Choose a supported image file.".into());
        }
        let stem = name
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Invalid image name.")?;
        let extension = name
            .extension()
            .and_then(|s| s.to_str())
            .ok_or("Invalid image extension.")?;
        let settings: serde_json::Value = crate::paths::read_obsidian(&self.root, "app.json")?;
        let folder = settings
            .get("attachmentFolderPath")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let folder = match folder {
            "" | "/" => PathBuf::new(),
            "." | "./" => from.parent().unwrap_or(Path::new("")).to_owned(),
            folder if folder.starts_with("./") => {
                from.parent().unwrap_or(Path::new("")).join(&folder[2..])
            }
            folder => PathBuf::from(folder),
        };
        let folder = crate::paths::normalise(&folder)
            .ok_or("The attachment folder must stay inside the vault.")?;
        for number in 0.. {
            let relative = folder.join(if number == 0 {
                name.to_path_buf()
            } else {
                PathBuf::from(format!("{stem} {number}.{extension}"))
            });
            let absolute = self.root.join(&relative);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("Cannot access attachment: {error}")),
            }
            let absolute = self.safe_file_path(&relative, true)?;
            let temporary = prepare_file(&absolute, bytes, None)?;
            match temporary.persist_noclobber(&absolute) {
                Ok(_) => {
                    self.index_note(relative.clone(), String::new());
                    return Ok(relative);
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("Cannot save attachment: {error}")),
            }
        }
        Err("Cannot find an available image name.".into())
    }

    pub fn query(&self, query: &str) -> Result<Vec<&Note>> {
        let query = crate::query::Query::parse(query)?;
        let mut matches: Vec<_> = self
            .notes
            .iter()
            .filter(|note| query.matches(note))
            .collect();
        query.sort_matches(&mut matches);
        Ok(matches)
    }

    pub fn resolve(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = target.split('|').next()?.split('#').next()?.trim();
        if target.is_empty() {
            return Some(from.to_owned());
        }
        self.resolve_path(from, target).or_else(|| {
            crate::paths::decode(target)
                .filter(|decoded| decoded != target)
                .and_then(|decoded| self.resolve_path(from, &decoded))
        })
    }

    fn resolve_path(&self, from: &Path, target: &str) -> Option<PathBuf> {
        Self::resolve_note_path(
            from,
            target,
            |path| {
                self.paths.contains_key(path)
                    || (!is_markdown(path)
                        && is_text_document(path)
                        && self.safe_path(path, false).is_ok_and(|path| path.is_file()))
            },
            |name| {
                let matching = self.names.get(name.to_str()?)?;
                (matching.len() == 1).then(|| self.notes[matching[0]].path.clone())
            },
        )
    }

    pub(crate) fn resolve_note_path(
        from: &Path,
        target: &str,
        exists: impl Fn(&Path) -> bool,
        unique: impl FnOnce(&std::ffi::OsStr) -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        let target = if is_text_document(Path::new(target)) {
            PathBuf::from(target)
        } else {
            crate::paths::markdown_name(Path::new(target))
        };
        let sibling =
            crate::paths::normalise(&from.parent().unwrap_or(Path::new("")).join(&target));
        if let Some(sibling) = sibling
            && exists(&sibling)
        {
            return Some(sibling);
        }
        if let Some(root) = crate::paths::normalise(&target)
            && exists(&root)
        {
            return Some(root);
        }
        if target.components().count() != 1 {
            return None;
        }
        unique(target.file_name()?)
    }

    /// Existing attachments and files outside the vault belong to the desktop file handler.
    /// Resolving them must not create notes, change the vault, or follow a symlink escape.
    pub fn external_file_uri(&self, from: &Path, target: &str) -> Option<String> {
        let file = self.external_file(from, target)?;
        Some(format!(
            "file://{}",
            crate::paths::markdown_destination(Path::new(""), &file)
        ))
    }

    /// A file a link names that the vault does not own: outside the root, or inside it but
    /// not a note or image.
    pub fn external_file(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = crate::paths::decode(target.split('|').next()?.split('#').next()?.trim())?;
        let candidate = self
            .root
            .join(from.parent().unwrap_or(Path::new("")))
            .join(target);
        let mut lexical = PathBuf::new();
        for part in candidate.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !lexical.pop() {
                        return None;
                    }
                }
                part => lexical.push(part.as_os_str()),
            }
        }
        let file = lexical.canonicalize().ok()?;
        if !file.is_file() {
            return None;
        }
        let root = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        if file.starts_with(&root) && (is_text_document(&file) || crate::assets::is_image(&file)) {
            return None;
        }
        Some(file)
    }

    pub fn open_link(&mut self, from: &Path, target: &str) -> Result<Document> {
        if let Some(path) = self.resolve_destination(from, target) {
            return self.open_document(&path);
        }
        let target = target
            .split('|')
            .next()
            .unwrap_or("")
            .split('#')
            .next()
            .unwrap_or("")
            .trim();
        let mut path = PathBuf::from(target);
        if target.is_empty()
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err("Use a note name inside this vault.".into());
        }
        if !is_markdown(&path) {
            let decoded = crate::paths::decode(target).unwrap_or_else(|| target.to_owned());
            if crate::assets::is_image(Path::new(&decoded)) {
                return Err("This image does not exist in the vault.".into());
            }
            if self.root.join(&path).is_file() {
                return Err(
                    "This link points to an attachment rather than a Markdown note.".into(),
                );
            }
            let mut name = path.into_os_string();
            name.push(".md");
            path = PathBuf::from(name);
        }
        if self
            .notes
            .iter()
            .filter(|note| note.path.file_name() == path.file_name())
            .count()
            > 1
        {
            return Err("Several notes share this name. Use the full vault-relative path.".into());
        }
        let mut document = Document::new(path);
        document.text = format!("# {}\n\n", document.title());
        self.save(&mut document)?;
        Ok(document)
    }

    /// Each actual linked mention, using open drafts instead of their saved copies.
    pub fn backlink_mentions(&self, path: &Path, open: &[(&Path, &str)]) -> Vec<LinkedMention> {
        let mut sources: HashMap<PathBuf, &str> = self
            .backlinks(path)
            .into_iter()
            .map(|note| (note.path.clone(), note.text.as_str()))
            .collect();
        for &(from, text) in open {
            if from != path && !from.as_os_str().is_empty() {
                sources.insert(from.to_owned(), text);
            }
        }
        let mut mentions = Vec::new();
        for (from, text) in sources {
            if from == path {
                continue;
            }
            for (range, target) in reference_spans(text) {
                if self.resolve_destination(&from, &target).as_deref() != Some(path) {
                    continue;
                }
                let line_start = text[..range.start].rfind('\n').map_or(0, |start| start + 1);
                let line_end = text[range.end..]
                    .find('\n')
                    .map_or(text.len(), |end| range.end + end);
                let prefix = &text[line_start..range.start];
                let suffix = text[range.end..line_end].trim_end_matches('\r');
                let mut before: String = prefix
                    .chars()
                    .rev()
                    .take(50)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if prefix.chars().count() > 50 {
                    before.insert(0, '…');
                }
                let mut after: String = suffix.chars().take(70).collect();
                if suffix.chars().count() > 70 {
                    after.push('…');
                }
                mentions.push(LinkedMention {
                    path: from.clone(),
                    line: text[..range.start]
                        .bytes()
                        .filter(|byte| *byte == b'\n')
                        .count()
                        + 1,
                    link: text[range.clone()].into(),
                    range,
                    before,
                    after,
                });
            }
        }
        mentions.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.range.start.cmp(&b.range.start))
        });
        mentions
    }

    pub fn backlinks(&self, path: &Path) -> Vec<&Note> {
        let incoming = self.incoming.get_or_init(|| {
            let mut incoming: HashMap<PathBuf, Vec<usize>> = HashMap::new();
            for (index, note) in self.notes.iter().enumerate() {
                let mut targets = std::collections::HashSet::new();
                for (_, link) in reference_spans(&note.text) {
                    if let Some(target) = self.resolve_destination(&note.path, &link)
                        && target != note.path
                    {
                        targets.insert(target);
                    }
                }
                for target in targets {
                    incoming.entry(target).or_default().push(index);
                }
            }
            incoming
        });
        incoming
            .get(path)
            .into_iter()
            .flatten()
            .map(|&index| &self.notes[index])
            .collect()
    }
}

/// A note save: `Vault::prepare_save`, `write`, then `Vault::commit_save`.
pub struct PendingSave {
    pub path: PathBuf,
    pub text: String,
    root: PathBuf,
    guest: bool,
    original: Option<String>,
}

impl PendingSave {
    /// The saved text the write expects to replace.
    pub fn expected_saved_text(&self) -> Option<&str> {
        self.original.as_deref()
    }

    /// Atomically replaces the note, keeping its permissions, unless it no longer
    /// holds the text it was loaded or last saved with.
    pub fn write(&self) -> Result<()> {
        let absolute = if self.guest {
            let metadata = fs::symlink_metadata(&self.path).map_err(|error| error.to_string())?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err("Linked or removed files cannot be edited.".into());
            }
            self.path.clone()
        } else {
            safe_file_path(&self.root, &self.path, self.original.is_none())?
        };
        let Some(original) = &self.original else {
            if absolute.exists() {
                return Err("A note already exists at this path. Choose a different name.".into());
            }
            prepare_file(&absolute, self.text.as_bytes(), None)?
                .persist_noclobber(&absolute)
                .map_err(|error| format!("Cannot create note: {}", error.error))?;
            return Ok(());
        };
        let current = fs::read_to_string(&absolute).map_err(|e| {
            format!("Note was removed or cannot be read. Your changes are still open: {e}")
        })?;
        if &current != original {
            return Err("This note changed outside Rustidian. Save your edits to a new note, or keep them here while reviewing the disk version. Nothing was overwritten.".into());
        }
        let permissions = fs::metadata(&absolute)
            .map_err(|e| e.to_string())?
            .permissions();
        let temporary = prepare_file(&absolute, self.text.as_bytes(), Some(permissions))?;
        if fs::read_to_string(&absolute).ok().as_ref() != Some(original) {
            return Err(
                "This note changed outside Rustidian during save. Nothing was overwritten.".into(),
            );
        }
        temporary
            .persist(&absolute)
            .map_err(|e| format!("Cannot finish save: {}", e.error))?;
        Ok(())
    }
}

pub(crate) fn safe_file_path(
    root: &Path,
    relative: &Path,
    create_parents: bool,
) -> Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Notes must stay inside the vault. Use a relative Markdown path.".into());
    }
    let mut parent = root.to_owned();
    if let Some(parents) = relative.parent() {
        for part in parents.components() {
            parent.push(part);
            match fs::symlink_metadata(&parent) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err("Linked folders cannot be edited.".into());
                }
                Ok(metadata) if !metadata.is_dir() => {
                    return Err("A parent path is not a folder.".into());
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && !create_parents => {
                    parent.pop();
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && create_parents => {
                    fs::create_dir(&parent).map_err(|e| format!("Cannot create folder: {e}"))?;
                }
                Err(error) => return Err(format!("Cannot access folder: {error}")),
            }
        }
    }
    if !parent
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(root)
    {
        return Err("Path is outside this vault.".into());
    }
    let absolute = root.join(relative);
    if let Ok(metadata) = fs::symlink_metadata(&absolute)
        && metadata.file_type().is_symlink()
    {
        return Err("Linked files cannot be edited.".into());
    }
    Ok(absolute)
}

pub(crate) fn prepare_file(
    absolute: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<NamedTempFile> {
    let parent = absolute.parent().ok_or("Invalid note path")?;
    let mut temporary =
        NamedTempFile::new_in(parent).map_err(|e| format!("Cannot prepare save: {e}"))?;
    temporary
        .write_all(bytes)
        .map_err(|e| format!("Cannot write note: {e}"))?;
    if let Some(permissions) = permissions {
        temporary
            .as_file()
            .set_permissions(permissions)
            .map_err(|e| e.to_string())?;
    }
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| format!("Cannot flush note: {e}"))?;
    Ok(temporary)
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

pub fn is_text_document(path: &Path) -> bool {
    if let Some(name) = path.file_name().and_then(|name| name.to_str())
        && [
            "makefile",
            "dockerfile",
            "cmakelists.txt",
            "justfile",
            "license",
        ]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return true;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "md" | "txt"
                    | "excalidraw"
                    | "rs"
                    | "py"
                    | "pyw"
                    | "js"
                    | "mjs"
                    | "cjs"
                    | "jsx"
                    | "ts"
                    | "tsx"
                    | "c"
                    | "h"
                    | "cpp"
                    | "cc"
                    | "cxx"
                    | "hpp"
                    | "hxx"
                    | "cs"
                    | "java"
                    | "kt"
                    | "kts"
                    | "go"
                    | "rb"
                    | "php"
                    | "swift"
                    | "m"
                    | "mm"
                    | "scala"
                    | "clj"
                    | "cljs"
                    | "ex"
                    | "exs"
                    | "erl"
                    | "hrl"
                    | "hs"
                    | "lua"
                    | "r"
                    | "jl"
                    | "pl"
                    | "pm"
                    | "ps1"
                    | "psm1"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "fish"
                    | "bat"
                    | "cmd"
                    | "html"
                    | "htm"
                    | "css"
                    | "scss"
                    | "sass"
                    | "less"
                    | "xml"
                    | "xsl"
                    | "xsd"
                    | "json"
                    | "jsonc"
                    | "toml"
                    | "yaml"
                    | "yml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "properties"
                    | "env"
                    | "sql"
                    | "graphql"
                    | "gql"
                    | "proto"
                    | "tex"
                    | "bib"
                    | "rst"
                    | "adoc"
                    | "log"
                    | "csv"
                    | "tsv"
                    | "nix"
                    | "zig"
                    | "v"
                    | "sv"
                    | "vhd"
                    | "vhdl"
                    | "svelte"
                    | "vue"
                    | "elm"
                    | "dart"
                    | "ipynb"
            )
        })
}

pub fn file_title(path: &Path) -> String {
    (if is_markdown(path) {
        path.file_stem()
    } else {
        path.file_name()
    })
    .unwrap_or_default()
    .to_string_lossy()
    .into_owned()
}

fn reference_spans(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let maths = if text.contains('$') {
        crate::math::spans(text)
    } else {
        Vec::new()
    };
    let mut links = wiki_spans_outside(text, &maths);
    let wiki_ranges: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    for (event, range) in Parser::new_ext(
        &text[body..],
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES,
    )
    .into_offset_iter()
    {
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event {
            let range = body + range.start..body + range.end;
            if maths
                .iter()
                .any(|math| math.range.start < range.end && math.range.end > range.start)
                || wiki_ranges
                    .iter()
                    .any(|wiki| wiki.start < range.end && wiki.end > range.start)
            {
                continue;
            }
            links.push((range, dest_url.into_string()));
        }
    }
    links.sort_by_key(|(range, _)| (range.start, range.end));
    links
}

pub fn wiki_spans(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    wiki_spans_in_prose(text, None)
}

/// `wiki_spans` for a caller that already parsed `text`'s math.
pub fn wiki_spans_outside(
    text: &str,
    maths: &[crate::math::Span],
) -> Vec<(std::ops::Range<usize>, String)> {
    wiki_spans_in_prose(text, Some(maths))
}

fn wiki_spans_in_prose(
    text: &str,
    maths: Option<&[crate::math::Span]>,
) -> Vec<(std::ops::Range<usize>, String)> {
    use pulldown_cmark::{Event, Parser, Tag};
    if !text.contains("[[") {
        return Vec::new();
    }
    // Parse code and math together on vault scans. Only Markdown can tell
    // indented code from list continuations, or match code across lines.
    let mut literals = Vec::new();
    if text.contains(['`', '\t'])
        || text.contains("~~~")
        || text.contains("    ")
        || (maths.is_none() && text.contains('$'))
    {
        for (event, range) in
            Parser::new_ext(text, crate::editor::markdown_options()).into_offset_iter()
        {
            if matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_)))
                || (maths.is_none() && crate::math::span(text, &event, range.clone()).is_some())
            {
                literals.push(range);
            }
        }
    }
    let mut literals = literals.as_slice();
    let maths = maths.unwrap_or_default();
    let mut links = Vec::new();
    for line in text.lines() {
        let offset = line.as_ptr() as usize - text.as_ptr() as usize;
        let bytes = line.as_bytes();
        let mut cursor = 0;
        while cursor < bytes.len() {
            if bytes[cursor] == b'\\' {
                cursor += 2;
                continue;
            }
            if bytes[cursor] == b'[' && line[cursor..].starts_with("[[") {
                while let Some((range, rest)) = literals.split_first() {
                    if range.end > offset + cursor {
                        break;
                    }
                    literals = rest;
                }
                if let Some(range) = literals
                    .first()
                    .filter(|range| range.start <= offset + cursor)
                {
                    cursor = range.end - offset;
                    continue;
                }
                let Some(end) = line[cursor + 2..].find("]]") else {
                    break;
                };
                let end = cursor + 2 + end;
                let target = line[cursor + 2..end].trim();
                if !target.is_empty()
                    && literals
                        .first()
                        .is_none_or(|range| range.start >= offset + end + 2)
                    && !maths.iter().any(|math| {
                        math.range.start < offset + end + 2 && math.range.end > offset + cursor
                    })
                {
                    // Markdown tables escape the alias separator: [[Note\|Label]].
                    links.push((
                        offset + cursor..offset + end + 2,
                        target.replace("\\|", "|"),
                    ));
                }
                cursor = end + 2;
                continue;
            }
            cursor += 1;
        }
    }
    links
}

pub fn wiki_links(text: &str) -> Vec<String> {
    wiki_spans(text)
        .into_iter()
        .map(|(_, target)| target)
        .collect()
}

/// Note links in document order, with the text shown to the reader.
pub fn outgoing_links(text: &str) -> Vec<(String, String)> {
    reference_spans(text)
        .into_iter()
        .filter_map(|(range, target)| {
            let source = &text[range];
            if source.starts_with('!')
                || target.split_once(':').is_some_and(|(scheme, _)| {
                    let mut chars = scheme.chars();
                    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
                        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                })
            {
                return None;
            }
            let label = LinkedMention {
                path: PathBuf::new(),
                range: 0..0,
                line: 0,
                before: String::new(),
                link: source.to_owned(),
                after: String::new(),
            }
            .label();
            Some((target, label))
        })
        .collect()
}
