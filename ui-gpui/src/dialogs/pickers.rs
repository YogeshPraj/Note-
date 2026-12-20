use super::session::Pending;
use crate::{
    GpuiContext,
    contract::{
        dialog::{Request, Response},
        error::{Result, UiError},
        theme::Theme as SharedTheme,
    },
    theme,
};
use gpui::StatefulInteractiveElement as _;
use gpui::component::{
    ActiveTheme, Disableable, IndexPath, WindowExt,
    button::{Button, ButtonVariants},
    dialog::{DialogAction, DialogClose, DialogFooter},
    select::{Select, SelectState},
};
use gpui::{App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window, div};
use std::rc::Rc;

type Options = SelectState<Vec<SharedString>>;

/// The choice list: no system dialog offers one. Colors and fonts use the system's own (`platform`).
enum Picker {
    Choice { prompt: String, state: Entity<Options> },
}

struct PickerView {
    picker: Picker,
    error: Option<String>,
    pending: Rc<Pending>,
    _closed: Subscription,
}

pub(super) fn present(context: &mut GpuiContext<'_>, request: Request, pending: Rc<Pending>) {
    let prepared = prepare(request, context.window, context.app);
    let (title, picker, cancel) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            pending.finish(Err(error), context.app);
            return;
        }
    };
    let closed = pending.observe_owner(context.app);
    let view = context.app.new(|_| PickerView { picker, error: None, pending: pending.clone(), _closed: closed });
    context.window.open_dialog(context.app, move |dialog, _, _| {
        let accepted = view.clone();
        let pending = pending.clone();
        let cancel = cancel.clone();
        dialog
            .title(title.clone())
            .overlay_closable(false)
            .child(view.clone())
            .footer(footer("OK", false))
            .on_ok(move |_, _, cx| {
                let result = accepted.update(cx, PickerView::accept);
                if let Some(response) = result {
                    let pending = accepted.read(cx).pending.clone();
                    pending.finish(Ok(response), cx);
                    true
                } else {
                    false
                }
            })
            .on_close(move |_, _, cx| pending.finish(Ok(cancel.clone()), cx))
    });
}

type Prepared = (String, Picker, Response);

fn prepare(request: Request, window: &mut Window, cx: &mut App) -> Result<Prepared> {
    match request {
        Request::Choice { title, prompt, choices } => {
            if choices.is_empty() {
                return Err(UiError::InvalidInput("A choice picker requires at least one choice"));
            }
            let items = choices.into_iter().map(Into::into).collect::<Vec<SharedString>>();
            let state = cx.new(|cx| SelectState::new(items, Some(IndexPath::new(0)), window, cx));
            Ok((title, Picker::Choice { prompt, state }, Response::Choice(None)))
        }
        _ => Err(UiError::InvalidInput("The request is not a choice picker")),
    }
}

impl PickerView {
    fn accept(&mut self, cx: &mut Context<Self>) -> Option<Response> {
        let result = match &self.picker {
            Picker::Choice { state, .. } => {
                state.read(cx).selected_index(cx).map(|index| Response::Choice(Some(index.row))).ok_or(UiError::InvalidInput("Select a choice"))
            }
        };
        match result {
            Ok(response) => Some(response),
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                None
            }
        }
    }
}

impl Render for PickerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = SharedTheme::default().spacing;
        let content = match &self.picker {
            Picker::Choice { prompt, state } => div()
                .flex()
                .flex_col()
                .gap(theme::length(spacing.md))
                .child(prompt.clone())
                .child(Select::new(state).id("picker-choice").accessibility_label(prompt.clone()).title_prefix("Choice"))
                .into_any_element(),
        };
        div().flex().flex_col().gap(theme::length(spacing.md)).child(content).children(
            self.error
                .iter()
                .enumerate()
                .map(|(index, error)| div().id(("picker-error", index)).role(gpui::Role::Alert).text_color(cx.theme().danger).child(error.clone())),
        )
    }
}

pub(super) fn footer(label: &'static str, disabled: bool) -> DialogFooter {
    DialogFooter::new()
        .child(DialogClose::new().trigger(|button| button.label("Cancel")))
        .child(DialogAction::new().child(Button::new("picker-ok").primary().label(label).disabled(disabled)))
}
