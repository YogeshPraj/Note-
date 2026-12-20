//! Shared hosting for the service dialogs and results: Kit forms in a dialog, read-only result tabs, and checked edits
//! of a document by identity and revision.
use super::{Application, Page, error::ServiceError, error::ServiceResult};
use gpui_kit::{App, AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _};
use notepp_core::edit::DateTime;
use notepp_ui_gpui::{
    contract::dialog::{Buttons, Icon, Message, Reply, Request, Response},
    forms::{Form, FormEvent, Spec, Values},
};
use std::{cell::Cell, ops::Range, rc::Rc, time::Duration};

const CLEAR_AFTER: Duration = Duration::from_secs(30);

type Closer = Rc<dyn Fn(&mut Window, &mut App)>;

/// A mounted form and how to close its dialog.
#[derive(Clone)]
pub(in crate::application) struct FormHost {
    pub(in crate::application) form: Entity<Form>,
    close: Closer,
    released: Rc<Cell<bool>>,
}

impl std::fmt::Debug for FormHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormHost").finish_non_exhaustive()
    }
}

impl FormHost {
    pub(in crate::application) fn close(&self, app: &mut Application, window: &mut Window, cx: &mut Context<Application>) {
        if !self.released.replace(true) {
            app.preview.dialogs = app.preview.dialogs.saturating_sub(1);
        }
        (self.close)(window, cx);
        app.update_preview_visibility(cx);
    }
}

/// The local civil time, as the original Brain used for note dates and entry times.
pub(super) fn now() -> DateTime {
    crate::platform::native::local_time()
}

/// What an edit applies to: a document, optionally pinned to a revision, and a range (the selection by default).
#[derive(Debug, Clone)]
pub(super) struct Target {
    pub(super) id: u64,
    pub(super) revision: Option<u64>,
    pub(super) range: Option<Range<usize>>,
}

