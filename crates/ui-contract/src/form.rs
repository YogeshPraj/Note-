//! Declarative forms and values. Behaviour hooks are supplied by the backend integration.
use std::collections::HashMap;

pub mod layout;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Label,
    Edit,
    /// A whole number with step buttons, kept between the optional smallest and largest values.
    Number(Option<i32>, Option<i32>),
    Password,
    MultiEdit(bool),
    Check,
    Radio(bool),
    Group,
    Button,
    DefButton,
    Swatch,
    List,
    MultiList,
}

#[derive(Debug)]
pub struct Ctl {
    pub id: usize,
    pub kind: Kind,
    pub text: String,
    pub rect: (i32, i32, i32, i32),
}

pub fn ctl(id: usize, kind: Kind, text: &str, x: i32, y: i32, w: i32, h: i32) -> Ctl {
    Ctl { id, kind, text: text.into(), rect: (x, y, w, h) }
}

pub type ButtonPositions = ((i32, i32), (i32, i32));

pub struct Spec<'a, Change = (), Apply = ()> {
    pub title: &'a str,
    pub size: (i32, i32),
    pub ctls: Vec<Ctl>,
    pub ok: &'a str,
    pub buttons: Option<ButtonPositions>,
    pub on_change: Option<Change>,
    pub on_apply: Option<Apply>,
}

impl<Change, Apply> std::fmt::Debug for Spec<'_, Change, Apply> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spec").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct Values {
    text: HashMap<usize, String>,
    checked: HashMap<usize, bool>,
}

impl Values {
    pub fn from_fields(text: HashMap<usize, String>, checked: HashMap<usize, bool>) -> Self {
        Self { text, checked }
    }
    pub fn text(&self, id: usize) -> &str {
        self.text.get(&id).map_or("", String::as_str)
    }
    pub fn checked(&self, id: usize) -> bool {
        self.checked.get(&id).copied().unwrap_or(false)
    }
}
