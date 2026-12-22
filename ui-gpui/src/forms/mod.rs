//! Declarative shared forms rendered with GPUI Kit controls.
//!
//! Shared rectangles are logical layout hints: their vertical order and widths
//! become wrapping rows, not device-pixel positioning. Standard actions remain
//! in a trailing footer, including when a legacy spec supplies button positions.
//! Mounting captures initial values; programmatic setters are silent, while user
//! edits report `Changed`. Only an accepted explicit apply reports `Applied`.
mod build;
mod fields;
mod lists;
mod render;
mod validate;

use crate::contract::error::{Result, UiError};
pub use crate::contract::form::{ButtonPositions, Ctl, Kind, Values, ctl};
use gpui::{App, AppContext, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Window};
use std::{collections::HashMap, fmt, rc::Rc};

/// A validation failure belongs to a field, or to the complete form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validation {
    pub field: Option<usize>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyDecision {
    Accept,
    Veto(Validation),
}

pub type OnChange = Rc<dyn Fn(usize, &Values)>;
pub type OnApply = Rc<dyn Fn(&Values) -> Result<ApplyDecision>>;
pub type Spec<'a> = crate::contract::form::Spec<'a, OnChange, OnApply>;

/// Events never imply that the owning window should be destroyed automatically.
#[derive(Debug)]
pub enum FormEvent {
    Changed(usize),
    Applied(Values),
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Editing,
    Applied,
    Cancelled,
}

/// Retain this render entity in the owner. Values are collected from live Kit state.
pub struct Form {
    title: String,
    ok: String,
    controls: Vec<fields::Field>,
    initial: Values,
    status: Status,
    error: Option<Validation>,
    on_change: Option<OnChange>,
    on_apply: Option<OnApply>,
    focus: FocusHandle,
    subscriptions: Vec<Subscription>,
}

impl fmt::Debug for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Form").field("title", &self.title).field("status", &self.status).field("error", &self.error).finish_non_exhaustive()
    }
}

impl EventEmitter<FormEvent> for Form {}

impl Form {
    /// Validate the shared logical layout and mount a form.
    /// `initial` supplies a complete snapshot; absent IDs use the shared `Values` defaults.
    ///
    /// # Errors
    /// Returns `UiError::InvalidInput` for invalid geometry, IDs or swatch references.
    pub fn mount(spec: Spec<'_>, initial: Option<&Values>, window: &mut Window, cx: &mut App) -> Result<Entity<Self>> {
        validate::spec(&spec)?;
        Ok(cx.new(|cx| Self::build(spec, initial, window, cx)))
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn validation(&self) -> Option<&Validation> {
        self.error.as_ref()
    }

    pub fn initial_values(&self) -> &Values {
        &self.initial
    }

    pub fn values(&self, cx: &App) -> Values {
        let (mut text, mut checked) = (HashMap::new(), HashMap::new());
        for field in &self.controls {
            match field.ctl.kind {
                Kind::Edit | Kind::Number(..) | Kind::Password | Kind::MultiEdit(_) => {
                    text.insert(field.ctl.id, field.text(cx));
                }
                Kind::Check | Kind::Radio(_) => {
                    checked.insert(field.ctl.id, field.checked);
                }
                _ => {}
            }
        }
        Values::from_fields(text, checked)
    }

    /// Apply is explicit: a veto or typed error remains inline and leaves values editable.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        if self.status != Status::Editing {
            return;
        }
        let values = self.values(cx);
        match self.on_apply.as_ref().map_or(Ok(ApplyDecision::Accept), |apply| apply(&values)) {
            Ok(ApplyDecision::Accept) => {
                self.error = None;
                self.status = Status::Applied;
                cx.emit(FormEvent::Applied(values));
            }
            Ok(ApplyDecision::Veto(error)) => self.error = Some(error),
            Err(error) => self.error = Some(Validation { field: None, message: error.to_string() }),
        }
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.status == Status::Editing {
            self.status = Status::Cancelled;
            self.error = None;
            cx.emit(FormEvent::Cancelled);
            cx.notify();
        }
    }

    pub fn apply_id(&self, cx: &Context<Self>) -> SharedString {
        format!("form-{}-apply", cx.entity_id()).into()
    }

    pub fn cancel_id(&self, cx: &Context<Self>) -> SharedString {
        format!("form-{}-cancel", cx.entity_id()).into()
    }

    /// # Errors
    /// Returns invalid input when the control does not exist.
    pub fn control_id(&self, id: usize) -> Result<SharedString> {
        Ok(self.field(id)?.id.clone())
    }

    fn field(&self, id: usize) -> Result<&fields::Field> {
        self.controls.iter().find(|field| field.ctl.id == id).ok_or(UiError::InvalidInput("Unknown form control"))
    }

    fn field_mut(&mut self, id: usize) -> Result<&mut fields::Field> {
        self.controls.iter_mut().find(|field| field.ctl.id == id).ok_or(UiError::InvalidInput("Unknown form control"))
    }

    fn changed(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.status != Status::Editing {
            return;
        }
        if self.error.as_ref().is_some_and(|error| error.field.is_none_or(|field| field == id)) {
            self.error = None;
        }
        if let Some(change) = &self.on_change {
            change(id, &self.values(cx));
        }
        cx.emit(FormEvent::Changed(id));
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if !self.ok.is_empty() {
            self.apply(cx);
        } else if let Some(field) = self.controls.iter().find(|field| field.ctl.kind == Kind::DefButton && field.enabled) {
            self.changed(field.ctl.id, cx);
        }
    }
}
