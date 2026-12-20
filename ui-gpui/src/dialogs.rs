use crate::{
    GpuiContext, GpuiWindow,
    contract::{
        dialog::{Buttons, Completion, Dialogs, Icon, Message, Reply, Request, Response},
        error::{Result, UiError},
    },
};
use gpui::{App, PathPromptOptions, PromptLevel};
use std::{fmt, future::Future, rc::Rc};

mod files;
mod pickers;
mod session;
use session::{ModalState, Pending};

/// Asynchronous owner-bound prompts with Kit pickers where native APIs lose contract data.
#[derive(Debug, Clone)]
pub struct GpuiDialogs {
    window: GpuiWindow,
}

impl GpuiDialogs {
    pub fn new(window: &GpuiWindow) -> Self {
        Self { window: window.clone() }
    }

    fn wait(cx: &mut App, pending: Rc<Pending>, future: impl Future<Output = Result<Response>> + 'static) {
        let closed = pending.observe_owner(cx);
        cx.spawn(async move |cx| {
            let result = future.await;
            cx.update(|cx| pending.finish(result, cx));
            drop(closed);
        })
        .detach();
    }

    fn message(context: &mut GpuiContext<'_>, message: &Message, pending: Rc<Pending>) {
        let replies = replies(message.buttons);
        let answers: Vec<&str> = replies
            .iter()
            .map(|reply| match reply {
                Reply::Ok => "OK",
                Reply::Yes => "Yes",
                Reply::No => "No",
                Reply::Cancel => "Cancel",
            })
            .collect();
        let level = match message.icon {
            Icon::Info | Icon::Question => PromptLevel::Info,
            Icon::Warning => PromptLevel::Warning,
            Icon::Error => PromptLevel::Critical,
        };
        let receiver = context.window.prompt(level, &message.title, Some(&message.text), &answers, context.app);
        Self::wait(context.app, pending, async move {
            let index = receiver.await.map_err(|error| backend("Receiving a message reply", error))?;
            replies
                .get(index)
                .copied()
                .map(Response::Message)
                .ok_or(UiError::Backend { operation: "Receiving a message reply", detail: "The prompt returned an unknown button".into() })
        });
    }

    fn folder(context: &mut GpuiContext<'_>, title: String, pending: Rc<Pending>) {
        let receiver = context.app.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(title.into()) });
        Self::wait(context.app, pending, async move {
            let paths = receiver.await.map_err(|error| backend("Receiving a folder selection", error))?.map_err(|error| backend("Choosing a folder", error))?;
            match paths {
                None => Ok(Response::Folder(None)),
                Some(paths) => match paths.as_slice() {
                    [path] => Ok(Response::Folder(Some(path.clone()))),
                    _ => Err(UiError::Backend { operation: "Choosing a folder", detail: "The picker did not return exactly one folder".into() }),
                },
            }
        });
    }
}

impl Dialogs<GpuiContext<'_>> for GpuiDialogs {
    fn present(&self, context: &mut GpuiContext<'_>, request: Request, complete: Completion) {
        if let Err(error) = self.window.ensure(context) {
            complete(Err(error));
            return;
        }
        if !context.app.has_global::<ModalState>() {
            context.app.set_global(ModalState::default());
        }
        if context.app.global::<ModalState>().0.get() || self.window.prompting.get() || context.window.has_active_prompt() {
            complete(Err(UiError::InvalidInput("A dialog is already open for this application")));
            return;
        }
        let pending = Pending::new(self.window.owner, self.window.prompting.clone(), context.app.global::<ModalState>().0.clone(), complete);
        match request {
            Request::Message(message) => Self::message(context, &message, pending),
            Request::Folder { title } => Self::folder(context, title, pending),
            Request::Open(request) => files::present(context, request, false, pending),
            Request::Save(request) => files::present(context, request, true, pending),
            request => pickers::present(context, request, pending),
        }
    }
}

fn replies(buttons: Buttons) -> Vec<Reply> {
    match buttons {
        Buttons::Ok => vec![Reply::Ok],
        Buttons::YesNo { safe_no: true } => vec![Reply::No, Reply::Yes],
        Buttons::YesNo { safe_no: false } => vec![Reply::Yes, Reply::No],
        Buttons::YesNoCancel => vec![Reply::Cancel, Reply::No, Reply::Yes],
    }
}

fn backend(operation: &'static str, error: impl fmt::Display) -> UiError {
    UiError::Backend { operation, detail: error.to_string() }
}
