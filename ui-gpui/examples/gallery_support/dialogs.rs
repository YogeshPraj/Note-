use gpui::component::{ActiveTheme, button::Button};
use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs, GpuiWindow,
    contract::{
        dialog::{Buttons, Dialogs, FileFilter, FileRequest, Icon, Message, Request, Response},
        error::{Result, UiError},
        theme::Theme,
    },
    theme,
};
use std::rc::Rc;

#[derive(Debug)]
pub(super) struct DialogDemo {
    owner: GpuiWindow,
    result: String,
}

impl DialogDemo {
    pub(super) fn new(owner: GpuiWindow) -> Self {
        Self { owner, result: "Choose a picker. Selecting a save destination does not write a file.".into() }
    }

    fn open(&mut self, kind: usize, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let request = Self::request(kind, cx)?;
        let target = cx.entity().downgrade();
        let context = &mut GpuiContext { window, app: cx };
        let report = self.owner.callback(
            context,
            move |result: Result<Response>, context| {
                target
                    .update(context.app, |view, cx| {
                        view.result = format!("{result:?}");
                        cx.notify();
                    })
                    .map_err(|_| UiError::Detached)
            },
            Rc::new(|error| eprintln!("Picker example callback failed: {error}")),
        )?;
        GpuiDialogs::new(&self.owner).present(context, request, Box::new(move |result| report(result)));
        Ok(())
    }

    fn request(kind: usize, cx: &Context<Self>) -> Result<Request> {
        Ok(match kind {
            0 => Request::Message(Message {
                title: "Example message".into(),
                text: "This gallery uses only example data.".into(),
                icon: Icon::Question,
                buttons: Buttons::YesNoCancel,
            }),
            1 | 2 => {
                let mut request = FileRequest::new(
                    if kind == 1 { "Open example files" } else { "Choose an example save destination" },
                    vec![FileFilter::new("Markdown", &["*.md", "*.markdown"]), FileFilter::new("Text", &["*.txt"]), FileFilter::new("All files", &["*"])],
                );
                if kind == 1 {
                    request.multiple = true;
                    Request::Open(request)
                } else {
                    request.name = "example.md".into();
                    Request::Save(request)
                }
            }
            3 => Request::Folder { title: "Choose an example folder".into() },
            4 => Request::Choice { title: "Example choice".into(), prompt: "Choose a format".into(), choices: vec!["Text".into(), "Markdown".into()] },
            5 => Request::Colour(Theme::light().colors.accent),
            6 => Request::Font { face: cx.theme().font_family.to_string(), points: 12 },
            _ => return Err(UiError::InvalidInput("Unknown example picker")),
        })
    }
}

impl Render for DialogDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = Theme::default().spacing;
        let choices = ["Message", "Open files", "Save destination", "Folder", "Choice", "Color", "Font"];
        div()
            .flex()
            .flex_col()
            .p(theme::length(spacing.xl))
            .gap(theme::length(spacing.md))
            .child(div().flex().flex_wrap().gap(theme::length(spacing.sm)).children(choices.into_iter().enumerate().map(|(kind, label)| {
                Button::new(("dialog-example", kind)).label(label).on_click(cx.listener(move |view, _, window, cx| {
                    if let Err(error) = view.open(kind, window, cx) {
                        view.result = error.to_string();
                        cx.notify();
                    }
                }))
            })))
            .child(self.result.clone())
    }
}
