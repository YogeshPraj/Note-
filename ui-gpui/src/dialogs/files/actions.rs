use super::{
    Activity, FileView,
    io::{self, Checked, Scan},
    rows::Rows,
};
use crate::contract::{
    dialog::Response,
    error::{Result, UiError},
};
use gpui::component::{
    WindowExt,
    list::{ListEvent, ListState},
};
use gpui::{Context, Entity, Window};
use std::path::PathBuf;

impl FileView {
    pub(super) fn scan(&mut self, directory: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let cancel = self.cancellation();
        let filter = self.request.filters[self.request.filter].clone();
        self.activity = Activity::Reading;
        self.error = None;
        if let Some(directory) = &directory {
            self.path.update(cx, |path, cx| path.set_value(directory.to_string_lossy().into_owned(), window, cx));
        }
        self.path_edited = false;
        self.directory = None;
        self.exact_name = None;
        self.replacement = None;
        self.replace_checked = false;
        self.checked.borrow_mut().clear();
        self.list.update(cx, |list, cx| {
            list.delegate_mut().entries.clear();
            list.set_selected_index(None, window, cx);
            cx.notify();
        });
        let worker_cancel = cancel.clone();
        let worker = cx.background_executor().spawn(async move { io::scan(directory, &filter, &worker_cancel) });
        let pending = self.pending.clone();
        let app = cx.to_async();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = worker.await;
            if cancel.cancelled() {
                return;
            }
            let updated = cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    this.activity = Activity::Idle;
                    match result {
                        Ok(Scan::Ready(listing)) => this.receive(listing, window, cx),
                        Ok(Scan::Cancelled) => {}
                        Err(error) => {
                            this.error = Some(error.to_string());
                            cx.notify();
                        }
                    }
                    window.refresh();
                })
            });
            if !matches!(updated, Ok(Ok(()))) {
                app.update(|cx| pending.finish(Err(UiError::Detached), cx));
            }
        }));
        window.refresh();
        cx.notify();
    }

    pub(super) fn navigate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.path_edited
            && let Some(directory) = &self.directory
        {
            self.scan(Some(directory.clone()), window, cx);
            return;
        }
        let typed = self.path.read(cx).value();
        if typed.is_empty() {
            self.error = Some("Enter a folder path".into());
            cx.notify();
            return;
        }
        let path = PathBuf::from(typed.as_str());
        let path = if path.is_absolute() {
            path
        } else if let Some(directory) = &self.directory {
            directory.join(path)
        } else {
            path
        };
        self.scan(Some(path), window, cx);
    }

    pub(super) fn list_event(&mut self, _: &Entity<ListState<Rows>>, event: &ListEvent, window: &mut Window, cx: &mut Context<Self>) {
        let index = match event {
            ListEvent::Select(index) | ListEvent::Confirm(index) => *index,
            ListEvent::Cancel => {
                self.finish(if self.save { Response::Saved(None) } else { Response::Files(None) }, window, cx);
                return;
            }
        };
        let entry = self.list.read(cx).delegate().entries.get(index.row).cloned();
        let Some(entry) = entry else {
            self.error = Some("The file list reported a nonexistent row".into());
            cx.notify();
            return;
        };
        self.error.clone_from(&entry.error);
        self.exact_name = None;
        self.replacement = None;
        self.replace_checked = false;
        if !entry.directory && entry.error.is_none() {
            if self.request.multiple && self.checked.borrow().is_empty() && !matches!(event, ListEvent::Confirm(_)) {
                self.name.update(cx, |name, cx| name.set_value("", window, cx));
                self.exact_name = None;
            } else {
                self.name.update(cx, |name, cx| name.set_value(entry.label, window, cx));
                self.exact_name = Some(entry.path.clone());
            }
        }
        if matches!(event, ListEvent::Confirm(_)) && entry.error.is_none() {
            if entry.directory {
                self.scan(Some(entry.path), window, cx);
            } else {
                self.submit(window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.activity != Activity::Idle {
            self.error = Some("Wait for the current file operation to finish".into());
            cx.notify();
            return;
        }
        let selected = self.list.read(cx).selected_index().and_then(|index| self.list.read(cx).delegate().entries.get(index.row)).cloned();
        if let Some(error) = selected.as_ref().and_then(|entry| entry.error.clone()) {
            self.error = Some(error);
            cx.notify();
            return;
        }
        let directory = selected.filter(|entry| entry.directory).map(|entry| entry.path);
        if let Some(directory) = directory {
            self.scan(Some(directory), window, cx);
            return;
        }
        let paths = match self.paths(cx) {
            Ok(paths) => paths,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let cancel = self.cancellation();
        let worker_cancel = cancel.clone();
        let (save, filter) = (self.save, self.request.filter);
        let replacement = self.replacement.clone().filter(|_| self.replace_checked);
        self.activity = Activity::Checking;
        self.error = None;
        let worker = cx.background_executor().spawn(async move { io::check(paths, save, filter, replacement.as_deref(), &worker_cancel) });
        let pending = self.pending.clone();
        let app = cx.to_async();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = worker.await;
            if cancel.cancelled() {
                return;
            }
            let updated = cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    this.activity = Activity::Idle;
                    this.checked_result(result, window, cx);
                    window.refresh();
                })
            });
            if !matches!(updated, Ok(Ok(()))) {
                app.update(|cx| pending.finish(Err(UiError::Detached), cx));
            }
        }));
        window.refresh();
        cx.notify();
    }

    fn paths(&self, cx: &Context<Self>) -> Result<Vec<PathBuf>> {
        if self.request.multiple && !self.checked.borrow().is_empty() {
            let list = self.list.read(cx);
            return self
                .checked
                .borrow()
                .iter()
                .map(|index| {
                    list.delegate()
                        .entries
                        .get(*index)
                        .map(|entry| entry.path.clone())
                        .ok_or(UiError::Backend { operation: "Reading the selected files", detail: "A selected row no longer exists".into() })
                })
                .collect();
        }
        if let Some(path) = &self.exact_name {
            return Ok(vec![path.clone()]);
        }
        let name = self.name.read(cx).value();
        if name.is_empty() {
            return Err(UiError::InvalidInput("Select a file or enter a file name"));
        }
        let directory = self.directory.as_ref().ok_or(UiError::InvalidInput("Choose a readable folder first"))?;
        Ok(vec![directory.join(name.as_str())])
    }

    fn checked_result(&mut self, result: Result<Checked>, window: &mut Window, cx: &mut Context<Self>) {
        match result {
            Ok(Checked::Accepted(response)) => {
                self.finish(response, window, cx);
            }
            Ok(Checked::Replace(path)) => {
                self.replacement = Some(path);
                self.replace_checked = false;
                self.error = Some("This file already exists. Confirm replacement below before saving".into());
            }
            Ok(Checked::Cancelled) => {}
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn finish(&mut self, response: Response, window: &mut Window, cx: &mut Context<Self>) {
        self.pending.finish(Ok(response), cx);
        if let Some(dialog) = self.dialog {
            window.close_dialog_by_id(dialog, cx);
        }
    }
}
