use super::{Application, popups};
use crate::rust_editor::{ColumnFill, Editor, EditorEvent};
use gpui_kit::{Context, Entity, Window};
use notepp_core::{
    commands as c,
    edit::{ColumnNumbers, NumFormat},
};
use notepp_ui_gpui::contract::chrome::Segment;
use notepp_ui_gpui::contract::error::{Result, UiError};
use notepp_ui_gpui::forms::{ApplyDecision, Form, FormEvent, Kind, Spec, Validation, Values, ctl};
use std::{ops::Range, rc::Rc};

const TEXT_MODE: usize = 1;
const NUMBER_MODE: usize = 2;
const TEXT: usize = 3;
const INITIAL: usize = 4;
const STEP: usize = 5;
const REPEAT: usize = 6;
const DECIMAL: usize = 7;
const HEX: usize = 8;
const OCTAL: usize = 9;
const BINARY: usize = 10;
const ZEROS: usize = 11;
const NUMBER_FIELDS: [usize; 11] = [INITIAL, STEP, REPEAT, DECIMAL, HEX, OCTAL, BINARY, ZEROS, 20, 21, 22];

struct ColumnTarget {
    id: u64,
    editor: Entity<Editor>,
    revision: u64,
    selection: Range<usize>,
    position: (usize, usize, usize),
}

impl Application {
    pub(super) fn bind_editor_events(&mut self, editor: &gpui_kit::Entity<crate::rust_editor::Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let source = editor.entity_id();
        let subscription = cx.subscribe_in(editor, window, move |app, editor, event, window, cx| match event {
            EditorEvent::Changed { content } => {
                app.share_zoom(editor.read(cx).zoom(), cx);
                app.recovery.changed |= content;
                app.preview.changed |= content;
                app.sync(cx);
            }
            EditorEvent::Command(command) => {
                if app.activate_editor_source(source, cx) {
                    app.command(*command, window, cx);
                }
            }
            EditorEvent::Error(error) => app.report(error, cx),
            event @ EditorEvent::Context { .. } => {
                if app.activate_editor_source(source, cx) {
                    app.editor_context(event, window, cx);
                }
            }
        });
        self.editor_subscriptions.insert(source, subscription);
    }

    /// One document's zoom changed: every document follows, as in Notepad++, and it is kept with the settings.
    fn share_zoom(&mut self, zoom: i32, cx: &mut Context<Self>) {
        if zoom == self.settings.zoom {
            return;
        }
        self.settings.zoom = zoom;
        self.recovery.changed = true;
        for page in &self.pages {
            if let super::Page::Document(doc) = page {
                doc.editor.update(cx, |editor, cx| editor.set_zoom(zoom, cx));
            }
        }
    }

    fn activate_editor_source(&mut self, source: gpui_kit::EntityId, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.pages.iter().position(|page| matches!(page, super::Page::Document(doc) if doc.editor.entity_id() == source)) else {
            self.report("The editor document is no longer open.", cx);
            return false;
        };
        self.active = index;
        self.last_document = self.document().map(|doc| doc.id);
        true
    }

    pub(super) fn editor_context(&mut self, event: &EditorEvent, window: &mut Window, cx: &mut Context<Self>) {
        let EditorEvent::Context { x, y, .. } = event else { return };
        let json = self.document().is_some_and(|doc| doc.editor.read(cx).language_label().eq_ignore_ascii_case("json"));
        let menu = self.context_menu_spec(json);
        self.popup(&menu, *x, *y, window, cx);
    }

    pub(super) fn editor_checked(&self, id: usize, cx: &Context<Self>) -> Option<bool> {
        self.document().and_then(|doc| doc.editor.read(cx).command_checked(id))
    }

    pub(super) fn editor_enabled(&self, id: usize, cx: &Context<Self>) -> Option<bool> {
        if id == c::ID_COLUMN_EDITOR {
            return Some(self.document().is_some_and(|doc| !doc.editor.read(cx).model.is_read_only()));
        }
        crate::rust_editor::handles(id).then(|| self.document().is_some_and(|doc| doc.editor.read(cx).command_enabled(id)))
    }

