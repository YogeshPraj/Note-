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
    color_picker::{ColorPicker, ColorPickerState},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState},
    select::{Select, SelectState},
};
use gpui::{App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div};
use std::{rc::Rc, sync::atomic::Ordering};

type Options = SelectState<Vec<SharedString>>;

enum Picker {
    Choice { prompt: String, state: Entity<Options> },
    Colour(Entity<ColorPickerState>),
    Font { face: Entity<Options>, size: Entity<InputState>, loaded: bool },
}

struct PickerView {
    picker: Picker,
    error: Option<String>,
    pending: Rc<Pending>,
    _closed: Subscription,
    task: Option<Task<()>>,
}

pub(super) fn present(context: &mut GpuiContext<'_>, request: Request, pending: Rc<Pending>) {
    let prepared = prepare(request, context.window, context.app);
    let (title, picker, cancel, initial_face) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            pending.finish(Err(error), context.app);
            return;
        }
    };
    let closed = pending.observe_owner(context.app);
    let view = context.app.new(|_| PickerView { picker, error: None, pending: pending.clone(), _closed: closed, task: None });
    if let Some(face) = initial_face {
        view.update(context.app, |view, cx| view.load_fonts(face, context.window, cx));
    }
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

type Prepared = (String, Picker, Response, Option<String>);

fn prepare(request: Request, window: &mut Window, cx: &mut App) -> Result<Prepared> {
    match request {
        Request::Choice { title, prompt, choices } => {
            if choices.is_empty() {
                return Err(UiError::InvalidInput("A choice picker requires at least one choice"));
            }
            let items = choices.into_iter().map(Into::into).collect::<Vec<SharedString>>();
            let state = cx.new(|cx| SelectState::new(items, Some(IndexPath::new(0)), window, cx));
            Ok((title, Picker::Choice { prompt, state }, Response::Choice(None), None))
        }
        Request::Colour(color) => {
            let state = cx.new(|cx| {
                let mut state = ColorPickerState::new(window, cx);
                state.set_value(theme::color(color), window, cx);
                state
            });
            Ok(("Choose color".into(), Picker::Colour(state), Response::Colour(None), None))
        }
        Request::Font { face, points } => {
            if points <= 0 {
                return Err(UiError::InvalidInput("Font size must be a positive number of points"));
            }
            let options = cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx).searchable(true));
            let size = cx.new(|cx| InputState::new(window, cx).default_value(points.to_string()));
            Ok(("Choose font".into(), Picker::Font { face: options, size, loaded: false }, Response::Font(None), Some(face)))
        }
        _ => Err(UiError::InvalidInput("The request is not a choice, color, or font picker")),
    }
}

impl PickerView {
    fn accept(&mut self, cx: &mut Context<Self>) -> Option<Response> {
        let result = match &self.picker {
            Picker::Choice { state, .. } => {
                state.read(cx).selected_index(cx).map(|index| Response::Choice(Some(index.row))).ok_or(UiError::InvalidInput("Select a choice"))
            }
            Picker::Colour(state) => state
                .read(cx)
                .value()
                .filter(|color| (color.a - 1.0).abs() <= f32::EPSILON)
                .map(|color| Response::Colour(Some(theme::shared_color(color))))
                .ok_or(UiError::InvalidInput("Choose a fully opaque color")),
            Picker::Font { face, size, loaded } => {
                if *loaded {
                    font_response(face.read(cx).selected_value(), &size.read(cx).value())
                } else {
                    Err(UiError::InvalidInput("Wait for the font families to finish loading"))
                }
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

    fn load_fonts(&mut self, initial: String, window: &Window, cx: &mut Context<Self>) {
        let system = cx.text_system().clone();
        let task = cx.background_executor().spawn(async move { system.all_font_names() });
        let pending = self.pending.clone();
        let app = cx.to_async();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let mut fonts = task.await;
            if pending.cancelled.load(Ordering::Acquire) {
                return;
            }
            fonts.sort();
            fonts.dedup();
            let result = cx.update(|window, cx| this.update(cx, |this, cx| this.receive_fonts(fonts, &initial, window, cx)));
            if !matches!(result, Ok(Ok(()))) {
                app.update(|cx| pending.finish(Err(UiError::Detached), cx));
            }
        }));
    }

    fn receive_fonts(&mut self, fonts: Vec<String>, initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Picker::Font { face, loaded, .. } = &mut self.picker else {
            return;
        };
        let selected = fonts.iter().position(|font| font == initial);
        self.error = if fonts.is_empty() {
            Some("No installed font families were found".into())
        } else if selected.is_none() {
            Some("The requested font is unavailable; choose an installed font family".into())
        } else {
            None
        };
        face.update(cx, |face, cx| {
            face.set_items(fonts.into_iter().map(Into::into).collect(), window, cx);
            face.set_selected_index(selected.map(IndexPath::new), window, cx);
        });
        *loaded = true;
        cx.notify();
    }
}

fn font_response(face: Option<&SharedString>, size: &str) -> Result<Response> {
    let face = face.ok_or(UiError::InvalidInput("Choose an installed font family"))?;
    let points =
        size.trim().parse::<i32>().ok().filter(|points| *points > 0).ok_or(UiError::InvalidInput("Font size must be a positive whole number of points"))?;
    Ok(Response::Font(Some((face.to_string(), points))))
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
            Picker::Colour(state) => ColorPicker::new(state).label("Color").accessibility_label("Choose color").into_any_element(),
            Picker::Font { face, size, loaded } => {
                let preview = face.read(cx).selected_value().cloned().unwrap_or_else(|| cx.theme().font_family.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::length(spacing.md))
                    .child("Font family")
                    .child(Select::new(face).id("picker-font").accessibility_label("Font family").disabled(!loaded))
                    .child("Size in points")
                    .child(Input::new(size).id("picker-font-size").aria_label("Size in points"))
                    .child(div().font_family(preview).child("Aa Bb 0123456789"))
                    .into_any_element()
            }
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
