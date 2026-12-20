use super::{Ctl, Form, Kind, Status};
use crate::contract::error::{Result, UiError};
use gpui::component::input::{InputState, TextareaState};
use gpui::{App, Context, Entity, FocusHandle, SharedString, Window};
use std::collections::BTreeSet;

pub(super) struct Field {
    pub(super) ctl: Ctl,
    pub(super) id: SharedString,
    pub(super) name: String,
    pub(super) input: Option<Entity<InputState>>,
    pub(super) multiline: Option<Entity<TextareaState>>,
    pub(super) checked: bool,
    pub(super) group: usize,
    pub(super) enabled: bool,
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
    pub(super) selected: BTreeSet<usize>,
    pub(super) cursor: Option<usize>,
    pub(super) focus: FocusHandle,
}

impl Field {
    pub(super) fn new(ctl: Ctl, id: SharedString, name: String, checked: bool, group: usize, focus: FocusHandle) -> Self {
        Self {
            ctl,
            id,
            name,
            checked,
            group,
            enabled: true,
            input: None,
            multiline: None,
            columns: Vec::new(),
            rows: Vec::new(),
            selected: BTreeSet::new(),
            cursor: None,
            focus,
        }
    }

    pub(super) fn text(&self, cx: &App) -> String {
        if let Some(input) = &self.input {
            input.read(cx).value().to_string()
        } else if let Some(input) = &self.multiline {
            input.read(cx).value().to_string()
        } else {
            self.ctl.text.clone()
        }
    }
}

impl Form {
    /// Access the actual Kit text input for focus and integration.
    ///
    /// # Errors
    /// Returns invalid input for an unknown or non-single-line control.
    pub fn input(&self, id: usize) -> Result<Entity<InputState>> {
        self.field(id)?.input.clone().ok_or(UiError::InvalidInput("This field is not a single-line input"))
    }

    /// # Errors
    /// Returns invalid input for an unknown field.
    pub fn text(&self, id: usize, cx: &App) -> Result<String> {
        Ok(self.field(id)?.text(cx))
    }

    /// Programmatic initialization does not emit a form change callback.
    ///
    /// # Errors
    /// Returns invalid input for an unknown or nontext field.
    pub fn set_text(&mut self, id: usize, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let field = self.field_mut(id)?;
        if let Some(input) = &field.input {
            input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        } else if let Some(input) = &field.multiline {
            input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        } else if matches!(field.ctl.kind, Kind::Label | Kind::Group | Kind::Button | Kind::DefButton) {
            if field.name == field.ctl.text {
                field.name = text.into();
            }
            field.ctl.text = text.into();
        } else {
            return Err(UiError::InvalidInput("This field has no text value"));
        }
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Returns invalid input when the field is not a password.
    pub fn set_masked(&mut self, id: usize, masked: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if self.field(id)?.ctl.kind != Kind::Password {
            return Err(UiError::InvalidInput("This field is not a password"));
        }
        self.input(id)?.update(cx, |input, cx| input.set_masked(masked, window, cx));
        Ok(())
    }

    /// # Errors
    /// Returns invalid input when the control is not a toggle.
    pub fn checked(&self, id: usize) -> Result<bool> {
        let field = self.field(id)?;
        if !matches!(field.ctl.kind, Kind::Check | Kind::Radio(_)) {
            return Err(UiError::InvalidInput("This field is not a toggle"));
        }
        Ok(field.checked)
    }

    /// Radio groups remain mutually exclusive, including programmatic initialization.
    ///
    /// # Errors
    /// Returns invalid input when the control is not a toggle.
    pub fn set_checked(&mut self, id: usize, checked: bool, cx: &mut Context<Self>) -> Result<()> {
        self.checked(id)?;
        let field = self.field(id)?;
        let group = matches!(field.ctl.kind, Kind::Radio(_)).then_some(field.group);
        if checked && let Some(group) = group {
            for other in &mut self.controls {
                if matches!(other.ctl.kind, Kind::Radio(_)) && other.group == group {
                    other.checked = false;
                }
            }
        }
        self.field_mut(id)?.checked = checked;
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Returns invalid input for an unknown control.
    pub fn set_enabled(&mut self, id: usize, enabled: bool, cx: &mut Context<Self>) -> Result<()> {
        self.field_mut(id)?.enabled = enabled;
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Returns invalid input for an unknown control or a static label (whose name is its text).
    pub fn set_accessible_name(&mut self, id: usize, name: String, cx: &mut Context<Self>) -> Result<()> {
        let field = self.field_mut(id)?;
        if matches!(field.ctl.kind, Kind::Label | Kind::Group) {
            return Err(UiError::InvalidInput("Static labels use their visible text as their accessible name"));
        }
        field.name = name;
        cx.notify();
        Ok(())
    }

    pub(super) fn toggle(&mut self, id: usize, checked: bool, cx: &mut Context<Self>) {
        if self.status == Status::Editing && self.field(id).is_ok_and(|field| field.enabled) && self.set_checked(id, checked, cx).is_ok() {
            self.changed(id, cx);
        }
    }
}