    pub(super) fn editor_segments(&self, cx: &Context<Self>) -> Vec<Segment> {
        self.document().map_or_else(Vec::new, |doc| {
            let editor = doc.editor.read(cx);
            let (_, _, selected) = editor.status_position();
            let mut segments = vec![
                Segment::text(format!("{} bytes", editor.model.len())),
                Segment::button(editor.language_label(), popups::LANGUAGE),
                Segment::text(if editor.overtype() { "OVR" } else { "INS" }),
                Segment::button(format!("{}%", editor.zoom_percent()), popups::ZOOM),
            ];
            if selected > 0 {
                segments.insert(0, Segment::text(format!("{selected} selected")));
            }
            segments
        })
    }

    pub(super) fn column_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("Column Editor needs a writable document.", cx);
            return;
        };
        let editor = doc.editor.read(cx);
        let target = ColumnTarget {
            id: doc.id,
            editor: doc.editor.clone(),
            revision: editor.model.revision(),
            selection: editor.model.selection(),
            position: editor.status_position(),
        };
        let host = self.open_form(
            column_spec(),
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    if let Err(error) = app.apply_column(&target, values, window, cx) {
                        app.report(error, cx);
                    }
                    host.close(app, window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(TEXT_MODE | NUMBER_MODE) => {
                    let numbers = host.form.read(cx).values(cx).checked(NUMBER_MODE);
                    if let Err(error) = column_fields(&host.form, numbers, cx) {
                        app.report(error, cx);
                    }
                }
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
        if let Some(host) = host
            && let Err(error) = column_fields(&host.form, false, cx)
        {
            host.close(self, window, cx);
            self.report(error, cx);
        }
    }

    fn apply_column(&mut self, target: &ColumnTarget, values: &Values, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if !self
            .pages
            .iter()
            .any(|page| matches!(page, super::Page::Document(doc) if doc.id == target.id && doc.editor.entity_id() == target.editor.entity_id()))
        {
            return Err(UiError::InvalidInput("The Column Editor document is no longer open"));
        }
        let editor = target.editor.read(cx);
        if editor.model.revision() != target.revision || editor.model.selection() != target.selection || editor.status_position() != target.position {
            return Err(UiError::InvalidInput("The document or selection changed; reopen Column Editor"));
        }
        let fill = column_fill(values).map_err(|error| UiError::Backend { operation: "Reading Column Editor values", detail: error.message })?;
        target
            .editor
            .update(cx, |editor, cx| editor.column_insert(&fill, window, cx))
            .map_err(|error| UiError::Backend { operation: "Inserting columns", detail: error.to_string() })
    }
}

fn column_spec() -> Spec<'static> {
    Spec {
        title: "Column Editor",
        size: (440, 320),
        ctls: vec![
            ctl(TEXT_MODE, Kind::Radio(true), "Text to insert", 16, 16, 180, 24),
            ctl(TEXT, Kind::Edit, "", 16, 44, 400, 28),
            ctl(NUMBER_MODE, Kind::Radio(false), "Numbers to insert", 16, 84, 180, 24),
            ctl(20, Kind::Label, "Initial number", 16, 116, 120, 24),
            ctl(INITIAL, Kind::Number(None, None), "1", 144, 116, 120, 28),
            ctl(21, Kind::Label, "Increment", 16, 152, 120, 24),
            ctl(STEP, Kind::Number(None, None), "1", 144, 152, 120, 28),
            ctl(22, Kind::Label, "Repeat each number", 16, 188, 120, 24),
            ctl(REPEAT, Kind::Number(Some(0), None), "1", 144, 188, 120, 28),
            ctl(DECIMAL, Kind::Radio(true), "Decimal", 16, 228, 90, 24),
            ctl(HEX, Kind::Radio(false), "Hex", 112, 228, 70, 24),
            ctl(OCTAL, Kind::Radio(false), "Octal", 188, 228, 70, 24),
            ctl(BINARY, Kind::Radio(false), "Binary", 264, 228, 90, 24),
            ctl(ZEROS, Kind::Check, "Leading zeros", 16, 264, 180, 24),
        ],
        ok: "Insert",
        buttons: None,
        on_change: None,
        on_apply: Some(Rc::new(|values| {
            Ok(match column_fill(values) {
                Ok(_) => ApplyDecision::Accept,
                Err(error) => ApplyDecision::Veto(error),
            })
        })),
    }
}

