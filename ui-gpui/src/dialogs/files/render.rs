use super::{Activity, FileView};
use crate::{contract::theme::Theme as SharedTheme, theme};
use gpui::component::{ActiveTheme, Disableable, button::Button, checkbox::Checkbox, input::Input, list::List, select::Select};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div};

impl Render for FileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = SharedTheme::default().spacing;
        let busy = self.activity != Activity::Idle;
        let parent = self.directory.as_ref().and_then(|directory| directory.parent()).map(std::path::Path::to_path_buf);
        let can_up = parent.is_some() && !busy;
        let mut content = div()
            .flex()
            .flex_col()
            .min_w_0()
            .text_size(cx.theme().font_size)
            .gap(theme::length(spacing.md))
            .child("Folder")
            .child(
                div()
                    .flex()
                    .gap(theme::length(spacing.sm))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.path).id("picker-path").aria_label("Folder").disabled(busy)))
                    .child(Button::new("picker-go").label("Go").disabled(busy).on_click(cx.listener(|view, _, window, cx| view.navigate(window, cx))))
                    .child(Button::new("picker-up").label("Up").disabled(!can_up).on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(parent) = &parent {
                            view.scan(Some(parent.clone()), window, cx);
                        }
                    }))),
            )
            .child(div().h(theme::length(spacing.xxl * 10)).min_h_0().child(self.list_content(busy)))
            .child("File name")
            .child(Input::new(&self.name).id("picker-name").aria_label("File name").disabled(busy || self.checked.borrow().len() > 1))
            .child("File type")
            .child(Select::new(&self.filters).id("picker-filter").accessibility_label("File type").disabled(busy));
        if self.request.multiple {
            content = content.child(format!("{} files selected; use the checkboxes to select multiple files", self.checked.borrow().len()));
        }

        if self.replacement.is_some() {
            content = content.child(Checkbox::new("picker-replace").label("Replace the existing file").checked(self.replace_checked).disabled(busy).on_change(
                cx.listener(|view, checked, _, cx| {
                    view.replace_checked = *checked;
                    cx.notify();
                }),
            ));
        }
        content.children(
            self.error
                .iter()
                .enumerate()
                .map(|(index, error)| div().id(("picker-error", index)).role(gpui::Role::Alert).text_color(cx.theme().danger).child(error.clone())),
        )
    }
}

impl FileView {
    fn list_content(&self, busy: bool) -> AnyElement {
        if busy {
            div()
                .id("picker-status")
                .size_full()
                .role(gpui::Role::Status)
                .child(if self.activity == Activity::Reading { "Reading folder..." } else { "Checking selection..." })
                .into_any_element()
        } else {
            List::new(&self.list).into_any_element()
        }
    }
}
