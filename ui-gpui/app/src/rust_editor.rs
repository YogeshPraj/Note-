//! Authoritative Rust text model and its native GPUI editing surface.
mod actions;
mod column;
mod column_insert;
mod commands;
mod complete;
mod decor;
mod draw;
mod fold;
mod format;
mod input;
pub(crate) mod limits;
mod lines;
mod marks;
mod minimap;
pub(crate) mod model;
mod ops;
mod palette;
mod state;
mod styles;
mod syntax;
#[cfg(test)]
mod tests;
mod view;
mod visual;
mod wrap;

pub(crate) use column_insert::ColumnFill;
pub(crate) use commands::{command_ids, handles, is_language};
pub(crate) use limits::check_document;
pub(crate) use palette::Palette;

use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, Point, Render, Styled as _, Window,
    div, px,
};
use model::{Model, Movement};
use notepp_core::{commands as c, settings::Settings};
use std::{io, ops::Range};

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
    focus: FocusHandle,
    settings: Settings,
    layout: view::Layout,
    scroll: Point<Pixels>,
    first_line: usize,
    marked: Option<Range<usize>>,
    selecting: bool,
    busy: bool,
    last_revision: u64,
    search: Option<gpui_kit::Entity<crate::application::search::SearchView>>,
    preview: Option<gpui_kit::Entity<crate::preview::Preview>>,
    preview_max: bool,
    state: state::State,
    palette: palette::Palette,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Editor").field("revision", &self.model.revision()).field("busy", &self.busy).finish_non_exhaustive()
    }
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub(crate) fn new(text: &str, settings: &Settings, cx: &mut Context<Self>) -> Self {
        Self {
            model: Model::new(text),
            focus: cx.focus_handle(),
            settings: settings.clone(),
            layout: view::Layout::default(),
            scroll: Point::default(),
            first_line: 0,
            marked: None,
            selecting: false,
            busy: false,
            last_revision: 0,
            search: None,
            preview: None,
            preview_max: false,
            state: state::State::default(),
            palette: palette::Palette::default(),
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    pub(crate) fn configure(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.settings = settings.clone();
        self.layout = view::Layout::default();
        cx.notify();
    }

    pub(crate) fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    pub(crate) fn show_search(&mut self, search: Option<gpui_kit::Entity<crate::application::search::SearchView>>, cx: &mut Context<Self>) {
        self.search = search;
        cx.notify();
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
        self.first_line = line;
        cx.notify();
        Ok(())
    }

    pub(crate) fn preview_node(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        let offset = self.model.offset_at(model::Position::new(line, 0))?;
        self.finish_composition();
        self.model.select(offset..offset)?;
        self.changed(window, cx);
        Ok(())
    }

    pub(crate) fn replace_preview(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        if self.busy || self.model.is_read_only() {
            return Err(io::Error::other("The preview document is busy or read-only."));
        }
        limits::check_document(text)?;
        self.finish_composition();
        self.model.replace_exact(0..self.model.len(), text)?;
        self.changed(window, cx);
        Ok(())
    }

    fn error(error: impl std::fmt::Display, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Error(error.to_string()));
        cx.notify();
    }

    pub(crate) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_folds();
        self.reveal_line(self.model.caret_position().line);
        self.reveal_cursor();
        self.layout = view::Layout::default();
        window.notify_text_input_changed(&self.focus);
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
        self.finish_composition();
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
            c::ID_PASTE => {
                self.paste_text(window, cx);
                return Some(Ok(()));
            }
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

    /// Tab indents a multi-line selection and otherwise inserts a tab or spaces to the next tab stop; Shift+Tab dedents.
    fn tab(&mut self, shift: bool) -> io::Result<()> {
        let (first, last) = self.model.selected_lines();
        if shift || (first != last && !self.model.selection().is_empty()) {
            return match self.indent(!shift) {
                Err(error) if error.to_string() == "Nothing to change." => Ok(()),
                other => other,
            };
        }
        if !self.settings.use_spaces {
            return self.checked_replace("\t");
        }
        let width = self.tab_width();
        let column = self.model.caret_position().column;
        self.checked_replace(&" ".repeat(width - column % width))
    }

    /// Arrow/Home/End motion; Up and Down follow visual rows when soft wrap is on.
    fn move_caret(&mut self, movement: Movement, extend: bool, cx: &mut Context<Self>) {
        let vertical = matches!(movement, Movement::Up | Movement::Down);
        let wrapped = if vertical && self.state.flow.wrap && !self.model.has_extras() {
            self.visual_vertical(matches!(movement, Movement::Up), extend)
        } else {
            Ok(false)
        };
        match wrapped {
            Ok(true) => {}
            Ok(false) => self.model.move_all(movement, extend),
            Err(error) => Self::error(error, cx),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
            && self.marked.is_none()
            && !self.busy
            && self.popup_key(&event.keystroke.key, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        if modifiers.alt && modifiers.shift && !modifiers.control && !self.busy && self.marked.is_none() {
            let up = event.keystroke.key == "up";
            if (up || event.keystroke.key == "down") && self.model.add_caret_vertical(up) {
                cx.stop_propagation();
                self.changed(window, cx);
            }
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform || self.marked.is_some() || self.busy {
            return;
        }
        let movement = match event.keystroke.key.as_str() {
            "left" => Some(Movement::Left),
            "right" => Some(Movement::Right),
            "up" => Some(Movement::Up),
            "down" => Some(Movement::Down),
            "home" => Some(Movement::Home),
            "end" => Some(Movement::End),
            _ => None,
        };
        let result = if let Some(movement) = movement {
            self.move_caret(movement, modifiers.shift, cx);
            Ok(())
        } else {
            match event.keystroke.key.as_str() {
                "backspace" => self.checked_delete(true),
                "delete" => self.checked_delete(false),
                "enter" => self.checked_replace(self.model.eol().to_owned().as_str()),
                "tab" => self.tab(modifiers.shift),
                "insert" => {
                    self.model.set_overtype(!self.model.is_overtype());
                    Ok(())
                }
                "escape" if self.model.has_extras() => {
                    self.model.clear_extras();
                    Ok(())
                }
                _ => return,
            }
        };
        cx.stop_propagation();
        if let Err(error) = result {
            Self::error(error, cx);
        }
        self.changed(window, cx);
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = div()
            .size_full()
            .min_h_0()
            .key_context("NoteppEditor")
            .track_focus(&self.focus)
            .font_family(self.settings.font.clone())
            .text_size(px(f32::from(notepp_core::num::to_u16(self.settings.font_size.clamp(1, 96))) * 96.0 / 72.0
                + f32::from(i16::try_from(self.state.zoom).unwrap_or_default())))
            .on_action(cx.listener(|editor, command: &crate::commands::CoreCommand, window, cx| editor.command(command.0, window, cx)))
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .child(Self::surface(cx))
            .children(self.completion_overlay(cx));
        div().size_full().flex().flex_col().children(self.search.iter().cloned()).child(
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