fn column_fields(form: &Entity<Form>, numbers: bool, cx: &mut Context<Application>) -> Result<()> {
    form.update(cx, |form, cx| {
        form.set_enabled(TEXT, !numbers, cx)?;
        for id in NUMBER_FIELDS {
            form.set_enabled(id, numbers, cx)?;
        }
        Ok(())
    })
}

fn column_fill(values: &Values) -> std::result::Result<ColumnFill, Validation> {
    if !values.checked(NUMBER_MODE) {
        let text = values.text(TEXT);
        if text.contains(['\r', '\n']) {
            return Err(column_error(TEXT, "Column text cannot contain line breaks."));
        }
        return Ok(ColumnFill::Text(text.to_owned()));
    }
    let initial = values.text(INITIAL).trim().parse::<i64>().map_err(|_| column_error(INITIAL, "Enter a signed 64-bit initial number."))?;
    let step = values.text(STEP).trim().parse::<i64>().map_err(|_| column_error(STEP, "Enter a signed 64-bit increment."))?;
    let repeat = values.text(REPEAT).trim().parse::<usize>().map_err(|_| column_error(REPEAT, "Repeat must be a non-negative whole number."))?;
    let format = if values.checked(HEX) {
        NumFormat::Hex
    } else if values.checked(OCTAL) {
        NumFormat::Oct
    } else if values.checked(BINARY) {
        NumFormat::Bin
    } else {
        NumFormat::Dec
    };
    Ok(ColumnFill::Numbers(ColumnNumbers { initial, step, repeat, format, leading_zeros: values.checked(ZEROS) }))
}

fn column_error(field: usize, message: &str) -> Validation {
    Validation { field: Some(field), message: message.into() }
}

#[cfg(test)]
mod column_tests {
    use super::*;
    use std::collections::HashMap;

    fn values(text: &[(usize, &str)], checked: &[usize]) -> Values {
        Values::from_fields(
            text.iter().map(|(id, value)| (*id, (*value).to_owned())).collect(),
            checked.iter().map(|id| (*id, true)).collect::<HashMap<_, _>>(),
        )
    }

    #[test]
    fn numbers_apply_repeat_base_and_padding() {
        let input = values(&[(INITIAL, "14"), (STEP, "2"), (REPEAT, "2")], &[NUMBER_MODE, HEX, ZEROS]);
        let ColumnFill::Numbers(numbers) = column_fill(&input).expect("valid numbers") else { panic!("number mode") };
        assert_eq!(notepp_core::edit::number_sequence(&numbers, 3), ["0E", "0E", "10"]);
    }

    #[test]
    fn text_mode_does_not_validate_disabled_number_fields() {
        let input = values(&[(TEXT, "  x"), (INITIAL, "invalid")], &[]);
        assert!(matches!(column_fill(&input), Ok(ColumnFill::Text(text)) if text == "  x"));
    }

    #[test]
    fn invalid_fields_are_rejected_before_apply() {
        let input = values(&[(INITIAL, "bad"), (STEP, "1"), (REPEAT, "1")], &[NUMBER_MODE]);
        assert_eq!(column_fill(&input).expect_err("invalid number").field, Some(INITIAL));
        let input = values(&[(INITIAL, "1"), (STEP, "1"), (REPEAT, "-1")], &[NUMBER_MODE]);
        assert_eq!(column_fill(&input).expect_err("negative repeat").field, Some(REPEAT));
        let input = values(&[(TEXT, "a\nb")], &[]);
        assert_eq!(column_fill(&input).expect_err("multiline text").field, Some(TEXT));
    }
}
