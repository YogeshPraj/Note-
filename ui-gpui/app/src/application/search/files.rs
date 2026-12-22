//! Find in Files and result navigation: runs the folder search on the worker and opens a result by exact file and line.
use super::{error::SearchError, ops::select_range, settings::Settings, state::Pending};
use crate::application::{
    Application, Page,
    find_files::{self, Progress, Query},
    results::{self, Entry, Origin, ResultSet},
};
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::dialog::{Request, Response};
use std::{
    io,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

const TICK: Duration = Duration::from_millis(150);

impl Application {
    pub(super) fn search_in_files(&mut self, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        let query = Query {
            root: settings.root(),
            filters: settings.filters.clone(),
            recursive: settings.recursive,
            hidden: settings.hidden,
            opts: settings.opts.clone(),
        };
        let generation = self.search.view.as_ref().map_or(0, |view| view.read(cx).generation);
        if self.busy() {
            self.report(SearchError::Document(io::Error::other("Another operation is running; try again when it finishes.")), cx);
            return;
        }
        let root = query.root.clone();
        let progress = Arc::new(Progress::default());
        Self::watch_search(progress.clone(), window, cx);
        let (worker, finished) = (progress.clone(), progress);
        self.run_job(
            "Searching files...",
            false,
            window,
            cx,
            move |cancel| {
                let outcome = find_files::run_with(&query, cancel, &worker).map_err(io::Error::from);
                worker.done.store(true, Ordering::SeqCst);
                outcome
            },
            move |app, outcome, _, cx| {
                finished.reported.store(true, Ordering::SeqCst);
                if app.search.view.as_ref().map(|view| view.read(cx).generation) != Some(generation) {
                    app.report(SearchError::Stale("The search terms"), cx);
                    return;
                }
                let summary = outcome.summary();
                let set = ResultSet::new(Origin::Files { root }, outcome.entries, summary.clone());
                app.search_show(set, cx);
                app.search_say(summary, cx);
            },
        );
    }

    /// Shows "Searching... N files, M hits" while the worker runs, and says so when it ended without delivering results.
    pub(super) fn watch_search(progress: Arc<Progress>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let progress = progress.clone();
                let alive = cx.update(|_, cx| {
                    entity.update(cx, |app, cx| {
                        if !progress.done.load(Ordering::SeqCst) {
                            let text = format!("Searching... {} files, {} hits", progress.files.load(Ordering::Relaxed), progress.hits.load(Ordering::Relaxed));
                            app.search_say(text, cx);
                            return true;
                        }
                        false
                    })
                });
                match alive {
                    Ok(Ok(true)) => {}
                    _ => break,
                }
            }
            cx.background_executor().timer(TICK).await;
            let ended = cx.update(|_, cx| {
                entity.update(cx, |app, cx| {
                    if !progress.reported.load(Ordering::SeqCst) {
                        app.search_say("Find in Files did not complete; no results were kept.", cx);
                    }
                })
            });
            if let Err(error) = ended {
                eprintln!("Cannot update the search status: {error}");
            }
        })
        .detach();
    }

    pub(super) fn search_browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.present(
            Request::Folder { title: "Choose the folder to search".into() },
            |app, result, window, cx| match result {
                Ok(Response::Folder(Some(path))) => {
                    if let Some(view) = app.search.view.clone() {
                        view.update(cx, |view, cx| view.set_directory(&path.to_string_lossy(), window, cx));
                    }
                }
                Ok(Response::Folder(None)) => {}
                Ok(_) => app.report("Unexpected response from the folder dialog.", cx),
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// F4 / Shift+F4 and a click in the list.
    pub(super) fn search_step_result(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.search.view.clone() else {
            self.report("There are no search results; run Find All or Find in Files first.", cx);
            return;
        };
        let stepped = view.update(cx, |view, _| view.results.as_mut().and_then(|results| results.step(forward)));
        match stepped {
            Some(index) => self.search_open(index, window, cx),
            None => self.report("There are no search results; run Find All or Find in Files first.", cx),
        }
    }

    pub(super) fn search_open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.search_resolve(index, cx) {
            Ok((origin, entry)) => {
                if let Some(view) = &self.search.view {
                    view.update(cx, |view, cx| {
                        if let Some(results) = view.results.as_mut() {
                            results.cursor = Some(index);
                        }
                        cx.notify();
                    });
                }
                let opened = match origin {
                    Origin::Document { id, .. } => self.search_go(id, &entry, window, cx),
                    Origin::Files { .. } => self.search_open_file(entry, window, cx),
                    Origin::Tabs(_) => match entry.doc {
                        Some(id) => self.search_go(id, &entry, window, cx),
                        None => Err(SearchError::Stale("The result")),
                    },
                };
                if let Err(error) = opened {
                    self.report(error, cx);
                }
            }
            Err(error) => self.report(error, cx),
        }
    }

    /// Open All in the result list's menu: every file of a Find in Files list, each once.
    pub(super) fn search_open_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.search.view.as_ref().and_then(|view| {
            let view = view.read(cx);
            let set = view.results.as_ref()?;
            let mut seen = std::collections::HashSet::new();
            matches!(set.origin, Origin::Files { .. })
                .then(|| set.entries.iter().filter_map(|entry| entry.path.clone()).filter(|path| seen.insert(path.clone())).collect::<Vec<_>>())
        });
        match paths {
            Some(paths) if !paths.is_empty() => self.open_paths(paths, window, cx),
            _ => self.search_say("Open All opens the files of a Find in Files list; these results are already in open tabs.", cx),
        }
    }

    /// The result to open, or why its identity can no longer be trusted.
    fn search_resolve(&self, index: usize, cx: &gpui_kit::App) -> Result<(Origin, Entry), SearchError> {
        let view = self.search.view.as_ref().ok_or(SearchError::Stale("The result list"))?;
        let view = view.read(cx);
        let set = view.results.as_ref().ok_or(SearchError::Stale("The result list"))?;
        let revision = match &set.origin {
            Origin::Document { id, .. } => self.search_editor(*id).map(|editor| editor.read(cx).model.revision()),
            Origin::Files { .. } => None,
            Origin::Tabs(_) => {
                set.entries.get(index).and_then(|entry| entry.doc).and_then(|id| self.search_editor(id)).map(|editor| editor.read(cx).model.revision())
            }
        };
        Ok((set.origin.clone(), set.validate(index, revision)?.clone()))
    }

    fn search_go(&mut self, id: u64, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) -> Result<(), SearchError> {
        let index = self.document_index(id).ok_or(SearchError::Stale("The document"))?;
        let editor = self.search_editor(id).ok_or(SearchError::Stale("The document"))?;
        self.select(index, window, cx);
        let text = editor.read(cx).model.text();
        select_range(&editor, results::locate(&text, entry)?, window, cx)
    }

    fn search_open_file(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) -> Result<(), SearchError> {
        let path = entry.path.clone().ok_or(SearchError::Stale("The result"))?;
        if let Some(id) = self.search_document_for(&path) {
            return self.search_go(id, &entry, window, cx);
        }
        if self.busy() {
            return Err(SearchError::Document(io::Error::other("Another operation is running; try again when it finishes.")));
        }
        self.search.pending = Some(Pending { entry });
        self.open_paths(vec![path], window, cx);
        Ok(())
    }

    fn search_document_for(&self, path: &Path) -> Option<u64> {
        self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_deref() == Some(path) => Some(doc.id),
            _ => None,
        })
    }

    /// Parent hook: call after a file open may have finished (for example from `sync`). Selects the pending file
    /// result once its document exists, and gives up with a report when the open ended without one.
    pub(crate) fn search_after_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.search.pending.take() else {
            return;
        };
        let Some(path) = pending.entry.path.clone() else {
            return;
        };
        match self.search_document_for(&path) {
            Some(id) => {
                if let Err(error) = self.search_go(id, &pending.entry, window, cx) {
                    self.report(error, cx);
                }
            }
            None if self.busy() => self.search.pending = Some(pending),
            None => self.report(format!("\"{}\" could not be opened from the result.", path.display()), cx),
        }
    }
}
