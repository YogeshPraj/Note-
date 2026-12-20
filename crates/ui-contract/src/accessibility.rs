//! Semantic items and keyboard movement; OS accessibility bridges remain renderer-owned.
use crate::geom::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Tabs,
    Tools,
    Menus,
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Tab,
    Button,
    Menu,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub role: Role,
    pub rect: Rect,
    pub selected: bool,
    pub disabled: bool,
}

impl Item {
    pub fn new(name: &str, role: Role, rect: Rect) -> Self {
        Self { name: name.into(), role, rect, selected: false, disabled: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Next,
    Previous,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
    First,
    Last,
}

pub fn targets(items: &[Item]) -> Vec<usize> {
    let mut found: Vec<_> = (0..items.len()).filter(|&i| items[i].role != Role::Text && !items[i].disabled).collect();
    found.sort_by_key(|&i| items[i].rect.l);
    found
}

pub fn start(items: &[Item]) -> Option<usize> {
    let found = targets(items);
    found.iter().copied().find(|&i| items[i].selected && items[i].role == Role::Tab).or_else(|| found.first().copied())
}

pub fn moved(found: &[usize], at: usize, step: Step) -> Option<usize> {
    let here = found.iter().position(|&i| i == at).unwrap_or(0);
    let to = match step {
        Step::Back => here.saturating_sub(1),
        Step::Forward => (here + 1).min(found.len().checked_sub(1)?),
        Step::First => 0,
        Step::Last => found.len().checked_sub(1)?,
    };
    found.get(to).copied()
}
