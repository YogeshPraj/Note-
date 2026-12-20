//! The native, read-only Personal Library page. The shell owns persistence and editor tabs.
use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, Task, Window};
use notepp_core::{
    commands::{ID_LIBRARY_CANCEL, ID_LIBRARY_FOLDER, ID_LIBRARY_OPEN, ID_LIBRARY_REFRESH, ID_LIBRARY_SEARCH},
    keymap::KeyMap,
    library::Snapshot,
};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs, GpuiWindow,
    contract::{
        control::{Control, List, TextValue},
        dialog::{Dialogs, Request, Response},
        error::{Result, UiError},
    },
};
use std::{path::PathBuf, rc::Rc, sync::Arc, time::Duration};

mod controls;
#[cfg(test)]
mod tests;
mod worker;
use controls::Controls;
use worker::{Filter, Jobs, Output, Row, Source};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryEvent {
    Open(PathBuf),
    RootSelected(PathBuf),
    Error(String),
}

pub struct LibraryView {
    owner: GpuiWindow,
    controls: Controls,
    root: Option<PathBuf>,
    snapshot: Option<Arc<Snapshot>>,
    folders: Vec<PathBuf>,
    folder: Option<PathBuf>,
    rows: Vec<Row>,
    selected: Option<usize>,
    jobs: Jobs,
    status: String,
    worker: Option<Task<()>>,
    ticker: Option<Task<()>>,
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
    /// Returns detached-owner or control setup failures.
    pub fn mount(root: Option<PathBuf>, owner: GpuiWindow, window: &mut Window, app: &mut App) -> Result<Entity<Self>> {
        let mut context = GpuiContext { window, app };
        if !owner.attached(&mut context) {
            return Err(UiError::Detached);
        }
        let controls = Controls::new(&mut context)?;
        let view = context.app.new(|_| Self {
            owner,
            controls,
            root,
            snapshot: None,
            folders: Vec::new(),
            folder: None,
            rows: Vec::new(),
            selected: None,
            jobs: Jobs::default(),
            status: "Choose Folder to browse your Markdown notes.".into(),
            worker: None,
            ticker: None,
        });
        view.update(context.app, |view, cx| {
            view.set_keymap(&KeyMap::default(), context.window, cx)?;
            view.wire(context.window, cx)?;
            view.sync(context.window, cx)?;
            if view.root.is_some() {
                view.command(ID_LIBRARY_REFRESH, context.window, cx);
            }
            Ok(())
        })?;
        Ok(view)
    }

