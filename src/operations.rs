//! Guarded note/folder moves and operating-system Trash integration.
use crate::{
    paths::{self, moved_path},
    vault::{Document, Result, Vault, wiki_spans},
};
use pulldown_cmark::{Event, Parser, Tag};
use std::path::{Path, PathBuf};

struct Rewrite {
    document: Document,
    changes: Vec<LinkChange>,
}
struct LinkChange {
    range: std::ops::Range<usize>,
    replacement: String,
    target: String,
    destination: PathBuf,
}
pub struct LinkUpdates {
    root: PathBuf,
    path: PathBuf,
    rewrites: Vec<Rewrite>,
}

pub struct MovedEntries {
    pub paths: Vec<(PathBuf, PathBuf)>,
    pub updates: LinkUpdates,
}

impl LinkUpdates {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn counts(&self) -> (usize, usize) {
        (
            self.rewrites
                .iter()
                .map(|rewrite| rewrite.changes.len())
                .sum(),
            self.rewrites.len(),
        )
    }
}
pub struct RenamePlan {
    from: PathBuf,
    to: PathBuf,
    source: Vec<Document>,
    kind: MoveKind,
    metadata: std::fs::Metadata,
    entries: Vec<(PathBuf, bool)>,
    rewrites: Vec<Rewrite>,
}

#[derive(PartialEq, Eq)]
enum MoveKind {
    Note,
    Image,
    Folder,
}
pub struct RenameOutcome {
    pub path: PathBuf,
    pub updated_notes: usize,
    pub warnings: Vec<String>,
}

impl Vault {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn duplicate_folder(&mut self, from: &Path) -> Result<PathBuf> {
        self.duplicate_folder_cancellable(from, || false)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn duplicate_folder_cancellable(
        &mut self,
        from: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<PathBuf> {
        self.copy_folder_into(from, from.parent().unwrap_or(Path::new("")), cancelled)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn copy_folder_into(
        &mut self,
        from: &Path,
        parent: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<PathBuf> {
        if parent.starts_with(from) {
            return Err("Choose a destination outside the copied folder.".into());
        }
        let check = || {
            if cancelled() {
                Err("Folder copying cancelled.".to_owned())
            } else {
                Ok(())
            }
        };
        check()?;
        if from.as_os_str().is_empty() || !self.folders.iter().any(|path| path == from) {
            return Err("Choose an existing folder inside this vault.".into());
        }
        let original = self.folder_path(from)?;
        let metadata = std::fs::symlink_metadata(&original).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Choose an existing folder inside this vault.".into());
        }
        let entries = folder_entries(&original)?;
        if !entries
            .first()
            .is_some_and(|(relative, directory)| relative.as_os_str().is_empty() && *directory)
        {
            return Err(
                "The source is no longer a folder. Refresh the vault and try again.".into(),
            );
        }
        let snapshot = entries
            .iter()
            .map(|(relative, directory)| {
                let metadata = std::fs::symlink_metadata(original.join(relative))
                    .map_err(|error| format!("Cannot inspect folder: {error}"))?;
                Ok((relative.clone(), *directory, metadata))
            })
            .collect::<Result<Vec<_>>>()?;
        let parent_absolute = if parent.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.folder_path(parent)?
        };
        let filename = from.file_name().ok_or("Choose a folder.")?;
        let staging = tempfile::Builder::new()
            .prefix(".rustidian-copy-")
            .tempdir_in(&parent_absolute)
            .map_err(|error| format!("Cannot copy folder: {error}"))?;
        let copied = (|| -> Result<(PathBuf, Vault)> {
            for (relative, directory, expected) in &snapshot {
                check()?;
                if relative.as_os_str().is_empty() {
                    continue;
                }
                let source = original.join(relative);
                let target = staging.path().join(relative);
                if *directory {
                    std::fs::create_dir(&target)
                        .map_err(|error| format!("Cannot copy folder: {error}"))?;
                } else {
                    let current =
                        std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
                    if !same_move_source(expected, &current) {
                        return Err("The source folder changed while copying. Try again.".into());
                    }
                    std::fs::copy(&source, &target)
                        .map_err(|error| format!("Cannot copy folder: {error}"))?;
                }
            }
            if folder_entries(&original)? != entries {
                return Err("The source folder changed while copying. Try again.".into());
            }
            for (relative, directory, expected) in &snapshot {
                let current = std::fs::symlink_metadata(original.join(relative))
                    .map_err(|error| error.to_string())?;
                if current.permissions() != expected.permissions()
                    || (*directory && (!current.is_dir() || current.file_type().is_symlink()))
                    || (!*directory && !same_move_source(expected, &current))
                {
                    return Err("The source folder changed while copying. Try again.".into());
                }
            }
            // Index only the new tree, while it is still private and unpublished.
            let index = Vault::open(staging.path())?;
            check()?;
            for (relative, directory, metadata) in snapshot.iter().rev() {
                if *directory {
                    std::fs::set_permissions(staging.path().join(relative), metadata.permissions())
                        .map_err(|error| format!("Cannot copy folder permissions: {error}"))?;
                }
            }
            for counter in 0..u64::MAX {
                check()?;
                // A directory's dots are part of its name, not a file extension.
                let mut name = filename.to_os_string();
                if counter > 0 {
                    name.push(format!(" {counter}"));
                }
                let destination = parent.join(name);
                let absolute = self.folder_path(&destination)?;
                match std::fs::symlink_metadata(&absolute) {
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("Cannot check copy destination: {error}")),
                }
                match rename_noreplace(staging.path(), &absolute) {
                    Ok(()) => return Ok((destination, index)),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(format!("Cannot copy folder: {error}")),
                }
            }
            Err("No available folder name was found.".into())
        })();
        let (destination, index) = match copied {
            Ok(result) => result,
            Err(error) => {
                // Restore owner access in our staging tree so its guard can clean
                // up even after copying read-only directory permissions.
                use std::os::unix::fs::PermissionsExt;
                for (relative, directory, _) in &snapshot {
                    if *directory {
                        let _ = std::fs::set_permissions(
                            staging.path().join(relative),
                            std::fs::Permissions::from_mode(0o700),
                        );
                    }
                }
                return Err(error);
            }
        };
        let _ = staging.keep();
        Ok(self.commit_folder_copy(destination, index))
    }

