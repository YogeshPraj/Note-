//! Shared chrome data and events. Image resources are supplied by each renderer.

use crate::geom::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabEvent {
    Select(usize),
    Close(usize),
    New,
    Move(usize, usize),
    Context(usize, i32, i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub title: String,
    pub dirty: bool,
    pub badge: Option<&'static str>,
    pub pinned: bool,
    pub color: Option<Rgb>,
    pub level: u8,
    pub beside: bool,
}

#[derive(Debug)]
pub enum ToolItem<Image> {
    Separator,
    Button { cmd: usize, tip: String, icon: Option<Image>, faded: Option<Image> },
}

#[derive(Clone, Debug)]
pub struct Pill {
    pub text: String,
    pub colour: Rgb,
    pub cmd: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolEvent {
    Command(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    Open(usize, i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderEvent {
    Focus,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusEvent {
    Clicked(isize, i32, i32),
}

#[derive(Clone, Default, Debug)]
pub struct Segment {
    pub text: String,
    pub id: Option<isize>,
}

impl Segment {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), id: None }
    }
    pub fn button(text: impl Into<String>, id: isize) -> Self {
        Self { text: text.into(), id: Some(id) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Error,
}
