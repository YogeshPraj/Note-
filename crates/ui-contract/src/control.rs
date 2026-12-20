//! Capability ports. Context is explicit so retained widgets and context-driven renderers can both implement them.
use crate::error::Result;
use std::rc::Rc;

pub type Callback<T> = Rc<dyn Fn(T)>;

pub trait Control<Context = ()> {
    fn attached(&self, context: &mut Context) -> bool;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_enabled(&self, context: &mut Context, enabled: bool) -> Result<()>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_visible(&self, context: &mut Context, visible: bool) -> Result<()>;
    /// # Errors
    /// Returns detached-owner, unsupported-focus or backend failures.
    fn focus(&self, context: &mut Context) -> Result<()>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_accessible_name(&self, context: &mut Context, name: &str) -> Result<()>;
}

pub trait TextValue<Context = ()>: Control<Context> {
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn read_text(&self, context: &mut Context) -> Result<String>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn write_text(&self, context: &mut Context, value: &str) -> Result<()>;
}

pub trait Action<Context = ()>: Control<Context> {
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn on_activate(&self, context: &mut Context, callback: Callback<()>) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    Changed(String),
    Submitted(String),
}

pub trait Input<Context = ()>: TextValue<Context> {
    /// Submission requires an input configured to submit on Enter.
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn on_input(&self, context: &mut Context, callback: Callback<InputEvent>) -> Result<()>;
}

pub trait Toggle<Context = ()>: Control<Context> {
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn checked(&self, context: &mut Context) -> Result<bool>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_checked(&self, context: &mut Context, checked: bool) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListEvent {
    Selected(Option<usize>),
    Activated(usize),
}

pub trait List<Context = ()>: Control<Context> {
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_rows(&self, context: &mut Context, rows: Rc<Vec<String>>) -> Result<()>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn selection(&self, context: &mut Context) -> Result<Option<usize>>;
    /// Native event failures are delivered to the callback, not discarded.
    /// # Errors
    /// Returns detached-owner or backend failures while subscribing.
    fn on_list_event(&self, context: &mut Context, callback: Callback<Result<ListEvent>>) -> Result<()>;
}
