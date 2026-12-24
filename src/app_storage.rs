//! Save continuations stay on the UI; only completed writes can release them.
use super::{Document, NotesApp, Pending, Tab};
use eframe::egui;
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::mpsc::Receiver,
};

type Action = Box<dyn FnOnce(&mut NotesApp)>;
type SavedAction = Box<dyn FnOnce(&mut NotesApp, Result<rustidian::vault::Document, String>)>;
enum SaveTarget {
    Preview,
    Once(SavedAction),
}

struct DetachedSave {
    root: PathBuf,
    document: rustidian::vault::Document,
    target: SaveTarget,
}
struct AfterSave {
    root: Option<PathBuf>,
    tabs: Vec<(u64, PathBuf)>,
    action: Action,
    failure: Option<Pending>,
    dialog: bool,
    save_dirty: bool,
}

struct ConflictSave {
    tab: u64,
    document: rustidian::vault::Document,
    root: PathBuf,
    receiver: Receiver<Result<rustidian::vault::Document, String>>,
    continue_pending: bool,
}

pub(super) struct Copying {
    next: Option<Action>,
    pub receiver: Receiver<Result<(PathBuf, rustidian::vault::Vault), String>>,
    pub root: PathBuf,
    pub generation: u64,
    pub cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Copying {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct State {
    pub requests: HashSet<u64>,
    after: VecDeque<AfterSave>,
    pub copying: Option<Copying>,
    pub generation: u64,
    detached: std::collections::HashMap<u64, DetachedSave>,
    pub errors: std::collections::HashMap<u64, (PathBuf, String)>,
    pub conflicts: std::collections::HashMap<u64, PathBuf>,
    conflict: Option<ConflictSave>,
}

impl State {
    pub fn writing(&self) -> bool {
        !self.requests.is_empty()
            || !self.detached.is_empty()
            || !self.after.is_empty()
            || self.conflict.is_some()
    }
    pub fn conflict_writing(&self, id: u64) -> bool {
        self.conflict.as_ref().is_some_and(|job| job.tab == id)
    }
}

impl NotesApp {
    pub(super) fn record_save_error(&mut self, index: usize, error: String) {
        let tab = &self.tabs[index];
        let id = tab.id();
        let path = tab.document.path.clone();
        if self
            .storage
            .conflicts
            .get(&id)
            .is_some_and(|old| *old != path)
        {
            self.storage.conflicts.remove(&id);
        }
        if error.contains("changed outside Rustidian") {
            self.storage.conflicts.insert(id, path.clone());
        }
        self.storage.errors.insert(id, (path, error));
    }
    pub(super) fn resolve_pending_conflict(&mut self, id: u64, copy: bool) {
        if self.storage.conflict.is_some() || self.autosave.busy(id) {
            return;
        }
        let (Some(vault), Some(tab)) = (&self.vault, self.tabs.iter().find(|tab| tab.id() == id))
        else {
            return;
        };
        let mut vault = vault.clone();
        let root = vault.root.clone();
        let document = tab.document.clone();
        let draft = document.clone();
        let wake = self.ctx.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        match std::thread::Builder::new()
            .name("rustidian-conflict-save".into())
            .spawn(move || {
                let _ = sender.send(vault.resolve_save_conflict(&draft, copy));
                wake.request_repaint();
            }) {
            Ok(_) => {
                self.storage.conflict = Some(ConflictSave {
                    tab: id,
                    document,
                    root,
                    receiver,
                    continue_pending: true,
                })
            }
            Err(error) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) {
                    self.record_save_error(index, format!("Cannot start save: {error}"));
                }
            }
        }
    }