    /// Merge only the prepared subtree; unrelated notes and guest tabs keep their current state.
    pub fn commit_folder_copy(&mut self, destination: PathBuf, index: Vault) -> PathBuf {
        self.notes
            .retain(|note| !note.path.starts_with(&destination));
        self.attachments
            .retain(|path| !path.starts_with(&destination));
        self.folders.retain(|path| !path.starts_with(&destination));
        self.notes.extend(index.notes.into_iter().map(|mut note| {
            note.path = destination.join(&note.path);
            note
        }));
        self.attachments.extend(
            index
                .attachments
                .into_iter()
                .map(|path| destination.join(path)),
        );
        self.folders.push(destination.clone());
        self.folders
            .extend(index.folders.into_iter().map(|path| destination.join(path)));
        self.warnings.extend(
            index
                .warnings
                .into_iter()
                .map(|warning| format!("{}: {warning}", destination.display())),
        );
        self.notes.sort_by(|a, b| a.path.cmp(&b.path));
        self.attachments.sort();
        self.attachments.dedup();
        self.folders.sort();
        self.folders.dedup();
        self.rebuild_lookup();
        destination
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn duplicate_folder(&mut self, _from: &Path) -> Result<PathBuf> {
        Err("Guarded folder copying is currently available on Linux and macOS.".into())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn duplicate_folder_cancellable(
        &mut self,
        from: &Path,
        _cancelled: impl Fn() -> bool,
    ) -> Result<PathBuf> {
        self.duplicate_folder(from)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn copy_folder_into(
        &mut self,
        from: &Path,
        _parent: &Path,
        _cancelled: impl Fn() -> bool,
    ) -> Result<PathBuf> {
        self.duplicate_folder(from)
    }

    /// Validate the complete selection before a batch changes anything. A selected
    /// folder owns its descendants, so they are never moved or trashed twice.
    pub fn selected_entries(&self, sources: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let mut paths = sources.to_vec();
        paths.sort();
        paths.dedup();
        paths.retain(|path| {
            !sources
                .iter()
                .any(|parent| parent != path && path.starts_with(parent))
        });
        for path in &paths {
            if path.as_os_str().is_empty() || crate::vault::is_ignored_path(path) {
                return Err("Choose visible files or folders inside this vault.".into());
            }
            let absolute = if self.folders.contains(path) {
                self.folder_path(path)?
            } else {
                self.safe_file_path(path, false)?
            };
            let metadata =
                std::fs::symlink_metadata(absolute).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink()
                || (self.folders.contains(path) && !metadata.is_dir())
                || (!self.folders.contains(path) && !metadata.is_file())
            {
                return Err(format!(
                    "{} is no longer a file or folder in this vault.",
                    path.display()
                ));
            }
        }
        Ok(paths)
    }

    pub fn begin_move_entries(
        &mut self,
        sources: &[PathBuf],
        folder: &Path,
        create: bool,
    ) -> Result<Option<MovedEntries>> {
        let sources = self.selected_entries(sources)?;
        if sources.iter().any(|source| folder.starts_with(source)) {
            return Err("A selection cannot be moved into itself or one of its folders.".into());
        }
        if crate::vault::is_ignored_path(folder)
            || folder
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("Choose a visible folder inside this vault.".into());
        }
        // The existing safe-path routine checks every ancestor and rejects links.
        let destination = self.safe_file_path(&folder.join("Untitled.md"), create)?;
        let parent = destination.parent().ok_or("Choose a folder.")?;
        let metadata = std::fs::symlink_metadata(parent)
            .map_err(|_| "This folder does not exist. Use Shift+Enter to create it.")?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Choose a real folder inside this vault.".into());
        }
        let mut plans = Vec::new();
        let mut moves = Vec::new();
        let mut reserved = std::collections::BTreeSet::new();
        for source in sources {
            if source.parent() == Some(folder) {
                continue;
            }
            let filename = source.file_name().ok_or("Choose a file or folder.")?;
            let is_folder = self.folders.contains(&source);
            let mut target = folder.join(filename);
            let mut counter = 0u64;
            while reserved.contains(&target)
                || self
                    .root
                    .join(&target)
                    .try_exists()
                    .map_err(|error| error.to_string())?
            {
                counter += 1;
                let name = if is_folder {
                    format!("{} {counter}", filename.to_string_lossy())
                } else if let Some(extension) = source.extension() {
                    format!(
                        "{} {counter}.{}",
                        source.file_stem().unwrap().to_string_lossy(),
                        extension.to_string_lossy()
                    )
                } else {
                    return Err("A file with this name already exists at the destination.".into());
                };
                target = folder.join(name);
            }
            let plan = self.plan_entry_move(&source, &target, false)?;
            moves.push((source, target.clone(), is_folder));
            reserved.insert(target);
            plans.push(plan);
        }
        if plans.is_empty() {
            return Ok(None);
        }
        let mut rewrites = self.plan_link_moves(&moves, true)?;
        let mut completed = Vec::<(PathBuf, PathBuf)>::new();
        for plan in plans {
            let from = plan.from.clone();
            let to = plan.to.clone();
            if let Err(error) = self.begin_rename(plan) {
                let mut rollback_errors = Vec::new();
                for (original, moved) in completed.iter().rev() {
                    let rollback = self
                        .plan_entry_move(moved, original, false)
                        .and_then(|plan| self.begin_rename(plan));
                    if let Err(failure) = rollback {
                        rollback_errors.push(format!(
                            "{} remains at {}: {failure}",
                            original.display(),
                            moved.display()
                        ));
                    }
                }
                return Err(if rollback_errors.is_empty() {
                    format!("No items moved: {error}")
                } else {
                    format!("Move interrupted: {error}. {}", rollback_errors.join("; "))
                });
            }
            completed.push((from, to));
        }
        for rewrite in &mut rewrites {
            for (from, to, is_folder) in &moves {
                let next = moved_path(&rewrite.document.path, from, to, *is_folder);
                if next != rewrite.document.path {
                    rewrite.document.path = next;
                    break;
                }
            }
        }
        self.folders.extend(
            folder
                .ancestors()
                .filter(|path| !path.as_os_str().is_empty())
                .map(Path::to_owned),
        );
        self.folders.sort();
        self.folders.dedup();
        Ok(Some(MovedEntries {
            paths: completed,
            updates: LinkUpdates {
                root: self.root.clone(),
                path: folder.to_owned(),
                rewrites,
            },
        }))
    }

    pub fn create_folder(&mut self, relative: &Path) -> Result<()> {
        let absolute = self.folder_path(relative)?;
        std::fs::create_dir(&absolute).map_err(|error| format!("Cannot create folder: {error}"))?;
        self.folders.push(relative.to_owned());
        self.folders.sort();
        Ok(())
    }

    pub(crate) fn folder_path(&self, relative: &Path) -> Result<PathBuf> {
        if relative.as_os_str().is_empty()
            || relative.components().any(|part| match part {
                std::path::Component::Normal(name) => {
                    name.to_string_lossy().starts_with('.')
                        || matches!(
                            name.to_str(),
                            Some("node_modules" | "target" | "vendor" | "dist" | "build")
                        )
                }
                _ => true,
            })
        {
            return Err("Choose a visible folder path inside this vault.".into());
        }
        let mut parent = self.root.clone();
        if let Some(parents) = relative.parent() {
            for part in parents.components() {
                parent.push(part);
                let metadata = std::fs::symlink_metadata(&parent)
                    .map_err(|_| "Choose an existing parent folder.".to_owned())?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err("Choose an existing folder inside this vault.".into());
                }
            }
        }
        Ok(self.root.join(relative))
    }

