//! The read-only Personal Library side panel. The shell owns persistence and editor tabs.
use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window};
use notepp_core::{
    commands::{ID_LIBRARY_CANCEL, ID_LIBRARY_FOLDER, ID_LIBRARY_OPEN, ID_LIBRARY_REFRESH, ID_LIBRARY_SEARCH},
    keymap::KeyMap,
    library::Snapshot,
};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs, GpuiWindow,
    contract::{
        control::Control as _,
        dialog::{Dialogs, Request, Response},
        error::{Result, UiError},
    },
    tree_panel::TreePanel,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

mod panel;
#[cfg(test)]
mod tests;
mod worker;
use worker::{Filter, Jobs, Output, Row, Source};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryEvent {
    Open(PathBuf),
    RootSelected(PathBuf),
    Error(String),
    Close,
}

pub struct LibraryView {
    owner: GpuiWindow,
    panel: Entity<TreePanel>,
    keys: KeyMap,
    root: Option<PathBuf>,
    snapshot: Option<Arc<Snapshot>>,
    rows: Vec<Row>,
    /// The note or folder behind each panel id.
    paths: HashMap<SharedString, PathBuf>,
    /// Folders the user closed; every other folder shows open.
    collapsed: HashSet<SharedString>,
    jobs: Jobs,
    status: String,
    worker: Option<Task<()>>,
    ticker: Option<Task<()>>,
    _events: Subscription,
}

impl std::fmt::Debug for LibraryView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryView").field("root", &self.root).field("status", &self.status).finish_non_exhaustive()
    }
}

impl EventEmitter<LibraryEvent> for LibraryView {}

impl LibraryView {
    /// Mount in the parent's existing window; no window guard or editor is created.
    ///
    /// # Errors
    /// Returns a detached-owner failure.
    pub fn mount(root: Option<PathBuf>, owner: GpuiWindow, window: &mut Window, app: &mut App) -> Result<Entity<Self>> {
        if !owner.attached(&mut GpuiContext { window, app }) {
            return Err(UiError::Detached);
        }
        let view = app.new(|cx| {
            let panel = cx.new(|cx| TreePanel::new("personal-library", "Personal Library", Some("Search notes or #tag"), window, cx));
            let events = cx.subscribe_in(&panel, window, Self::panel_event);
            Self {
                owner,
                panel,
                keys: KeyMap::default(),
                root,
                snapshot: None,
                rows: Vec::new(),
                paths: HashMap::new(),
                collapsed: HashSet::new(),
                jobs: Jobs::default(),
                status: String::new(),
                worker: None,
                ticker: None,
                _events: events,
            }
        });
        view.update(app, |view, cx| {
            view.publish(cx);
            if view.root.is_some() {
                view.command(ID_LIBRARY_REFRESH, window, cx);
            }
        });
        Ok(view)
    }

    /// Returns false for commands not owned by this panel. Errors are displayed and emitted.
    pub fn command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let result = match id {
            ID_LIBRARY_FOLDER => self.choose_folder(window, cx),
            ID_LIBRARY_REFRESH => {
                self.start(true, window, cx);
                Ok(())
            }
            ID_LIBRARY_SEARCH => {
                self.panel.update(cx, |panel, cx| panel.focus_search(window, cx));
                Ok(())
            }
            ID_LIBRARY_OPEN => {
                let selected = self.panel.read(cx).selected_item(cx);
                self.open(selected.as_ref(), cx);
                Ok(())
            }
            ID_LIBRARY_CANCEL => {
                self.cancel(cx);
                Ok(())
            }
            _ => return false,
        };
        if let Err(error) = result {
            self.fail(error, cx);
        }
        true
    }

    /// Apply the shell's effective shortcuts to the panel's button labels.
    pub fn set_keymap(&mut self, keys: &KeyMap, cx: &mut Context<Self>) {
        self.keys = keys.clone();
        self.publish(cx);
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let callback = self.bridge(window, cx, |view, response: Result<Response>, window, cx| {
            match response? {
                Response::Folder(Some(root)) => {
                    view.root = Some(root.clone());
                    view.collapsed.clear();
                    cx.emit(LibraryEvent::RootSelected(root));
                    view.start(true, window, cx);
                }
                Response::Folder(None) => {}
                _ => return Err(UiError::InvalidInput("The folder picker returned a different response")),
            }
            Ok(())
        })?;
        GpuiDialogs::new(&self.owner).present(
            &mut GpuiContext { window, app: cx },
            Request::Folder { title: panel::label(ID_LIBRARY_FOLDER, &KeyMap::default()) },
            Box::new(move |response| callback(response)),
        );
        Ok(())
    }

    fn start(&mut self, refresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let filter = Filter::parse(&self.panel.read(cx).query(cx));
        let source = if refresh {
            self.snapshot = None;
            self.rows.clear();
            Source::Scan(root)
        } else if let Some(snapshot) = &self.snapshot {
            Source::Search(snapshot.clone())
        } else {
            // The scan still running searches with the box's latest text when it lands.
            return;
        };
        let progress = self.jobs.begin();
        self.status = if refresh { "Scanning library…" } else { "Searching…" }.into();
        let task_progress = progress.clone();
        let task = cx.background_executor().spawn(async move { worker::run(source, &filter, &task_progress) });
        self.worker = Some(cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            // A destroyed owner has nowhere to display a result. Its Jobs drop cancels the worker.
            let _owner_gone = cx.update(|window, app| this.update(app, |view, cx| view.finish(&progress, result, window, cx)));
        }));
        self.poll(window, cx);
        self.publish(cx);
    }

    fn poll(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let keep = cx.update(|_, app| {
                    this.update(app, |view, cx| {
                        let busy = view.jobs.active().is_some();
                        if busy {
                            view.publish_status(cx);
                        }
                        busy
                    })
                });
                if !matches!(keep, Ok(Ok(true))) {
                    break;
                }
            }
        }));
    }

    fn finish(
        &mut self,
        progress: &Arc<notepp_core::library::Progress>,
        result: std::result::Result<Output, notepp_core::error::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.jobs.accept(progress) {
            return;
        }
        match result {
            Ok(output) => {
                let scanned = self.snapshot.is_none();
                self.snapshot = Some(output.snapshot);
                self.rows = output.rows;
                self.status = if self.rows.len() == 1 { "1 note".into() } else { format!("{} notes", self.rows.len()) };
                self.publish(cx);
                // Text typed while the folder was being read searches the new snapshot now.
                if scanned && !self.panel.read(cx).query(cx).trim().is_empty() {
                    self.start(false, window, cx);
                }
            }
            Err(error) => self.fail(error, cx),
        }
    }

    fn open(&self, id: Option<&SharedString>, cx: &mut Context<Self>) {
        if let Some(path) = id.and_then(|id| self.paths.get(id)).filter(|path| self.rows.iter().any(|row| &row.path == *path)) {
            cx.emit(LibraryEvent::Open(path.clone()));
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.jobs.active().is_none() {
            return;
        }
        self.jobs.cancel();
        self.worker = None;
        self.ticker = None;
        self.snapshot = None;
        self.rows.clear();
        self.status = "Cancelled. Refresh to read the folder again.".into();
        self.publish(cx);
    }

    fn fail(&mut self, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.jobs.cancel();
        self.snapshot = None;
        self.rows.clear();
        self.status = error.to_string();
        cx.emit(LibraryEvent::Error(self.status.clone()));
        self.publish(cx);
    }
}