    /// Returns false for commands not owned by this page. Errors are displayed and emitted.
    pub fn command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let result = match id {
            ID_LIBRARY_FOLDER => self.choose_folder(window, cx),
            ID_LIBRARY_REFRESH => self.start(true, window, cx),
            ID_LIBRARY_SEARCH => self.start(false, window, cx),
            ID_LIBRARY_OPEN => {
                self.open_selected(cx);
                Ok(())
            }
            ID_LIBRARY_CANCEL => self.cancel(window, cx),
            _ => return false,
        };
        if let Err(error) = result {
            self.fail(error, window, cx);
        }
        true
    }

    /// Apply the shell's effective shortcuts to the shared command labels.
    ///
    /// # Errors
    /// Returns detached-owner or control update failures.
    pub fn set_keymap(&mut self, keys: &KeyMap, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.controls.labels(keys, &mut GpuiContext { window, app: cx })
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let callback = self.bridge(window, cx, |view, response: Result<Response>, window, cx| {
            match response? {
                Response::Folder(Some(root)) => {
                    view.root = Some(root.clone());
                    cx.emit(LibraryEvent::RootSelected(root));
                    view.start(true, window, cx)?;
                }
                Response::Folder(None) => {}
                _ => return Err(UiError::InvalidInput("The folder picker returned a different response")),
            }
            Ok(())
        })?;
        GpuiDialogs::new(&self.owner).present(
            &mut GpuiContext { window, app: cx },
            Request::Folder { title: controls::label(ID_LIBRARY_FOLDER, &KeyMap::default()) },
            Box::new(move |response| callback(response)),
        );
        Ok(())
    }

    fn start(&mut self, refresh: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let mut context = GpuiContext { window, app: cx };
        let filter = Filter {
            text: self.controls.query.read_text(&mut context)?,
            tags: self.controls.tags.read_text(&mut context)?.split_whitespace().map(str::to_owned).collect(),
            folder: if refresh { None } else { self.folder.clone() },
        };
        let source = if refresh {
            self.clear_snapshot(&mut context)?;
            Source::Scan(root)
        } else if let Some(snapshot) = &self.snapshot {
            Source::Search(snapshot.clone())
        } else {
            return Ok(());
        };
        self.clear_rows(&mut context)?;
        let progress = self.jobs.begin();
        self.status = if refresh { "Scanning library…" } else { "Searching library…" }.into();
        let task_progress = progress.clone();
        let task = context.app.background_executor().spawn(async move { worker::run(source, &filter, &task_progress) });
        self.worker = Some(cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            // A destroyed owner has nowhere to display a result. Its Jobs drop cancels the worker.
            let _owner_gone = cx.update(|window, app| this.update(app, |view, cx| view.finish(&progress, result, window, cx)));
        }));
        self.poll(window, cx);
        self.sync(window, cx)
    }

    fn poll(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let keep = cx.update(|_, app| {
                    this.update(app, |view, cx| {
                        if view.jobs.active().is_none() {
                            return false;
                        }
                        cx.notify();
                        true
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
                self.folders = output.snapshot.folders().to_vec();
                self.snapshot = Some(output.snapshot);
                self.rows = output.rows;
                self.status = if self.rows.is_empty() {
                    "No matching notes. Try another folder, text, or exact tags.".into()
                } else {
                    format!("{} notes", self.rows.len())
                };
                if let Err(error) = self.publish(scanned, window, cx) {
                    self.fail(error, window, cx);
                }
            }
            Err(error) => self.fail(error, window, cx),
        }
    }

    fn publish(&mut self, scanned: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let mut context = GpuiContext { window, app: cx };
        let mut folders = vec!["All folders".into()];
        folders.extend(self.folders.iter().map(|path| path.display().to_string()));
        // Search must preserve keyboard navigation, including the All folders selection.
        if scanned {
            self.controls.folders.set_rows(&mut context, Rc::new(folders))?;
        }
        self.controls.notes.set_rows(&mut context, Rc::new(self.rows.iter().map(|row| row.label.clone()).collect()))?;
        self.sync(window, cx)
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.jobs.active().is_none()
            && let Some(row) = self.selected.and_then(|index| self.rows.get(index))
        {
            cx.emit(LibraryEvent::Open(row.path.clone()));
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if self.jobs.active().is_none() {
            return Ok(());
        }
        self.jobs.cancel();
        self.worker = None;
        self.ticker = None;
        self.status = "Cancelled. Refresh to reload the library.".into();
        self.clear_snapshot(&mut GpuiContext { window, app: cx })?;
        self.sync(window, cx)
    }

    fn clear_rows(&mut self, context: &mut GpuiContext<'_>) -> Result<()> {
        self.rows.clear();
        self.selected = None;
        self.controls.notes.set_rows(context, Rc::default())
    }

    fn clear_snapshot(&mut self, context: &mut GpuiContext<'_>) -> Result<()> {
        self.snapshot = None;
        self.folder = None;
        self.folders.clear();
        self.clear_rows(context)?;
        self.controls.folders.set_rows(context, Rc::default())
    }

    fn fail(&mut self, error: impl std::fmt::Display, window: &mut Window, cx: &mut Context<Self>) {
        self.jobs.cancel();
        self.status = error.to_string();
        cx.emit(LibraryEvent::Error(self.status.clone()));
        if let Err(error) = self.clear_snapshot(&mut GpuiContext { window, app: cx }).and_then(|()| self.sync(window, cx)) {
            cx.emit(LibraryEvent::Error(error.to_string()));
        }
        cx.notify();
    }

    fn sync(&self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.controls.sync(self, &mut GpuiContext { window, app: cx })?;
        cx.notify();
        Ok(())
    }
}
