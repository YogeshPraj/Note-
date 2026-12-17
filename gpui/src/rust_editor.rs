//! The branch's sole editor: an RSCode-derived model drawn directly by GPUI.
mod files;
mod input;
mod limits;
mod model;
mod view;

use gpui_kit::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, KeyBindingContextPredicate, KeyDownEvent, ParentElement as _, Pixels, Point,
    Render, Styled as _, Task, Window,
    component::{ActiveTheme as _, Disableable as _, button::Button, h_flex, v_flex},
    div, px,
};
use model::{Model, Movement};
use notepp_core::{commands as c, keymap::KeyMap, registry, settings::Settings};
use std::{
    io,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct Editor {
    model: Model,
    focus: FocusHandle,
    settings: Settings,
    layout: view::Layout,
    scroll: Point<Pixels>,
    first_line: usize,
    marked: Option<Range<usize>>,
    selecting: bool,
    busy: bool,
    status: String,
    path: Option<PathBuf>,
    encoding: notepp_core::doc::Enc,
    disk: Option<Vec<u8>>,
    task: Option<Task<()>>,
    next: Option<files::Next>,
    cancel: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Editor").field("path", &self.path).field("revision", &self.model.revision()).field("busy", &self.busy).finish_non_exhaustive()
    }
}

const COMMANDS: &[usize] = &[
    c::ID_NEW,
    c::ID_OPEN,
    c::ID_SAVE,
    c::ID_SAVEAS,
    c::ID_UNDO,
    c::ID_REDO,
    c::ID_SELALL,
    c::ID_COPY,
    c::ID_CUT,
    c::ID_PASTE,
    c::ID_READONLY,
    c::ID_EXIT,
    c::ID_CANCEL_FILE_WORK,
];

