//! Personal Library: a native browser, not a document or a second editing engine.

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
};

use notepp_core::{commands as c, error::Error, library::Snapshot};
use wxdragon::prelude::*;

use crate::app::{App, Shared};
use crate::widgets::contract::{
    control::{Action, Input, InputEvent, List, ListEvent},
    dialog::{Dialogs, Request, Response},
};

mod controls;
mod jobs;
pub(crate) use controls::Controls;
use jobs::{Output, Row, Worker};

pub(crate) struct State {
    pub controls: Controls,
    root: Option<PathBuf>,
    snapshot: Option<Arc<Snapshot>>,
    folders: Vec<PathBuf>,
    rows: Vec<Row>,
    worker: Option<Worker>,
}

impl State {
    pub fn new(controls: Controls) -> Self {
        let state = Self { controls, root: None, snapshot: None, folders: Vec::new(), rows: Vec::new(), worker: None };
        state.available();
        state
    }

    fn available(&self) {
        self.controls.available(self.worker.is_some(), self.root.is_some(), self.snapshot.is_some());
    }

    fn clear_rows(&mut self) {
        self.rows.clear();
        self.controls.notes.delete_all_items();
        self.controls.notes.set_virtual_rows(Rc::new(Vec::new()));
    }

    fn scan(&mut self) {
        if self.worker.is_some() {
            return self.controls.set_status("A Library operation is running. Cancel it before refreshing.");
        }
        let Some(root) = self.root.clone() else {
            return self.controls.set_status("Choose a folder to browse your Markdown notes.");
        };
        self.snapshot = None;
        self.clear_rows();
        self.folders.clear();
        self.controls.folders.delete_all_items();
        self.controls.folders.set_virtual_rows(Rc::new(Vec::new()));
        match Worker::scan(root) {
            Ok(worker) => {
                self.worker = Some(worker);
                self.controls.set_status("Scanning Library...");
            }
            Err(error) => self.failure(&error),
        }
        self.available();
    }

    fn search(&mut self) {
        if self.worker.is_some() {
            return self.controls.set_status("A Library operation is running. Cancel it before searching.");
        }
        let Some(snapshot) = self.snapshot.clone() else {
            return self.controls.set_status("Choose a folder or Refresh before searching.");
        };
        let folder = self.controls.folders.selected().and_then(|i| self.folders.get(i)).cloned().unwrap_or_default();
        let tags = self.controls.tags.get_value().split_whitespace().map(str::to_owned).collect();
        self.clear_rows();
        match Worker::search(snapshot, self.controls.query.get_value(), tags, folder) {
            Ok(worker) => {
                self.worker = Some(worker);
                self.controls.set_status("Searching Library...");
            }
            Err(error) => self.failure(&error),
        }
        self.available();
    }

    fn failure(&mut self, error: &Error) {
        self.clear_rows();
        self.controls.set_status(&format!("Library: {error}. Refresh to try again."));
        self.controls.panel.layout();
    }

