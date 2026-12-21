use crate::{
    GpuiContext, GpuiWindow,
    contract::{
        dialog::{Buttons, Completion, Dialogs, Icon, Message, Reply, Request, Response},
        error::{Result, UiError},
    },
};
use gpui::{App, PathPromptOptions, PromptLevel};
use std::{fmt, future::Future, rc::Rc};

mod native_files;
mod pickers;
mod session;
use session::{ModalState, Pending};

/// Asynchronous owner-bound prompts: the system's message box and file dialogs, and Kit pickers where no system
/// dialog fits (choices, colour, font).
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
        let saving = message.buttons == Buttons::SaveDiscardCancel;
        let answers: Vec<&str> = replies
            .iter()
            .map(|reply| match reply {
                Reply::Yes if saving => "Save",
                Reply::No if saving => "Don't Save",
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

    /// Wait for a system picker (`platform`) and answer with `wrap` of its choice.
    fn system<T: 'static>(cx: &mut App, picked: Result<crate::platform::Picked<T>>, wrap: fn(Option<T>) -> Response, pending: Rc<Pending>) {
        match picked {
            Ok(picked) => Self::wait(cx, pending, async move { picked.await.map(wrap) }),
            Err(error) => pending.finish(Err(error), cx),
        }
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
            Request::Open(request) => native_files::open(context, &request, pending),
            Request::Save(request) => native_files::save(context, &request, pending),
            Request::Colour(initial) => {
                Self::system(context.app, crate::platform::pick_colour(context.window, context.app, initial), Response::Colour, pending);
            }
            Request::Font { face, points } if points > 0 => {
                Self::system(context.app, crate::platform::pick_font(context.window, context.app, face, points), Response::Font, pending);
            }
            Request::Font { .. } => pending.finish(Err(UiError::InvalidInput("Font size must be a positive number of points")), context.app),
            request @ Request::Choice { .. } => pickers::present(context, request, pending),
        }
    }
}

fn replies(buttons: Buttons) -> Vec<Reply> {
    match buttons {
        Buttons::Ok => vec![Reply::Ok],
        Buttons::YesNo { safe_no: true } => vec![Reply::No, Reply::Yes],
        Buttons::YesNo { safe_no: false } => vec![Reply::Yes, Reply::No],
        Buttons::YesNoCancel => vec![Reply::Cancel, Reply::No, Reply::Yes],
        Buttons::SaveDiscardCancel => vec![Reply::Yes, Reply::No, Reply::Cancel],
    }
}

fn backend(operation: &'static str, error: impl fmt::Display) -> UiError {
    UiError::Backend { operation, detail: error.to_string() }
}
