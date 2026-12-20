use super::super::Application;
use gpui_kit::{Context, Window};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs,
    contract::{
        dialog::{Dialogs, Request, Response},
        error::{Result, UiError},
    },
};
use std::rc::Rc;

impl Application {
    pub(in super::super) fn present(
        &mut self,
        request: Request,
        complete: impl Fn(&mut Self, Result<Response>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.floating_owner(window, cx).or_else(|| self.owner.clone()) else {
            complete(self, Err(UiError::Detached), window, cx);
            self.report(UiError::Detached, cx);
            return;
        };
        let complete = Rc::new(complete);
        let delivered = complete.clone();
        let target = cx.weak_entity();
        let context = &mut GpuiContext { window, app: cx };
        let callback = owner.callback(
            context,
            move |result, context| {
                target
                    .update(context.app, |app, cx| {
                        app.preview.dialogs = app.preview.dialogs.saturating_sub(1);
                        delivered(app, result, context.window, cx);
                        app.update_preview_visibility(cx);
                        app.update_media_visibility(cx);
                    })
                    .map_err(|_| UiError::Detached)
            },
            Rc::new(|error| eprintln!("Cannot deliver application dialog completion: {error}")),
        );
        match callback {
            Ok(callback) => {
                self.preview.dialogs = self.preview.dialogs.saturating_add(1);
                if let Some(view) = &self.preview.view {
                    view.update(context.app, |view, cx| view.set_active(false, cx));
                }
                GpuiDialogs::new(&owner).present(context, request, Box::new(move |result| callback(result)));
                self.update_media_visibility(cx);
            }
            Err(error) => {
                complete(self, Err(error.clone()), window, cx);
                self.report(error, cx);
            }
        }
    }
}