    fn poll_conflict_save(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.storage.conflict else {
            return;
        };
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Save was interrupted. Try again.".into())
            }
        };
        let Some(job) = self.storage.conflict.take() else {
            return;
        };
        if self
            .vault
            .as_ref()
            .is_none_or(|vault| vault.root != job.root)
        {
            return;
        }
        let Some(index) = self.tabs.iter().position(|tab| {
            tab.id() == job.tab
                && tab.document.path == job.document.path
                && tab.document.text == job.document.text
        }) else {
            return;
        };
        match result {
            Ok(mut document) => {
                if let Some(vault) = &mut self.vault {
                    let text = document.text.clone();
                    vault.commit_save(&mut document, text);
                }
                self.tabs[index].replace(document);
                self.storage.errors.remove(&job.tab);
                self.saved(index);
                if job.continue_pending
                    && let Some(pending) = self.pending.clone()
                {
                    self.save_pending(pending, ctx);
                }
            }
            Err(error) => {
                self.record_save_error(index, error);
            }
        }
    }
    pub(super) fn create_untitled(&mut self, folder: &std::path::Path) {
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| "Open a vault before creating a note.".to_owned())
            .and_then(|vault| vault.create_untitled_in(folder));
        match result {
            Ok(document) => self.show_created_note(document),
            Err(error) => self.error = Some(error),
        }
    }
    pub(super) fn write_document(
        &mut self,
        document: rustidian::vault::Document,
        action: impl FnOnce(&mut Self, Result<rustidian::vault::Document, String>) + 'static,
    ) {
        self.start_detached(document, SaveTarget::Once(Box::new(action)));
    }

    pub(super) fn write_preview(&mut self, before: &Document, after: Document) {
        if let Some(job) = self.storage.detached.values_mut().find(|job| {
            self.vault
                .as_ref()
                .is_some_and(|vault| vault.root == job.root)
                && job.document.path == after.path
        }) {
            // Only combine successive edits to this exact draft. A block
            // insertion or a preview reopened on different bytes is unrelated.
            if matches!(job.target, SaveTarget::Preview) && job.document.text == before.text {
                job.document.text = after.text;
            } else {
                self.error =
                    Some("The target is being saved. Reopen its preview before editing it.".into());
                self.page_preview.close();
            }
            return;
        }
        self.start_detached(after, SaveTarget::Preview);
    }

    fn start_detached(&mut self, document: Document, target: SaveTarget) {
        let Some(vault) = &self.vault else {
            self.detached_failed(document, target, "Open a vault first.".into());
            return;
        };
        if self
            .storage
            .detached
            .values()
            .any(|job| job.root == vault.root && job.document.path == document.path)
        {
            self.detached_failed(
                document,
                target,
                "Another save is still in progress for this file.".into(),
            );
            return;
        }
        let save = match vault.prepare_save(&document) {
            Ok(save) => save,
            Err(error) => {
                self.detached_failed(document, target, error);
                return;
            }
        };
        let id = Tab::new(document.clone()).id();
        self.storage.detached.insert(
            id,
            DetachedSave {
                root: vault.root.clone(),
                document,
                target,
            },
        );
        let wake = self.ctx.clone();
        self.autosave
            .submit(id, save, move || wake.request_repaint());
    }

    fn detached_failed(&mut self, document: Document, target: SaveTarget, error: String) {
        match target {
            SaveTarget::Once(action) => action(self, Err(error)),
            SaveTarget::Preview => {
                let mut tab = Tab::new(document);
                tab.edited();
                tab.autosave_failed = true;
                self.tabs.push(tab);
                self.error = Some(error);
                self.page_preview.close();
            }
        }
    }

    pub(super) fn finish_detached_save(
        &mut self,
        done: rustidian::autosave::Done,
    ) -> Option<rustidian::autosave::Done> {
        let Some(mut job) = self.storage.detached.remove(&done.tab) else {
            return Some(done);
        };
        let vault = self.vault.as_mut()?;
        if vault.root != job.root {
            return None;
        }
        if let Err(error) = done.result {
            self.detached_failed(job.document, job.target, error);
            return None;
        }
        // The document may already contain later clicks. Advance only its
        // saved baseline, so a follow-up write still checks for external edits.
        vault.commit_save(&mut job.document, done.save.text);
        match job.target {
            SaveTarget::Once(action) => action(self, Ok(job.document)),
            SaveTarget::Preview => {
                self.page_preview.sync_saved(&job.document);
                if job.document.dirty() {
                    self.start_detached(job.document, SaveTarget::Preview);
                } else {
                    self.refresh_file_views();
                }
            }
        }
        None
    }

    pub(super) fn copy_folder(
        &mut self,
        path: &std::path::Path,
        parent: PathBuf,
        next: Option<Action>,
    ) {
        if self.storage.copying.is_some() {
            self.error = Some("A folder copy is already running.".into());
            return;
        }
        let Some(mut vault) = self.vault.clone() else {
            return;
        };
        let root = vault.root.clone();
        let path = path.to_owned();
        let wake = self.ctx.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancelling = cancelled.clone();
        match std::thread::Builder::new()
            .name("rustidian-folder-copy".into())
            .spawn(move || {
                let warnings = vault.warnings.len();
                let result = vault
                    .copy_folder_into(&path, &parent, || {
                        cancelling.load(std::sync::atomic::Ordering::Acquire)
                    })
                    .map(|copy| {
                        drop(vault.warnings.drain(..warnings));
                        let prefix = format!("{}: ", copy.display());
                        for warning in &mut vault.warnings {
                            *warning = warning.strip_prefix(&prefix).unwrap_or(warning).to_owned();
                        }
                        vault.notes.retain(|note| note.path.starts_with(&copy));
                        for note in &mut vault.notes {
                            note.path = note
                                .path
                                .strip_prefix(&copy)
                                .unwrap_or(&note.path)
                                .to_owned();
                        }
                        vault.attachments = vault
                            .attachments
                            .into_iter()
                            .filter_map(|path| {
                                path.strip_prefix(&copy).ok().map(std::path::Path::to_owned)
                            })
                            .collect();
                        vault.folders = vault
                            .folders
                            .into_iter()
                            .filter_map(|path| {
                                path.strip_prefix(&copy)
                                    .ok()
                                    .filter(|path| !path.as_os_str().is_empty())
                                    .map(std::path::Path::to_owned)
                            })
                            .collect();
                        (copy, vault)
                    });
                let _ = sender.send(result);
                wake.request_repaint();
            }) {
            Ok(_) => {
                self.storage.copying = Some(Copying {
                    next,
                    receiver,
                    root,
                    generation: self.storage.generation,
                    cancelled,
                });
                self.status = "Copying folder…".into();
            }
            Err(error) => self.error = Some(format!("Cannot start folder copying: {error}")),
        }
    }

    pub(super) fn poll_folder_copy(&mut self) {
        let Some(copying) = &self.storage.copying else {
            return;
        };
        let result = match copying.receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Folder copying was interrupted. Refresh the vault before trying again.".into())
            }
        };
        let Some(mut copying) = self.storage.copying.take() else {
            return;
        };
        if self
            .vault
            .as_ref()
            .is_none_or(|vault| vault.root != copying.root)
            || self
                .loading_root
                .as_ref()
                .is_some_and(|root| *root != copying.root)
        {
            return;
        }
        match result {
            Ok((copy, index)) => {
                if copying.generation == self.storage.generation {
                    if let Some(vault) = &mut self.vault {
                        vault.commit_folder_copy(copy.clone(), index);
                    }
                    self.refresh_file_views();
                } else {
                    self.queue_index(copying.root.clone());
                }
                self.status = format!("Copied folder to {}", copy.display());
                self.reveal_folder = Some(copy.clone());
                crate::explorer_selection::select(&self.ctx, &copy);
                self.error = None;
                if let Some(next) = copying.next.take() {
                    next(self);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }
    pub(super) fn active_needs_save(&self) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.dirty() || self.autosave.busy(tab.id()))
    }

    pub(super) fn save_active_then(&mut self, action: impl FnOnce(&mut Self) + 'static) -> bool {
        let Some(id) = self.tabs.get(self.active).map(|tab| tab.id()) else {
            return false;
        };
        self.defer_saves(vec![id], true, None, false, move |app| {
            if let Some(index) = app.tabs.iter().position(|tab| tab.id() == id) {
                app.active = index;
                action(app);
            }
        })
    }
    pub(super) fn finish_pending_save(&mut self, mut next: Pending, ctx: &egui::Context) {
        if let Pending::RestoreSnapshot(request) = &mut next
            && let Some(tab) = self
                .tabs
                .iter()
                .find(|tab| tab.document.path == request.expected.path)
        {
            request.expected = tab.document.clone();
        }
        self.pending = None;
        self.run_pending(next, ctx);
    }
    pub(super) fn tab_ids(&self) -> Vec<u64> {
        self.tabs.iter().map(|tab| tab.id()).collect()
    }

    pub(super) fn defer_saves(
        &mut self,
        ids: Vec<u64>,
        save_dirty: bool,
        failure: Option<Pending>,
        dialog: bool,
        action: impl FnOnce(&mut Self) + 'static,
    ) -> bool {
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| ids.contains(&tab.id()))
            .filter(|tab| save_dirty || self.autosave.busy(tab.id()))
            .collect();
        if self.storage.detached.is_empty()
            && !tabs
                .iter()
                .any(|tab| self.autosave.busy(tab.id()) || tab.document.dirty())
        {
            return false;
        }
        // Keep clean targets in the watch list. They can be edited while
        // another tab's write is still in flight.
        let tabs: Vec<_> = tabs
            .into_iter()
            .map(|tab| (tab.id(), tab.document.path.clone()))
            .collect();
        if self.storage.after.len() >= 32 {
            self.error = Some(
                "Another action is waiting for a save. Wait or press Escape to cancel it.".into(),
            );
            return true;
        }
        if dialog && self.storage.after.iter().any(|job| job.dialog) {
            return true;
        }
        for (id, _) in &tabs {
            if !self.autosave.busy(*id)
                && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id() == *id)
            {
                tab.autosave_failed = false;
            }
        }
        self.storage.after.push_back(AfterSave {
            root: self.vault.as_ref().map(|vault| vault.root.clone()),
            tabs,
            action: Box::new(action),
            failure,
            dialog,
            save_dirty,
        });
        self.ctx.request_repaint();
        true
    }

    pub(super) fn cancel_save_actions(&mut self) {
        self.storage.after.clear();
        if let Some(job) = &mut self.storage.conflict {
            job.continue_pending = false;
        }
    }

    pub(super) fn poll_save_actions(&mut self, ctx: &egui::Context) {
        self.poll_conflict_save(ctx);
        if self.pending.is_none()
            && self.dialog.is_none()
            && !self.storage.after.is_empty()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.cancel_save_actions();
            // The modal cannot see the Escape consumed here. Cancel the move
            // and close its picker together, leaving the write in progress.
            if self.file_move.dismiss_picker() {
                self.focus_editor();
            }
        }
        let requests: Vec<_> = self.storage.requests.iter().copied().collect();
        for id in requests {
            let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) else {
                self.storage.requests.remove(&id);
                continue;
            };
            if self.autosave.busy(id) {
                continue;
            }
            if self.tabs[index].autosave_failed || !self.tabs[index].document.dirty() {
                self.storage.requests.remove(&id);
            } else {
                self.save(index);
            }
        }
        let Some(job) = self.storage.after.pop_front() else {
            return;
        };
        if job.root != self.vault.as_ref().map(|vault| vault.root.clone())
            || (job.dialog && self.pending.is_none())
        {
            return;
        }
        let mut waiting = !self.storage.detached.is_empty();
        for (id, path) in &job.tabs {
            let Some(index) = self
                .tabs
                .iter()
                .position(|tab| tab.id() == *id && tab.document.path == *path)
            else {
                return;
            };
            if self.autosave.busy(*id) {
                waiting = true;
                continue;
            }
            if job.save_dirty && self.tabs[index].autosave_failed {
                if let Some(failure) = job.failure {
                    self.pending = Some(failure);
                }
                return;
            }
            if job.save_dirty && self.tabs[index].document.dirty() {
                self.save(index);
                waiting = true;
            }
        }
        if waiting {
            self.storage.after.push_front(job);
        } else {
            (job.action)(self);
        }
    }
}
