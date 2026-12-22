//! Authoritative Rust text model and its native GPUI editing surface.
mod actions;
mod bridge;
mod column;
mod column_insert;
mod commands;
mod complete;
mod decor;
mod decorate;
mod draw;
mod fold;
mod format;
mod gestures;
mod highlight;
mod input;
pub(crate) mod limits;
mod lines;
mod marks;
mod minimap;
pub(crate) mod model;
mod ops;
mod state;
mod styles;
mod syntax;
#[cfg(test)]
mod tests;

pub(crate) use column_insert::ColumnFill;
pub(crate) use commands::{command_ids, handles, is_language};
pub(crate) use gestures::CONTEXT as KEY_CONTEXT;
use gpui_kit::component::ActiveTheme as _;
pub(crate) use limits::check_document;

use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use model::Model;
use notepp_core::{commands as c, settings::Settings};
use std::io;

#[derive(Clone, Debug)]
pub(crate) enum EditorEvent {
    Changed {
        content: bool,
    },
    Command(usize),
    Error(String),
    /// Right-click at a window position in whole pixels; the application shows its editor context menu.
    Context {
        x: i32,
        y: i32,
    },
}

pub(crate) struct Editor {
    pub(crate) model: Model,
    bridge: bridge::Bridge,
    marks: decorate::Marks,
    focus: FocusHandle,
    settings: Settings,
    busy: bool,
    last_revision: u64,
    preview: Option<gpui_kit::Entity<crate::preview::Preview>>,
    preview_max: bool,
    /// Settings changed since the surface last took them.
    surface_stale: bool,
    state: state::State,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Editor").field("revision", &self.model.revision()).field("busy", &self.busy).finish_non_exhaustive()
    }
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub(crate) fn new(text: &str, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        gestures::bind_once(cx);
        let bridge = bridge::Bridge::new(text, settings, window, cx);
        let focus = gpui_kit::Focusable::focus_handle(bridge.state.read(cx), cx);
        let marks = decorate::Marks::new(&bridge.state, cx);
        Self {
            model: Model::new(text),
            bridge,
            marks,
            focus,
            settings: settings.clone(),
            busy: false,
            last_revision: 0,
            preview: None,
            preview_max: false,
            surface_stale: false,
            state: state::State::default(),
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    pub(crate) fn configure(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.settings = settings.clone();
        // The surface takes them at the next render, where a window is at hand.
        self.surface_stale = true;
        cx.notify();
    }

    pub(crate) fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    /// Notepad++ keeps the found text highlighted while the Find panel (`focus`) has the keyboard.
    pub(crate) fn set_search_focus(&mut self, focus: Option<gpui_kit::FocusHandle>, cx: &mut Context<Self>) {
        self.bridge.state.update(cx, |state, cx| state.set_selection_focus(focus, cx));
        cx.notify();
    }

    /// Whether the editor draws its selection now: it has focus, or the Find bar it shows does.
    #[cfg(test)]
    pub(crate) fn selection_shown(&self, window: &gpui_kit::Window, cx: &gpui_kit::App) -> bool {
        self.bridge.state.read(cx).has_selection_focus(window, cx)
    }

    /// A click in the editor after one in the preview: the browser still holds the keyboard until it is handed back.
    pub(crate) fn take_keyboard_from_preview(&self, cx: &mut Context<Self>) {
        let released = self.preview.as_ref().map_or(Ok(()), |preview| preview.read(cx).release_focus());
        if let Err(error) = released {
            Self::error(error, cx);
        }
    }

    /// The preview beside the editor; `maximized` gives it the whole area and hides the editor.
    pub(crate) fn set_preview(&mut self, preview: Option<gpui_kit::Entity<crate::preview::Preview>>, maximized: bool, cx: &mut Context<Self>) {
        if self.preview != preview || self.preview_max != maximized {
            self.preview = preview;
            self.preview_max = maximized;
            cx.notify();
        }
    }

    pub(crate) fn preview_scroll(&mut self, line: usize, cx: &mut Context<Self>) -> io::Result<()> {
        if line >= self.model.lines().len() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Preview scroll line exceeds the document."));
        }
        self.scroll_to_line(line, cx);
        Ok(())
    }

    pub(crate) fn preview_node(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        let offset = self.model.offset_at(model::Position::new(line, 0))?;
        self.model.select(offset..offset)?;
        self.changed(window, cx);
        Ok(())
    }

    pub(crate) fn replace_preview(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        if self.busy || self.model.is_read_only() {
            return Err(io::Error::other("The preview document is busy or read-only."));
        }
        limits::check_document(text)?;
        self.model.replace_exact(0..self.model.len(), text)?;
        self.changed(window, cx);
        Ok(())
    }

    fn error(error: impl std::fmt::Display, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Error(error.to_string()));
        cx.notify();
    }

    pub(crate) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.push(window, cx);
        let revision = self.model.revision();
        cx.emit(EditorEvent::Changed { content: revision != self.last_revision });
        self.last_revision = revision;
        cx.notify();
    }

    pub(crate) fn command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            Self::error("A document operation is in progress.", cx);
            return;
        }
        self.pull_selection(cx);
        match self.edit_command(id, window, cx) {
            Some(Ok(())) => self.changed(window, cx),
            Some(Err(error)) => Self::error(error, cx),
            None => cx.emit(EditorEvent::Command(id)),
        }
    }

    fn edit_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<io::Result<()>> {
        Some(match id {
            c::ID_UNDO => self.model.undo().map(|_| ()),
            c::ID_REDO => self.model.redo().map(|_| ()),
            c::ID_SELALL => self.model.select(0..self.model.len()),
            c::ID_COPY | c::ID_CUT => self.copy(id == c::ID_CUT, window),
            c::ID_PASTE => self.paste_text(cx),
            c::ID_READONLY => {
                self.model.set_read_only(!self.model.is_read_only());
                Ok(())
            }
            _ => return self.dispatch(id, window, cx),
        })
    }

    fn copy(&mut self, cut: bool, window: &Window) -> io::Result<()> {
        if cut && self.model.is_read_only() {
            return Err(io::Error::other("The document is read-only."));
        }
        crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &self.model.selected_text()))?;
        if cut {
            self.checked_replace("")?;
        }
        Ok(())
    }

    /// Keys the surface leaves alone: the completion list's and Insert (overtype).
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || self.busy {
            return;
        }
        if self.popup_key(&event.keystroke.key, window, cx) {
            cx.stop_propagation();
        } else if event.keystroke.key == "insert" && !modifiers.shift {
            cx.stop_propagation();
            self.model.set_overtype(!self.model.is_overtype());
            self.changed(window, cx);
        }
    }

    /// Right-click: the application shows its editor menu at the window position.
    fn context_menu(event: &gpui_kit::MouseDownEvent, cx: &mut Context<Self>) {
        if event.button == gpui_kit::MouseButton::Right {
            cx.emit(EditorEvent::Context {
                x: crate::platform::pixel_integer(event.position.x.into()),
                y: crate::platform::pixel_integer(event.position.y.into()),
            });
        }
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The application changes the model directly too (a file read, a replace in all documents): the surface follows.
        self.push(window, cx);
        self.decorate(cx);
        if std::mem::take(&mut self.surface_stale) {
            self.configure_surface(window, cx);
        }
        let text_size = px(f32::from(notepp_core::num::to_u16(self.settings.font_size.clamp(1, 96))) * 96.0 / 72.0
            + f32::from(i16::try_from(self.state.zoom).unwrap_or_default()));
        let editor = div()
            .size_full()
            .min_h_0()
            .key_context("NoteppEditor")
            .font_family(self.settings.font.clone())
            .when_some(cx.theme().highlight_theme.style.editor_background, gpui_kit::Styled::bg)
            .when_some(cx.theme().highlight_theme.style.editor_foreground, gpui_kit::Styled::text_color)
            .text_size(text_size)
            .on_action(cx.listener(|editor, command: &crate::commands::CoreCommand, window, cx| editor.command(command.0, window, cx)))
            .on_action(cx.listener(|editor, scroll: &gestures::ScrollLine, _, cx| editor.scroll_line(scroll.0, cx)))
            // One undo history, the model's (every keystroke reaches it): the surface's own Undo and Redo keys run it.
            .capture_action(cx.listener(|editor, _: &gpui_kit::component::input::Undo, window, cx| {
                cx.stop_propagation();
                editor.command(c::ID_UNDO, window, cx);
            }))
            .capture_action(cx.listener(|editor, _: &gpui_kit::component::input::Redo, window, cx| {
                cx.stop_propagation();
                editor.command(c::ID_REDO, window, cx);
            }))
            // Before the surface sees the click: a browser that took the keyboard (the preview) must hand it back.
            .capture_any_mouse_down(cx.listener(|editor, event, _, cx| {
                editor.take_keyboard_from_preview(cx);
                editor.ctrl_click_starts(event, cx);
                Self::context_menu(event, cx);
            }))
            .capture_any_mouse_up(cx.listener(|editor, _, _, cx| editor.ctrl_click_ends(cx)))
            .capture_key_down(cx.listener(Self::key_down))
            .relative()
            // Kit's editor sets its own code font and size, so Note++'s font, size and zoom go on it, not only on this box.
            .child(
                gpui_kit::component::input::Editor::new(&self.bridge.state)
                    .h_full()
                    .bordered(false)
                    .font_family(self.settings.font.clone())
                    .text_size(text_size),
            )
            .child({
                let entity = cx.entity();
                gpui_kit::canvas(|_, _, _| (), move |bounds, (), window, cx| entity.update(cx, |_, cx| Self::listen_for_zoom(bounds, window, cx)))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
            })
            .children(self.edge_guide(window, cx))
            .children(self.completion_overlay(cx));
        div().size_full().flex().flex_col().child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .children((!(self.preview_max && self.preview.is_some())).then(|| div().flex_1().min_w_0().child(editor)))
                .children(self.minimap(cx).filter(|_| !(self.preview_max && self.preview.is_some())))
                .children(self.preview.iter().map(|preview| div().flex_1().min_w_0().child(preview.clone()))),
        )
    }
}