    pub fn begin_move_file(
        &mut self,
        from: &Path,
        folder: &Path,
        create_folder: bool,
    ) -> Result<Option<LinkUpdates>> {
        if crate::vault::is_ignored_path(from)
            || !(crate::vault::is_text_document(from) || crate::assets::is_image(from))
            || crate::vault::is_ignored_path(folder)
            || folder
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("Choose a visible file and relative folder inside this vault.".into());
        }
        let source = self.safe_file_path(from, false)?;
        let expected = std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
        if !expected.is_file() || expected.file_type().is_symlink() {
            return Err("Choose an existing file inside this vault.".into());
        }
        let filename = from.file_name().ok_or("Choose a file first.")?;
        let first = folder.join(filename);
        if !folder.as_os_str().is_empty() {
            self.safe_file_path(folder, false)?;
        }
        match std::fs::symlink_metadata(self.root.join(folder)) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("Choose a real folder inside this vault.".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create_folder => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err("This folder does not exist. Use Shift+Enter to create it.".into());
            }
            Err(error) => return Err(error.to_string()),
        }
        if first == from {
            return Ok(None);
        }
        let stem = from
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("Invalid file name.")?;
        let extension = from.extension().and_then(|name| name.to_str());
        for counter in 0_u64.. {
            let destination = if counter == 0 {
                first.clone()
            } else {
                // "Makefile 1" would no longer count as a text document, so an
                // extension-less file keeps its name or stays where it is.
                let Some(extension) = extension else {
                    return Err("A file with this name already exists in that folder.".into());
                };
                folder.join(format!("{stem} {counter}.{extension}"))
            };
            let absolute = self.root.join(&destination);
            match std::fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let current = std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
            if !same_move_source(&expected, &current) {
                return Err("The source changed outside the app. Nothing was moved.".into());
            }
            let attempt = self.plan_rename(from, &destination).and_then(|plan| {
                let current =
                    std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
                if !same_move_source(&expected, &current) {
                    return Err("The source changed outside the app. Nothing was moved.".into());
                }
                self.begin_rename(plan)
            });
            match attempt {
                Ok(mut updates) => {
                    for rewrite in &mut updates.rewrites {
                        rewrite.changes.retain(|change| {
                            self.resolve_destination(&rewrite.document.path, &change.target)
                                .as_deref()
                                != Some(change.destination.as_path())
                        });
                    }
                    updates
                        .rewrites
                        .retain(|rewrite| !rewrite.changes.is_empty());
                    return Ok(Some(updates));
                }
                Err(_)
                    if std::fs::symlink_metadata(&absolute).is_ok()
                        && std::fs::symlink_metadata(&source)
                            .is_ok_and(|current| same_move_source(&expected, &current)) => {}
                Err(error) => return Err(error),
            }
        }
        Err("Cannot find an available destination name.".into())
    }

    pub fn plan_rename(&self, from: &Path, to: &Path) -> Result<RenamePlan> {
        self.plan_entry_move(from, to, true)
    }

    fn plan_entry_move(&self, from: &Path, to: &Path, links: bool) -> Result<RenamePlan> {
        if from == to {
            return Err("Choose a different name.".into());
        }
        if crate::vault::is_ignored_path(to) {
            return Err("Choose a visible destination inside this vault.".into());
        }
        let folder = self.folders.iter().any(|path| path == from);
        let attachment = self.attachments.iter().any(|path| path == from);
        let image = attachment && crate::assets::is_image(from);
        let kind = if folder {
            MoveKind::Folder
        } else if attachment {
            MoveKind::Image
        } else {
            MoveKind::Note
        };
        if image
            && !from
                .extension()
                .and_then(|value| value.to_str())
                .zip(to.extension().and_then(|value| value.to_str()))
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err("Keep the image filename extension when renaming or moving it.".into());
        }
        if attachment && !image && !crate::vault::is_text_document(to) {
            return Err("Keep a text filename extension when renaming a text file.".into());
        }
        if folder && to.starts_with(from) {
            return Err("A folder cannot move inside itself.".into());
        }
        let original = if folder {
            self.folder_path(from)?
        } else if attachment {
            self.safe_file_path(from, false)?
        } else {
            self.safe_path(from, false)?
        };
        let metadata = std::fs::symlink_metadata(&original)
            .map_err(|error| format!("Cannot read source: {error}"))?;
        if metadata.file_type().is_symlink()
            || (folder && !metadata.is_dir())
            || (attachment && !metadata.is_file())
        {
            return Err("Choose an existing file or folder inside this vault.".into());
        }
        let entries = if folder {
            folder_entries(&original)?
        } else {
            Vec::new()
        };
        let source = if folder {
            self.notes
                .iter()
                .filter(|note| note.path.starts_with(from))
                .map(|note| self.read(&note.path))
                .collect::<Result<Vec<_>>>()?
        } else if attachment {
            Vec::new()
        } else {
            vec![self.read(from)?]
        };
        let destination = if folder {
            self.folder_path(to)?
        } else if attachment {
            self.safe_file_path(to, false)?
        } else {
            self.safe_path(to, false)?
        };
        if destination
            .try_exists()
            .map_err(|error| format!("Cannot check destination: {error}"))?
        {
            return Err("A file or folder already exists at this destination.".into());
        }
        let rewrites = if links {
            self.plan_link_moves(&[(from.to_owned(), to.to_owned(), folder)], false)?
        } else {
            Vec::new()
        };
        Ok(RenamePlan {
            from: from.to_owned(),
            to: to.to_owned(),
            source,
            kind,
            metadata,
            entries,
            rewrites,
        })
    }

    fn plan_link_moves(
        &self,
        moves: &[(PathBuf, PathBuf, bool)],
        batch: bool,
    ) -> Result<Vec<Rewrite>> {
        let relocate = |path: &Path| {
            moves
                .iter()
                .find_map(|(from, to, folder)| {
                    let next = moved_path(path, from, to, *folder);
                    (next != path).then_some(next)
                })
                .unwrap_or_else(|| path.to_owned())
        };
        // A new name can shadow both a rewritten link and an untouched short link.
        // Project only the affected filenames, without copying note contents.
        let mut projected = std::collections::HashMap::new();
        for note in &self.notes {
            let destination = relocate(&note.path);
            if destination != note.path
                && let Some(name) = destination.file_name()
            {
                projected
                    .entry(name.to_owned())
                    .or_insert_with(std::collections::HashSet::new)
                    .insert(destination);
            }
        }
        for note in &self.notes {
            if let Some(paths) = note
                .path
                .file_name()
                .and_then(|name| projected.get_mut(name))
                && relocate(&note.path) == note.path
            {
                paths.insert(note.path.clone());
            }
        }
        let shadowed = |from: &Path, target: &str, intended: &Path| {
            let Some(paths) = intended.file_name().and_then(|name| projected.get(name)) else {
                return false;
            };
            if paths.len() < 2 {
                return false;
            }
            let name = target.split(['#', '|']).next().unwrap().trim();
            !name.is_empty()
                && Self::resolve_note_path(from, name, |path| paths.contains(path), |_| None)
                    .as_deref()
                    != Some(intended)
        };
        let mut rewrites = Vec::new();
        for note in &self.notes {
            // A path-only listing carries no note text while the content index
            // builds; read the note's file so link rewriting never plans against
            // an empty note.
            let complete = if note.text.is_empty() {
                self.read(&note.path)?.text
            } else {
                note.text.clone()
            };
            let text = complete.as_str();
            let note_destination = relocate(&note.path);
            let mut changes = Vec::new();
            for (range, target) in wiki_spans(text) {
                if let Some(resolved) = self.resolve_destination(&note.path, &target)
                    && (relocate(&resolved) != resolved
                        || shadowed(&note_destination, &target, &resolved)
                        || (note_destination != note.path
                            && (batch
                                || self.resolve_destination(&note_destination, &target)
                                    != Some(resolved.clone()))))
                {
                    let name = target.split('|').next().unwrap();
                    let fragment = name.split_once('#').map(|(_, value)| value);
                    let destination = relocate(&resolved);
                    let mut link = paths::wiki_destination(&destination);
                    if batch || shadowed(&note_destination, &link, &destination) {
                        link = paths::wiki_destination(&paths::relative_path(
                            &note_destination,
                            &destination,
                        ));
                    }
                    if !paths::wiki_path_supported(&destination) {
                        return Err("This destination would break wiki links. Choose another name without separators such as # or |.".into());
                    }
                    if let Some(fragment) = fragment {
                        link.push('#');
                        link.push_str(fragment);
                    }
                    let raw_target = &text[range.start + 2..range.end - 2];
                    if let Some((raw_name, alias)) = raw_target.split_once('|') {
                        if raw_name.ends_with('\\') {
                            link.push('\\');
                        }
                        link.push('|');
                        link.push_str(alias);
                    }
                    changes.push(LinkChange {
                        range,
                        replacement: format!("[[{link}]]"),
                        target,
                        destination,
                    });
                }
            }
            let parser = Parser::new(text);
            let mut markdown_links = Vec::new();
            for (_, definition) in parser.reference_definitions().iter() {
                let raw = &text[definition.span.clone()];
                if let Some(start) =
                    label_end(raw).filter(|end| raw.as_bytes().get(end + 1) == Some(&b':'))
                    && let Some(range) = destination_range(text, definition.span.clone(), start + 2)
                {
                    markdown_links.push((definition.dest.to_string(), range));
                }
            }
            for (event, range) in parser.into_offset_iter() {
                if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) =
                    event
                {
                    let raw = &text[range.clone()];
                    if let Some(start) =
                        label_end(raw).filter(|end| raw.as_bytes().get(end + 1) == Some(&b'('))
                        && let Some(range) = destination_range(text, range, start + 2)
                    {
                        markdown_links.push((dest_url.into_string(), range));
                    }
                }
            }
            for (url, range) in markdown_links {
                if let Some(resolved) = self.resolve_destination(&note.path, &url)
                    && (relocate(&resolved) != resolved
                        || note_destination != note.path
                        || shadowed(&note_destination, &url, &resolved))
                {
                    let relocated = relocate(&resolved);
                    let mut destination =
                        paths::markdown_destination(&note_destination, &relocated);
                    if let Some((_, fragment)) = url.split_once('#') {
                        destination.push('#');
                        destination.push_str(fragment);
                    }
                    changes.push(LinkChange {
                        range,
                        replacement: destination,
                        target: url,
                        destination: relocated,
                    });
                }
            }
            if changes.is_empty() {
                continue;
            }
            let document = self.read(&note.path)?;
            if document.text != text {
                return Err(format!(
                    "{} changed outside the app. Refresh the vault before renaming.",
                    note.path.display()
                ));
            }
            changes.sort_by_key(|change| change.range.start);
            if changes
                .windows(2)
                .any(|pair| pair[0].range.end > pair[1].range.start)
            {
                return Err(format!(
                    "Overlapping links in {} need review before renaming.",
                    note.path.display()
                ));
            }
            rewrites.push(Rewrite { document, changes });
        }
        Ok(rewrites)
    }

    pub fn rename_note(&mut self, plan: RenamePlan) -> Result<RenameOutcome> {
        let updates = self.begin_rename(plan)?;
        Ok(self.finish_link_updates(updates))
    }

    fn begin_rename(&mut self, plan: RenamePlan) -> Result<LinkUpdates> {
        let folder = plan.kind == MoveKind::Folder;
        let image = plan.kind == MoveKind::Image;
        let original = if folder {
            self.folder_path(&plan.from)?
        } else if image {
            self.safe_file_path(&plan.from, false)?
        } else {
            self.safe_path(&plan.from, false)?
        };
        for source in &plan.source {
            if self.read(&source.path)?.text != source.text {
                return Err("The source changed outside the app. Nothing was renamed.".into());
            }
        }
        if folder && folder_entries(&original)? != plan.entries {
            return Err("The folder contents changed outside the app. Nothing was renamed.".into());
        }
        for rewrite in &plan.rewrites {
            if self.read(&rewrite.document.path)?.text != rewrite.document.text {
                return Err(format!(
                    "{} changed outside the app. Nothing was renamed.",
                    rewrite.document.path.display()
                ));
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = std::fs::symlink_metadata(&original)
                .map_err(|error| format!("Cannot read source: {error}"))?;
            if metadata.dev() != plan.metadata.dev() || metadata.ino() != plan.metadata.ino() {
                return Err("The source was replaced outside the app. Nothing was renamed.".into());
            }
            if image
                && (metadata.len() != plan.metadata.len()
                    || metadata.modified().ok() != plan.metadata.modified().ok())
            {
                return Err("The image changed outside the app. Nothing was renamed.".into());
            }
            let destination = if folder {
                self.folder_path(&plan.to)?
            } else if image {
                self.safe_file_path(&plan.to, true)?
            } else {
                self.safe_path(&plan.to, true)?
            };
            rename_noreplace(&original, &destination)
                .map_err(|error| format!("Cannot rename file or folder: {error}"))?;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        return Err("Guarded renaming is currently available on Linux and macOS.".into());
        for note in &mut self.notes {
            // Mutating an unchanged path would copy the entire shared note.
            if note.path == plan.from || (folder && note.path.starts_with(&plan.from)) {
                note.path = moved_path(&note.path, &plan.from, &plan.to, folder);
            }
        }
        if folder {
            for path in &mut self.folders {
                *path = moved_path(path, &plan.from, &plan.to, true);
            }
            self.folders.sort();
        } else {
            self.folders.extend(
                plan.to
                    .ancestors()
                    .skip(1)
                    .filter(|path| !path.as_os_str().is_empty())
                    .map(Path::to_owned),
            );
            self.folders.sort();
            self.folders.dedup();
        }
        for path in &mut self.attachments {
            *path = moved_path(path, &plan.from, &plan.to, folder);
        }
        self.rebuild_lookup();
        let rewrites = plan
            .rewrites
            .into_iter()
            .map(|mut rewrite| {
                rewrite.document.path =
                    moved_path(&rewrite.document.path, &plan.from, &plan.to, folder);
                rewrite
            })
            .collect();
        Ok(LinkUpdates {
            root: self.root.clone(),
            path: plan.to,
            rewrites,
        })
    }

    pub fn finish_link_updates(&mut self, updates: LinkUpdates) -> RenameOutcome {
        let mut outcome = RenameOutcome {
            path: updates.path,
            updated_notes: 0,
            warnings: Vec::new(),
        };
        if updates.root != self.root {
            outcome
                .warnings
                .push("No links updated: this move belongs to a different vault.".into());
            return outcome;
        }
        for mut rewrite in updates.rewrites {
            for change in rewrite.changes.into_iter().rev() {
                rewrite
                    .document
                    .text
                    .replace_range(change.range, &change.replacement);
            }
            match self.save(&mut rewrite.document) {
                Ok(()) => outcome.updated_notes += 1,
                Err(error) => outcome
                    .warnings
                    .push(format!("{}: {error}", rewrite.document.path.display())),
            }
        }
        self.notes
            .sort_by_key(|note| note.path.to_string_lossy().to_lowercase());
        self.rebuild_lookup();
        outcome
    }

    /// Moves a note, attachment or folder (with everything inside) to the system Trash.
    pub fn trash_entry(&mut self, path: &Path) -> Result<()> {
        let folder = self.folders.iter().any(|folder| folder == path);
        let absolute = if folder || self.attachments.iter().any(|attachment| attachment == path) {
            self.safe_file_path(path, false)?
        } else {
            self.safe_path(path, false)?
        };
        let metadata = std::fs::symlink_metadata(&absolute)
            .map_err(|_| "Choose an existing file or folder.".to_owned())?;
        if metadata.file_type().is_symlink() || metadata.is_dir() != folder {
            return Err("Choose an existing file or folder.".into());
        }
        trash::delete(&absolute)
            .map_err(|error| format!("Cannot move to system Trash: {error}"))?;
        self.notes.retain(|note| !note.path.starts_with(path));
        self.attachments
            .retain(|attachment| !attachment.starts_with(path));
        self.folders.retain(|entry| !entry.starts_with(path));
        self.rebuild_lookup();
        Ok(())
    }
}

// Find the label boundary before looking for a destination. Titles can contain
// the same delimiters, and inline code can contain brackets inside the label.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat, renameat_with};
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // A mount can reject the no-replace flag while accepting plain rename.
        // Reserve the name exclusively first, including on mounts without hard links.
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS | rustix::io::Errno::OPNOTSUPP) => {
            use std::fs;
            use std::os::unix::fs::MetadataExt;
            let directory = fs::symlink_metadata(from)?.is_dir();
            let reserved = if directory {
                fs::create_dir(to)?;
                fs::symlink_metadata(to)?
            } else {
                fs::File::create_new(to)?.metadata()?
            };
            let result = renameat(CWD, from, CWD, to).map_err(std::io::Error::from);
            if result.is_err()
                && fs::symlink_metadata(to).is_ok_and(|current| {
                    current.dev() == reserved.dev() && current.ino() == reserved.ino()
                })
            {
                if directory {
                    let _ = fs::remove_dir(to);
                } else {
                    let _ = fs::remove_file(to);
                }
            }
            result
        }
        Err(error) => Err(std::io::Error::from(error)),
    }
}

