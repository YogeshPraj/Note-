//! Immediate, typed settings pages with Kit-owned custom view extensions.
//!
//! Number drafts use the shared parser (including clamping), then normalize on
//! Enter/blur. Invalid drafts stay visible with an inline error and never replace
//! the last accepted typed value. Rebuilding pages invalidates old custom reports.
mod build;
mod change;
mod model;
mod render;

pub use crate::contract::settings::{Value, page_index, parse_number};
pub use model::{Builder, Custom, Report};
pub type Control = crate::contract::settings::Control<Custom>;
pub type Row = crate::contract::settings::Row<Custom>;
pub type Page = crate::contract::settings::Page<Custom>;

use crate::contract::error::{Result, UiError};
use gpui::component::setting::{SelectIndex, SettingsState};
use gpui::{App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Window};
use std::{collections::HashMap, fmt, rc::Rc};

/// Called once per valid user change. Returning an error keeps the previous accepted value.
pub type OnChange = Rc<dyn Fn(&str, Value) -> Result<()>>;

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    Changed { key: &'static str, value: Value },
    PageSelected(&'static str),
}

/// Retain this render entity in the owner. Every page keeps its live controls across navigation.
pub struct Settings {
    pages: Vec<Page>,
    rows: HashMap<&'static str, model::LiveRow>,
    current: usize,
    errors: HashMap<&'static str, UiError>,
    on_change: OnChange,
    kit: Entity<SettingsState>,
    _kit_subscription: Subscription,
    subscriptions: Vec<Subscription>,
    generation: Rc<()>,
}

impl fmt::Debug for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settings").field("pages", &self.pages).field("current", &self.current).field("errors", &self.errors).finish_non_exhaustive()
    }
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    /// # Errors
    /// Rejects duplicate page/row IDs, impossible nesting, ranges, selections and custom sizes.
    pub fn mount(pages: Vec<Page>, start: &str, on_change: OnChange, window: &mut Window, cx: &mut App) -> Result<Entity<Self>> {
        build::validate(&pages)?;
        Ok(cx.new(|cx| Self::build(pages, start, on_change, window, cx)))
    }

    pub fn current_page(&self) -> Option<&Page> {
        self.pages.get(self.current)
    }

    /// # Errors
    /// Rejects nonexistent page IDs instead of silently navigating elsewhere.
    pub fn select_page(&mut self, id: &str, cx: &mut Context<Self>) -> Result<()> {
        let index = self.pages.iter().position(|page| page.id == id).ok_or(UiError::InvalidInput("Unknown settings page"))?;
        self.current = index;
        self.kit.update(cx, |kit, cx| kit.set_selected_index(SelectIndex { page_ix: index, group_ix: None }, cx));
        cx.emit(SettingsEvent::PageSelected(self.pages[index].id));
        cx.notify();
        Ok(())
    }

    /// Rebuild from application state, retaining the current page by ID where possible.
    ///
    /// # Errors
    /// Returns the same validation errors as `mount`; an invalid replacement leaves the old pages intact.
    pub fn replace_pages(&mut self, pages: Vec<Page>, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        build::validate(&pages)?;
        let selected = self.current_page().map_or("", |page| page.id);
        self.current = page_index(&pages, selected);
        self.kit.update(cx, |kit, cx| kit.set_selected_index(SelectIndex { page_ix: self.current, group_ix: None }, cx));
        self.pages = pages;
        self.rows.clear();
        self.errors.clear();
        self.subscriptions.clear();
        self.generation = Rc::new(());
        self.mount_rows(window, cx);
        cx.notify();
        Ok(())
    }

    pub fn value(&self, key: &str) -> Option<&Value> {
        self.rows.get(key).and_then(|row| row.value.as_ref())
    }

    pub fn validation(&self, key: &str) -> Option<&UiError> {
        self.errors.get(key)
    }

    /// # Errors
    /// Rejects unknown keys and controls without a Kit input.
    pub fn input(&self, key: &str) -> Result<Entity<gpui::component::input::InputState>> {
        self.rows.get(key).and_then(|row| row.input.clone()).ok_or(UiError::InvalidInput("This setting has no text input"))
    }

    /// # Errors
    /// Rejects unknown keys.
    pub fn control_id(&self, key: &str) -> Result<SharedString> {
        self.rows.get(key).map(|row| row.id.clone()).ok_or(UiError::InvalidInput("Unknown settings key"))
    }

    /// # Errors
    /// Rejects unknown page IDs or an active search, which changes Kit's sidebar positions.
    pub fn page_control_id(&self, id: &str, cx: &Context<Self>) -> Result<SharedString> {
        let index = self.pages.iter().position(|page| page.id == id).ok_or(UiError::InvalidInput("Unknown settings page"))?;
        if !self.kit.read(cx).query(cx).is_empty() {
            return Err(UiError::InvalidInput("Clear settings search before resolving a page control"));
        }
        Ok(format!("0-{index}").into())
    }
}

impl Focusable for Settings {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.kit.focus_handle(cx)
    }
}