impl Editor {
    pub(crate) fn new(paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut editor = Self {
            model: Model::new(""),
            focus,
            settings,
            layout: view::Layout::default(),
            scroll: Point::default(),
            first_line: 0,
            marked: None,
            selecting: false,
            busy: false,
            status: "GPUI development branch: Rust editor, plain-text checkpoint.".into(),
            path: None,
            encoding: notepp_core::doc::Enc::Utf8,
            disk: None,
            task: None,
            next: None,
            cancel: None,
        };
        if let Err(error) = editor.bind(cx) {
            editor.error(error, cx);
        }
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            entity
                .update(cx, |editor, cx| {
                    editor.request_exit(window, cx);
                    false
                })
                .is_err()
        });
        match paths {
            [] => {}
            [path] => editor.read_file(path.clone(), window, cx),
            _ => editor.error(io::Error::other("Multiple documents are not connected in this development checkpoint."), cx),
        }
        editor
    }

    fn bind(&self, cx: &mut Context<Self>) -> io::Result<()> {
        let keys = KeyMap::build(&self.settings.shortcuts);
        let context = Rc::new(KeyBindingContextPredicate::parse("NoteppRustEditor").map_err(io::Error::other)?);
        let bindings = COMMANDS
            .iter()
            .filter_map(|id| keys.chord(*id).map(|chord| (*id, chord)))
            .map(|(id, chord)| {
                KeyBinding::load(&crate::commands::kit_chord(chord), Box::new(crate::commands::CoreCommand(id)), Some(context.clone()), false, None, cx)
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(io::Error::other)?;
        cx.bind_keys(bindings);
        Ok(())
    }

    fn error(&mut self, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.status = error.to_string();
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal_cursor();
        self.layout = view::Layout::default();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if id == c::ID_CANCEL_FILE_WORK {
            if let Some(cancel) = &self.cancel {
                cancel.store(true, Ordering::Relaxed);
                self.status = "Cancelling document transfer...".into();
                cx.notify();
            } else {
                self.error("Close the file picker or prompt to cancel it.", cx);
            }
            return;
        }
        if self.busy {
            self.error("A document operation is in progress.", cx);
            return;
        }
        self.finish_composition();
        let result = match id {
            c::ID_NEW => {
                self.request_new(window, cx);
                return;
            }
            c::ID_OPEN => {
                self.choose_open(window, cx);
                return;
            }
            c::ID_SAVE | c::ID_SAVEAS => {
                self.save_file(id == c::ID_SAVEAS, window, cx);
                return;
            }
            c::ID_EXIT => {
                self.request_exit(window, cx);
                return;
            }
            c::ID_UNDO => self.model.undo().map(|_| ()),
            c::ID_REDO => self.model.redo().map(|_| ()),
            c::ID_SELALL => self.model.select(0..self.model.len()),
            c::ID_COPY | c::ID_CUT => {
                let publication = if id == c::ID_CUT && self.model.is_read_only() {
                    Err(io::Error::other("The document is read-only."))
                } else {
                    crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &self.model.selected_text()))
                };
                publication.and_then(|()| if id == c::ID_CUT { self.checked_replace("") } else { Ok(()) })
            }
            c::ID_PASTE => {
                self.paste_text(window, cx);
                return;
            }
            c::ID_READONLY => {
                self.model.set_read_only(!self.model.is_read_only());
                Ok(())
            }
            _ => Err(io::Error::other("This command is not connected in the extracted editor checkpoint.")),
        };
        if let Err(error) = result {
            self.error(error, cx);
        }
        self.changed(window, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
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
            self.model.move_cursor(movement, modifiers.shift);
            Ok(())
        } else {
            match event.keystroke.key.as_str() {
                "backspace" => self.checked_delete(true),
                "delete" => self.checked_delete(false),
                "enter" => self.checked_replace("\n"),
                "tab" => self.checked_replace("\t"),
                _ => return,
            }
        };
        cx.stop_propagation();
        if let Err(error) = result {
            self.error(error, cx);
        }
        self.changed(window, cx);
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.path.as_ref().map_or_else(|| "Untitled".into(), |path| path.display().to_string());
        window.set_window_title(&format!("{}{} - Note++ extracted Rust editor", if self.model.is_dirty() { "* " } else { "" }, title));
        let toolbar = [c::ID_NEW, c::ID_OPEN, c::ID_SAVE, c::ID_SAVEAS, c::ID_UNDO, c::ID_REDO, c::ID_SELALL, c::ID_READONLY, c::ID_CANCEL_FILE_WORK]
            .into_iter()
            .filter_map(|id| {
                registry::spec(id).map(|spec| {
                    Button::new(("rust-editor-command", id))
                        .label(spec.menu.replace('&', ""))
                        .disabled(if id == c::ID_CANCEL_FILE_WORK {
                            self.cancel.is_none()
                        } else {
                            self.busy
                                || match id {
                                    c::ID_UNDO => self.model.is_read_only() || !self.model.can_undo(),
                                    c::ID_REDO => self.model.is_read_only() || !self.model.can_redo(),
                                    c::ID_SELALL => self.model.is_empty(),
                                    c::ID_SAVE | c::ID_SAVEAS => self.model.is_read_only(),
                                    _ => false,
                                }
                        })
                        .on_click(cx.listener(move |editor, _, window, cx| editor.command(id, window, cx)))
                })
            });
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(h_flex().gap_2().p_2().children(toolbar))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .key_context("NoteppRustEditor")
                    .track_focus(&self.focus)
                    .font_family(self.settings.font.clone())
                    .text_size(px(f32::from(notepp_core::num::to_u16(self.settings.font_size.clamp(1, 96)))))
                    .on_action(cx.listener(|editor, command: &crate::commands::CoreCommand, window, cx| editor.command(command.0, window, cx)))
                    .on_key_down(cx.listener(Self::key_down))
                    .child(Self::surface(cx)),
            )
            .child(div().p_2().text_sm().child(format!(
                "{} | {} lines | {}{}",
                self.status,
                self.model.lines().len(),
                self.encoding.label(),
                if self.model.is_read_only() { " | Read-only" } else { "" }
            )))
    }
}
