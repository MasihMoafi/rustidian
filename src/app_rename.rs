//! Keep the current vault visible while a worker prepares its replacement.
use super::{Dialog, Document, NotesApp, Tree, Vault};
use eframe::egui;
use rustidian::operations::{LinkUpdates, RenameOutcome};
use std::{path::PathBuf, sync::mpsc};

#[derive(Clone, Copy)]
pub(super) enum Origin {
    Dialog,
    Title { enter: bool },
    Drop,
}

pub(super) struct Rename {
    origin: Origin,
    source: PathBuf,
    result: mpsc::Receiver<Result<Renamed, String>>,
    close: bool,
}

pub(super) struct BodyInput {
    tab: u64,
    events: Vec<egui::Event>,
}

struct Renamed {
    vault: Vault,
    tree: Tree,
    files: rustidian::search::FileMatcher,
    documents: Vec<(u64, Document)>,
    outcome: RenameOutcome,
    pending_links: Option<LinkUpdates>,
}

impl NotesApp {
    // Enter in an inline title commits the name and hands typing to the body.
    // A closing modal still owns focus for one pass. Preserve input in order
    // until the original editor has actually reclaimed the keyboard.
    pub(super) fn route_rename_input(&mut self, raw: &mut egui::RawInput, tab: Option<u64>) {
        let Some(mut pending) = self.rename_input.take() else {
            return;
        };
        if Some(pending.tab) != tab {
            return;
        }
        if self.rename_job.is_none() && !self.editor.focus {
            raw.events.splice(0..0, pending.events);
            return;
        }
        for event in std::mem::take(&mut raw.events) {
            match event {
                egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Ime(_)
                | egui::Event::Key { .. } => pending.events.push(event),
                _ => raw.events.push(event),
            }
        }
        self.rename_input = Some(pending);
    }

    pub(super) fn rename(&mut self, source: PathBuf, target: PathBuf, origin: Origin) {
        if self.rename_job.is_some() {
            return;
        }
        let from = source.clone();
        let to = target.clone();
        if self.defer_saves(self.tab_ids(), true, None, false, move |app| {
            if !matches!(origin, Origin::Dialog)
                || (app.dialog == Some(Dialog::RenameNote)
                    && app.dialog_path.as_ref() == Some(&from)
                    && std::path::Path::new(app.dialog_input.trim()) == to)
            {
                app.rename(from, to, origin);
            }
        }) {
            return;
        }
        let Some(mut vault) = self.vault.clone() else {
            self.rename_failed(origin, "Open a vault first.".into());
            return;
        };
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| !tab.document.is_blank() && !tab.document.dirty())
            .map(|tab| (tab.id(), tab.document.path.clone()))
            .collect();
        let (sender, result) = mpsc::channel();
        let wake = self.ctx.clone();
        let from = source.clone();
        let automatic = self.always_update_links;
        let start = std::thread::Builder::new()
            .name("rustidian-rename".into())
            .spawn(move || {
                let run = || {
                    let mut target = target;
                    if matches!(origin, Origin::Dialog)
                        && target.extension().is_none()
                        && !vault.folders.contains(&from)
                    {
                        target.set_extension(from.extension().unwrap_or_else(|| "md".as_ref()));
                    }
                    let plan = vault.plan_rename(&from, &target)?;
                    let updates = vault.begin_rename(plan)?;
                    let (outcome, pending_links) = if automatic || updates.counts().0 == 0 {
                        (vault.finish_link_updates(updates), None)
                    } else {
                        (
                            RenameOutcome {
                                path: target.clone(),
                                updated_notes: 0,
                                warnings: Vec::new(),
                            },
                            Some(updates),
                        )
                    };
                    let documents = tabs
                        .into_iter()
                        .filter_map(|(id, path)| {
                            let path = rustidian::paths::moved_path(&path, &from, &target, true);
                            vault.open_document(&path).ok().map(|doc| (id, doc))
                        })
                        .collect();
                    Ok(Renamed {
                        tree: Tree::from_vault(&vault),
                        files: rustidian::search::FileMatcher::from_vault(&vault),
                        vault,
                        documents,
                        outcome,
                        pending_links,
                    })
                };
                let _ = sender.send(run());
                wake.request_repaint();
            });
        if let Err(error) = start {
            self.rename_failed(origin, format!("Cannot start rename: {error}"));
            return;
        }
        if matches!(origin, Origin::Title { enter: true })
            && let Some(tab) = self.tabs.get(self.active)
            && tab.document.path == source
        {
            self.rename_input = Some(BodyInput {
                tab: tab.id(),
                events: Vec::new(),
            });
        }
        self.rename_job = Some(Rename {
            origin,
            source,
            result,
            close: false,
        });
        self.ctx.request_repaint();
    }

    fn rename_failed(&mut self, origin: Origin, error: String) {
        match origin {
            Origin::Title { .. } => {
                self.rename_input = None;
                self.title.reject();
            }
            Origin::Dialog => self.dialog_focus = true,
            Origin::Drop => {}
        }
        self.error = Some(error);
    }

    pub(super) fn poll_rename(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut job) = self.rename_job.take() else {
            return false;
        };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    job.close = true;
                }
                self.rename_job = Some(job);
                return true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.refresh_required = true;
                self.refresh_due = Some(std::time::Instant::now());
                Err("Rename interrupted. Check the file names before retrying.".into())
            }
        };
        match result {
            Err(error) => self.rename_failed(job.origin, error),
            Ok(done) => {
                let outcome = done.outcome;
                // A scan started before the rename must never restore old paths.
                // A rename whose vault clone was a path-only listing must not
                // replace the completed content index with listing notes.
                let listing_only = !done.vault.content_indexed();
                let has_index = self
                    .vault
                    .as_ref()
                    .is_some_and(|vault| vault.content_indexed());
                let stale_listing = listing_only && has_index;
                if self.loading.take().is_some() || stale_listing {
                    self.refresh_required = true;
                    self.refresh_due = Some(std::time::Instant::now());
                }
                self.storage.generation += 1;
                if !stale_listing {
                    self.vault = Some(done.vault);
                    self.tree = done.tree;
                    self.files = done.files;
                    self.search_cache.invalidate();
                    self.graph.invalidate();
                    self.cache = Default::default();
                }
                self.relocate_paths(&job.source, &outcome.path);
                for (id, document) in done.documents {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id() == id)
                        && tab.document.path == document.path
                        && !tab.document.dirty()
                    {
                        tab.replace(document);
                    }
                }
                if matches!(job.origin, Origin::Dialog) {
                    self.dialog = None;
                }
                if matches!(job.origin, Origin::Dialog | Origin::Title { enter: true }) {
                    self.focus_editor();
                }
                self.status = format!(
                    "Renamed to {} · updated {} notes",
                    outcome.path.display(),
                    outcome.updated_notes
                );
                if !matches!(job.origin, Origin::Drop) {
                    self.reveal_folder = self
                        .vault
                        .as_ref()
                        .is_some_and(|vault| vault.folders.contains(&outcome.path))
                        .then_some(outcome.path);
                }
                if let Some(updates) = done.pending_links {
                    self.file_move.moved(Some(updates));
                }
                if !outcome.warnings.is_empty() {
                    self.error = Some(format!(
                        "File renamed. Some links need review: {}",
                        outcome.warnings.join("; ")
                    ));
                }
                if let Err(error) = self.write_session() {
                    self.error = Some(error);
                }
            }
        }
        if job.close {
            self.quit(ctx, "close after rename");
        }
        ctx.request_repaint();
        false
    }
}