    /// Cancel and join before the window and its controls are destroyed.
    pub fn shutdown(&mut self) -> Result<(), Error> {
        let Some(worker) = self.worker.take() else { return Ok(()) };
        worker.cancel();
        match worker.join() {
            Ok(_) | Err(Error::Cancelled) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

pub(crate) fn wire(app: &Shared) {
    let controls = app.borrow().library.controls;
    for (button, id) in [
        (controls.choose, c::ID_LIBRARY_FOLDER),
        (controls.refresh, c::ID_LIBRARY_REFRESH),
        (controls.search, c::ID_LIBRARY_SEARCH),
        (controls.open, c::ID_LIBRARY_OPEN),
        (controls.cancel, c::ID_LIBRARY_CANCEL),
    ] {
        let a = app.clone();
        if let Err(error) = button.on_activate(&mut (), Rc::new(move |()| crate::app::run_command(&a, id))) {
            controls.ui_failure(&error);
        }
        if let Some(spec) = notepp_core::registry::spec(id) {
            button.set_tooltip(&spec.tooltip_with(app.borrow().keymap.shown(id)));
        }
    }
    for input in [controls.query, controls.tags] {
        let a = app.clone();
        if let Err(error) = input.on_input(
            &mut (),
            Rc::new(move |event| {
                if matches!(event, InputEvent::Submitted(_)) {
                    crate::app::run_command(&a, c::ID_LIBRARY_SEARCH);
                }
            }),
        ) {
            controls.ui_failure(&error);
        }
    }
    let a = app.clone();
    if let Err(error) = controls.folders.on_list_event(
        &mut (),
        Rc::new(move |event| match event {
            Ok(ListEvent::Selected(Some(_))) => crate::app::run_command(&a, c::ID_LIBRARY_SEARCH),
            Ok(_) => {}
            Err(error) => controls.ui_failure(&error),
        }),
    ) {
        controls.ui_failure(&error);
    }
    let a = app.clone();
    if let Err(error) = controls.notes.on_list_event(
        &mut (),
        Rc::new(move |event| match event {
            Ok(ListEvent::Activated(_)) => crate::app::run_command(&a, c::ID_LIBRARY_OPEN),
            Ok(ListEvent::Selected(_)) => {
                if let Ok(app) = a.try_borrow() {
                    app.library.available();
                }
            }
            Err(error) => controls.ui_failure(&error),
        }),
    ) {
        controls.ui_failure(&error);
    }
}

pub(crate) fn run_command(app: &Shared, id: usize) -> bool {
    if !(c::ID_LIBRARY..=c::ID_LIBRARY_CANCEL).contains(&id) {
        return false;
    }
    if id == c::ID_LIBRARY_FOLDER {
        choose_folder(app);
        return true;
    }
    let Ok(mut a) = app.try_borrow_mut() else { return true };
    match id {
        c::ID_LIBRARY => {
            a.ws.open_library();
            if a.library.root.is_none() {
                let App { library, ws, .. } = &mut *a;
                library.root.clone_from(&ws.settings.library_folder);
            }
            a.library.scan();
            a.refresh();
            a.library.controls.query.set_focus();
        }
        c::ID_LIBRARY_REFRESH => a.library.scan(),
        c::ID_LIBRARY_SEARCH => a.library.search(),
        c::ID_LIBRARY_CANCEL => {
            if let Some(worker) = &a.library.worker {
                worker.cancel();
                a.library.controls.set_status("Cancelling Library operation...");
                a.library.controls.cancel.enable(false);
            }
        }
        c::ID_LIBRARY_OPEN => {
            if a.library.worker.is_none()
                && let Some(path) = a.library.controls.notes.selected().and_then(|i| a.library.rows.get(i)).map(|row| row.path.clone())
            {
                let App { ws, ui, .. } = &mut *a;
                ws.open_path(ui, &path);
                a.refresh();
                a.focus_shown();
            }
        }
        _ => {}
    }
    true
}

fn choose_folder(app: &Shared) {
    let frame = {
        let a = app.borrow();
        if a.library.worker.is_some() {
            return;
        }
        a.frame
    };
    let a = app.clone();
    crate::widgets::ask::WxDialogs::new(&frame).present(
        &mut (),
        Request::Folder { title: "Choose your Personal Library folder".into() },
        Box::new(move |reply| match reply {
            Ok(Response::Folder(Some(root))) => chosen_folder(&a, root),
            Ok(Response::Folder(None)) => {}
            Ok(_) => a.borrow().library.controls.ui_failure(&crate::widgets::contract::error::UiError::Backend {
                operation: "Choosing a Library folder",
                detail: "The dialog returned an unexpected response".into(),
            }),
            Err(error) => a.borrow().library.controls.ui_failure(&error),
        }),
    );
}

fn chosen_folder(app: &Shared, root: PathBuf) {
    let mut a = app.borrow_mut();
    a.library.root = Some(root.clone());
    a.ws.settings.library_folder = Some(root);
    if let Err(error) = a.ws.settings.save() {
        a.flash = Some(format!("The Library folder is selected for this session, but settings could not be saved: {error}"));
    }
    a.library.controls.query.set_value("");
    a.library.controls.tags.set_value("");
    a.library.scan();
    a.refresh();
}

impl App {
    pub(crate) fn sync_library(&mut self) {
        let show = self.ws.main_is_library();
        if self.library.controls.panel.is_shown() != show {
            self.library.controls.panel.show(show);
            self.editor_pane.layout();
        }
        if !self.ws.tabs.iter().any(|tab| tab.kind == notepp_core::workspace::TabKind::Library) {
            if let Some(worker) = &self.library.worker {
                worker.cancel();
            }
            if self.library.snapshot.take().is_some() || !self.library.rows.is_empty() {
                self.library.clear_rows();
                self.library.folders.clear();
                self.library.controls.folders.delete_all_items();
                self.library.controls.folders.set_virtual_rows(Rc::new(Vec::new()));
            }
        }
        let root = self.library.root.as_ref().map_or_else(|| "No folder selected".into(), |root| root.display().to_string());
        self.library.controls.root.set_label(&root);
        self.library.controls.root.set_tooltip(&root);
        self.library.available();
    }

    pub(crate) fn poll_library(&mut self) {
        let Some(worker) = self.library.worker.as_ref() else { return };
        if !worker.finished() {
            let progress = &worker.progress;
            let text = if progress.cancel.load(Ordering::Relaxed) {
                "Cancelling Library operation...".into()
            } else if worker.scanning {
                format!("Scanning: {} entries, {} notes...", progress.entries.load(Ordering::Relaxed), progress.notes.load(Ordering::Relaxed))
            } else {
                "Searching Library...".into()
            };
            self.library.controls.set_status(&text);
            return;
        }
        let Some(worker) = self.library.worker.take() else { return };
        match worker.join() {
            Ok(Output::Scanned(snapshot)) => {
                self.library.root = Some(snapshot.root().to_path_buf());
                self.library.folders = std::iter::once(PathBuf::new()).chain(snapshot.folders().iter().cloned()).collect();
                let rows = self.library.folders.iter().map(|p| if p.as_os_str().is_empty() { "All folders".into() } else { p.display().to_string() }).collect();
                self.library.controls.folders.set_virtual_rows(Rc::new(rows));
                self.library.snapshot = Some(snapshot);
                self.library.search();
            }
            Ok(Output::Found(rows)) => {
                let labels = rows.iter().map(|row| row.label.clone()).collect();
                self.library.controls.notes.set_virtual_rows(Rc::new(labels));
                let message = if rows.is_empty() {
                    "No notes match. Change the search, tags or folder; Refresh after saved changes.".into()
                } else {
                    format!("{} notes. Refresh to include saved or external changes.", rows.len())
                };
                self.library.controls.set_status(&message);
                self.library.rows = rows;
            }
            Err(error) => self.library.failure(&error),
        }
        self.library.available();
        self.library.controls.panel.layout();
    }
}
