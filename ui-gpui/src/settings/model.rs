use super::Value;
use crate::contract::error::Result;
use gpui::component::{
    input::InputState,
    select::{SelectItem, SelectState},
};
use gpui::{AnyView, App, Entity, SharedString, Window};
use std::{fmt, rc::Rc};

/// A custom area reports through the same typed settings event and error path as stock rows.
pub type Report = Rc<dyn Fn(Value, &mut App) -> Result<()>>;
pub type Builder = Rc<dyn Fn(Report, &mut Window, &mut App) -> AnyView>;

#[derive(Clone)]
pub struct Custom {
    pub size: (i32, i32),
    pub build: Builder,
}

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Custom").field("size", &self.size).finish_non_exhaustive()
    }
}

impl PartialEq for Custom {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && Rc::ptr_eq(&self.build, &other.build)
    }
}

pub(super) struct LiveRow {
    pub(super) id: SharedString,
    pub(super) value: Option<Value>,
    pub(super) input: Option<Entity<InputState>>,
    pub(super) select: Option<Entity<SelectState<Vec<ChoiceItem>>>>,
    pub(super) custom: Option<AnyView>,
}

#[derive(Clone, Debug)]
pub(super) struct ChoiceItem {
    pub(super) index: usize,
    pub(super) title: String,
}

impl SelectItem for ChoiceItem {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.title.clone().into()
    }

    fn value(&self) -> &usize {
        &self.index
    }
}