impl Application {
    /// Show `spec` as a modal dialog. `handler` receives every form event and closes the dialog through the host.
    pub(in crate::application) fn open_form(
        &mut self,
        spec: Spec<'_>,
        initial: Option<&Values>,
        handler: impl Fn(&mut Self, &FormHost, &FormEvent, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<FormHost> {
        let title = spec.title.to_string();
        let form = match Form::mount(spec, initial, window, cx) {
            Ok(form) => form,
            Err(error) => {
                self.report(error, cx);
                return None;
            }
        };
        let released = Rc::new(Cell::new(false));
        let (target, view, flag) = (cx.weak_entity(), form.clone(), released.clone());
        let dialog = window.open_dialog(cx, move |dialog, _, _| {
            let (target, flag) = (target.clone(), flag.clone());
            dialog.title(title.clone()).overlay_closable(false).child(view.clone()).on_close(move |_, _, cx| {
                if flag.replace(true) {
                    return;
                }
                if let Err(error) = target.update(cx, |app, cx| {
                    app.preview.dialogs = app.preview.dialogs.saturating_sub(1);
                    app.update_preview_visibility(cx);
                }) {
                    eprintln!("Cannot release a service dialog: {error}");
                }
            })
        });
        let host = FormHost { form: form.clone(), close: Rc::new(move |window, cx| window.close_dialog_by_id(dialog, cx)), released };
        self.preview.dialogs = self.preview.dialogs.saturating_add(1);
        if let Some(view) = &self.preview.view {
            view.update(cx, |view, cx| view.set_active(false, cx));
        }
        let events = host.clone();
        self.subscriptions.push(cx.subscribe_in(&form, window, move |app, _, event, window, cx| handler(app, &events, event, window, cx)));
        Some(host)
    }

    /// A message the user must acknowledge.
    pub(in crate::application) fn tell(&mut self, title: &str, text: &str, icon: Icon, window: &mut Window, cx: &mut Context<Self>) {
        let message = Message { title: title.into(), text: text.into(), icon, buttons: Buttons::Ok };
        self.present(Request::Message(message), |_, _, _, _| {}, window, cx);
    }

    /// A yes/no question; `yes` runs only on an explicit Yes.
    pub(super) fn confirm(
        &mut self,
        title: &str,
        text: &str,
        yes: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = Message { title: title.into(), text: text.into(), icon: Icon::Question, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => yes(app, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// A yes/no question whose answer is always delivered; anything but an explicit Yes (including a failed dialog) is no.
    pub(super) fn ask(
        &mut self,
        title: &str,
        text: &str,
        answer: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = Message { title: title.into(), text: text.into(), icon: Icon::Question, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| {
                let yes = matches!(result, Ok(Response::Message(Reply::Yes)));
                answer(app, yes, window, cx);
            },
            window,
            cx,
        );
    }

    /// Run `work` on a worker thread and deliver its value on the UI thread. Nothing is delivered after the application
    /// is gone; the caller checks document identity and revision in `done`.
    #[expect(clippy::unused_self, reason = "called as a method by many modules owned elsewhere")]
    pub(in crate::application) fn spawn_job<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.background_spawn(async move { work() });
        cx.spawn_in(window, async move |entity, cx| {
            let value = task.await;
            let delivered = cx.update(|window, cx| entity.update(cx, |app, cx| done(app, value, window, cx))).and_then(std::convert::identity);
            if let Err(error) = delivered {
                eprintln!("Cannot deliver a service result: {error}");
            }
        })
        .detach();
    }

    /// Copy a secret so that it stays out of the clipboard history, and clear it after 30 seconds unless something else
    /// was copied meanwhile. `done` is the notice shown.
    pub(super) fn copy_hidden(&mut self, text: &str, done: &str, window: &mut Window, cx: &mut Context<Self>) {
        let copied = crate::platform::clipboard::owner(window)
            .and_then(|owner| crate::platform::services_secret::copy_secret(owner, text).map(|sequence| (owner, sequence)));
        let (owner, sequence) = match copied {
            Ok(done) => done,
            Err(error) => {
                self.report(format!("The clipboard could not be written: {error}"), cx);
                return;
            }
        };
        self.services.clip.hide(sequence, text);
        self.report(done, cx);
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(CLEAR_AFTER).await;
            if let Err(error) = crate::platform::services_secret::clear_if_unchanged(owner, sequence) {
                eprintln!("The clipboard could not be cleared: {error}");
            }
        })
        .detach();
    }

    /// Show `text` in a new read-only tab (a snapshot: nothing is written to disk).
    pub(super) fn show_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = crate::rust_editor::limits::check_document(text) {
            self.report(error, cx);
            return;
        }
        self.new_document(text, None, window, cx);
        if let Some(Page::Document(doc)) = self.pages.get(self.active) {
            doc.editor.update(cx, |editor, _| editor.model.set_read_only(true));
        }
    }

    /// The active text document's identity and revision, the state a worker's result must still match.
    pub(super) fn active_stamp(&self, cx: &Context<Self>) -> Option<(u64, u64)> {
        self.document().map(|doc| (doc.id, doc.editor.read(cx).model.revision()))
    }

    /// Replace `range` of document `id` as one undo step. With `revision`, the document must be unchanged since.
    ///
    /// # Errors
    /// `Stale` when the document closed or changed, `Io` for a read-only document or the 8 MiB / 64 KiB limits.
    pub(super) fn replace_in(&mut self, target: Target, text: &str, window: &mut Window, cx: &mut Context<Self>) -> ServiceResult<()> {
        let Target { id, revision, range } = target;
        let index = self.document_index(id).ok_or(ServiceError::Stale("The document was closed; nothing was inserted."))?;
        let Page::Document(doc) = &self.pages[index] else { return Err(ServiceError::Stale("The document was closed; nothing was inserted.")) };
        let editor = doc.editor.clone();
        editor.update(cx, |editor, cx| {
            if revision.is_some_and(|expected| expected != editor.model.revision()) {
                return Err(ServiceError::Stale("The document changed in the meantime; nothing was inserted."));
            }
            let range = range.unwrap_or_else(|| editor.model.selection());
            let mut result = editor.model.text();
            if range.end > result.len() || !result.is_char_boundary(range.start) || !result.is_char_boundary(range.end) {
                return Err(ServiceError::Stale("The document changed in the meantime; nothing was inserted."));
            }
            result.replace_range(range.clone(), text);
            crate::rust_editor::limits::check_document(&result)?;
            editor.model.replace(range, text)?;
            editor.changed(window, cx);
            Ok(())
        })
    }
}
