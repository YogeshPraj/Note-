use self::{
    io::{Cancellation, Listing},
    rows::Rows,
};
use super::{pickers::footer, session::Pending};
use crate::{
    GpuiContext,
    contract::{
        dialog::{FileRequest, Response},
        error::UiError,
    },
};
use gpui::component::{
    IndexPath, WindowExt,
    dialog::DialogId,
    input::{InputEvent, InputState},
    list::ListState,
    select::{SelectEvent, SelectState},
};
use gpui::{AppContext, Context, Entity, ParentElement, SharedString, Subscription, Task, Window};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod actions;
mod io;
mod render;
mod rows;

type Filters = SelectState<Vec<SharedString>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activity {
    Reading,
    Checking,
    Idle,
}

struct FileView {
    request: FileRequest,
    save: bool,
    pending: Rc<Pending>,
    dialog: Option<DialogId>,
    directory: Option<PathBuf>,
    path_edited: bool,
    path: Entity<InputState>,
    name: Entity<InputState>,
    filters: Entity<Filters>,
    list: Entity<ListState<Rows>>,
    checked: Rc<RefCell<BTreeSet<usize>>>,
    exact_name: Option<PathBuf>,
    error: Option<String>,
    activity: Activity,
    replacement: Option<PathBuf>,
    replace_checked: bool,
    cancel: Arc<AtomicBool>,
    task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

pub(super) fn present(context: &mut GpuiContext<'_>, request: FileRequest, save: bool, pending: Rc<Pending>) {
    if let Err(error) =
        request.validate().and(if save && request.multiple { Err(UiError::InvalidInput("A save picker cannot select multiple files")) } else { Ok(()) })
    {
        pending.finish(Err(error), context.app);
        return;
    }
    let title = request.title.clone();
    let initial = request.directory.clone();
    let view = context.app.new(|cx| FileView::new(request, save, pending.clone(), context.window, cx));
    view.update(context.app, |view, cx| view.scan(initial, context.window, cx));
    let picker = view.clone();
    let dialog = context.window.open_dialog(context.app, move |dialog, _, cx| {
        let accepted = picker.clone();
        let pending = pending.clone();
        let busy = picker.read(cx).activity != Activity::Idle;
        dialog
            .title(title.clone())
            .overlay_closable(false)
            .child(picker.clone())
            .footer(footer(if save { "Save" } else { "Open" }, busy))
            .on_ok(move |_, window, cx| {
                accepted.update(cx, |view, cx| view.submit(window, cx));
                false
            })
            .on_close(move |_, _, cx| pending.finish(Ok(if save { Response::Saved(None) } else { Response::Files(None) }), cx))
    });
    view.update(context.app, |view, _| view.dialog = Some(dialog));
}

impl FileView {
    fn new(request: FileRequest, save: bool, pending: Rc<Pending>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = cx.new(|cx| InputState::new(window, cx));
        let name = cx.new(|cx| InputState::new(window, cx).default_value(request.name.clone()));
        let filter_items = request.filters.iter().map(|filter| SharedString::from(format!("{} ({})", filter.label, filter.patterns.join(", ")))).collect();
        let filters = cx.new(|cx| SelectState::new(filter_items, Some(IndexPath::new(request.filter)), window, cx));
        let checked = Rc::new(RefCell::new(BTreeSet::new()));
        let rows = Rows { checked: checked.clone(), multiple: request.multiple, ..Rows::default() };
        let list = cx.new(|cx| ListState::new(rows, window, cx).searchable(false));
        let subscriptions = vec![
            pending.observe_owner(cx),
            cx.subscribe_in(&list, window, Self::list_event),
            cx.subscribe_in(&filters, window, |view, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(_)) = event
                    && let Some(index) = view.filters.read(cx).selected_index(cx)
                {
                    view.request.filter = index.row;
                    view.scan(view.directory.clone(), window, cx);
                }
            }),
            cx.subscribe_in(&path, window, |view, _, event, window, cx| match event {
                InputEvent::Change => view.path_edited = true,
                InputEvent::PressEnter { .. } => view.navigate(window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe_in(&name, window, |view, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    view.exact_name = None;
                    view.checked.borrow_mut().clear();
                    view.replacement = None;
                    view.replace_checked = false;
                    view.list.update(cx, |list, cx| {
                        list.set_selected_index(None, window, cx);
                        cx.notify();
                    });
                    cx.notify();
                }
            }),
        ];
        Self {
            request,
            save,
            pending,
            dialog: None,
            directory: None,
            path_edited: false,
            path,
            name,
            filters,
            list,
            checked,
            exact_name: None,
            error: None,
            activity: Activity::Reading,
            replacement: None,
            replace_checked: false,
            cancel: Arc::new(AtomicBool::new(false)),
            task: None,
            _subscriptions: subscriptions,
        }
    }

    fn cancellation(&mut self) -> Cancellation {
        self.cancel.store(true, Ordering::Release);
        self.cancel = Arc::new(AtomicBool::new(false));
        Cancellation(self.cancel.clone(), self.pending.cancelled.clone())
    }

    fn receive(&mut self, listing: Listing, window: &mut Window, cx: &mut Context<Self>) {
        self.path.update(cx, |path, cx| path.set_value(listing.directory.to_string_lossy().into_owned(), window, cx));
        self.directory = Some(listing.directory);
        self.path_edited = false;
        self.checked.borrow_mut().clear();
        self.exact_name = None;
        self.replacement = None;
        self.replace_checked = false;
        self.list.update(cx, |list, cx| {
            list.delegate_mut().entries = listing.entries;
            list.set_selected_index(None, window, cx);
            cx.notify();
        });
        cx.notify();
    }
}

impl Drop for FileView {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