fn same_move_source(expected: &std::fs::Metadata, current: &std::fs::Metadata) -> bool {
    let same = current.is_file()
        && !current.file_type().is_symlink()
        && expected.len() == current.len()
        && expected.modified().ok() == current.modified().ok();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        same && expected.dev() == current.dev() && expected.ino() == current.ino()
    }
    #[cfg(not(unix))]
    {
        same
    }
}

fn folder_entries(root: &Path) -> Result<Vec<(PathBuf, bool)>> {
    let mut entries = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|error| format!("Cannot inspect folder: {error}"))?;
        let kind = entry.file_type();
        if !kind.is_dir() && !kind.is_file() {
            return Err("Choose a folder without linked or special files.".into());
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|error| error.to_string())?;
        entries.push((relative.to_owned(), kind.is_dir()));
    }
    entries.sort();
    Ok(entries)
}

fn label_end(raw: &str) -> Option<usize> {
    let bytes = raw.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'!'));
    if bytes.get(index) != Some(&b'[') {
        return None;
    }
    index += 1;
    let mut depth = 1;
    let code: Vec<_> = Parser::new(raw)
        .into_offset_iter()
        .filter_map(|(event, range)| matches!(event, Event::Code(_)).then_some(range))
        .collect();
    while index < bytes.len() {
        if let Some(range) = code.iter().find(|range| range.contains(&index)) {
            index = range.end;
            continue;
        }
        if bytes[index] == 92 {
            index += 2;
            continue;
        }
        match bytes[index] {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn destination_range(
    source: &str,
    range: std::ops::Range<usize>,
    offset: usize,
) -> Option<std::ops::Range<usize>> {
    let mut start = range.start + offset;
    while source
        .as_bytes()
        .get(start)
        .is_some_and(u8::is_ascii_whitespace)
    {
        start += 1;
    }
    let angled = source.as_bytes().get(start) == Some(&b'<');
    if angled {
        start += 1;
    }
    let mut escaped = false;
    let mut depth = 0usize;
    for (offset, character) in source[start..range.end].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if (angled && character == '>')
            || (!angled && (character.is_whitespace() || (character == ')' && depth == 0)))
        {
            return Some(start..start + offset);
        }
        if !angled {
            if character == '(' {
                depth += 1;
            }
            if character == ')' {
                depth = depth.saturating_sub(1);
            }
        }
    }
    (start < range.end).then_some(start..range.end)
}
