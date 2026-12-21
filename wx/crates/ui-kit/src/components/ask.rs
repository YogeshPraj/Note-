//! Native dialog adapter and compatibility facade for existing wx forms.
use super::message_box::{self, Choice};
use crate::{
    contract::{
        dialog::{Buttons, Message},
        error::Result,
    },
    paint::Rgb,
};
use std::path::PathBuf;
use wxdragon::prelude::*;

mod adapter;
mod files;
mod pickers;
pub use crate::contract::dialog::Icon;
pub use adapter::WxDialogs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    Cancel,
}

const OK: Choice = Choice { code: ID_OK, label: "OK" };
const YES: Choice = Choice { code: ID_YES, label: "&Yes" };
const NO: Choice = Choice { code: ID_NO, label: "&No" };
const SAVE: Choice = Choice { code: ID_YES, label: "&Save" };
const DISCARD: Choice = Choice { code: ID_NO, label: "Do&n't Save" };
const CANCEL: Choice = Choice { code: ID_CANCEL, label: "Cancel" };

fn checked<T>(parent: &impl WxWidget, result: Result<T>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            eprintln!("Dialog: {error}");
            if parent.is_valid() {
                message_box::show(parent, "Dialog error", &error.to_string(), Some(Icon::Error), &[OK], ID_OK, ID_OK);
            }
            None
        }
    }
}

pub fn tell(parent: &impl WxWidget, title: &str, text: &str, icon: Icon) {
    checked(parent, WxDialogs::new(parent).message(&Message { title: title.into(), text: text.into(), icon, buttons: Buttons::Ok }));
}

pub fn yes_no(parent: &impl WxWidget, title: &str, text: &str, safe_no: bool) -> bool {
    checked(
        parent,
        WxDialogs::new(parent).message(&Message { title: title.into(), text: text.into(), icon: Icon::Question, buttons: Buttons::YesNo { safe_no } }),
    ) == Some(crate::contract::dialog::Reply::Yes)
}

pub fn yes_no_cancel(parent: &impl WxWidget, title: &str, text: &str) -> Reply {
    match checked(
        parent,
        WxDialogs::new(parent).message(&Message { title: title.into(), text: text.into(), icon: Icon::Question, buttons: Buttons::YesNoCancel }),
    ) {
        Some(crate::contract::dialog::Reply::Yes) => Reply::Yes,
        Some(crate::contract::dialog::Reply::No) => Reply::No,
        _ => Reply::Cancel,
    }
}

/// Compatibility for wx "Label|*.ext" filters. New callers use portable `FileRequest`.
pub fn open_files(parent: &impl WxWidget, title: &str, wildcard: &str, many: bool) -> Vec<PathBuf> {
    let result = files::legacy(title, wildcard).and_then(|mut request| {
        request.multiple = many;
        WxDialogs::new(parent).open_files(&request)
    });
    checked(parent, result).flatten().unwrap_or_default()
}

pub fn save_file(parent: &impl WxWidget, title: &str, suggested: &str, wildcard: &str) -> Option<PathBuf> {
    save_file_typed(parent, title, None, suggested, wildcard, 0).map(|p| p.0)
}

pub fn save_file_typed(parent: &impl WxWidget, title: &str, dir: Option<&str>, name: &str, wildcard: &str, filter: usize) -> Option<(PathBuf, usize)> {
    let result = files::legacy(title, wildcard).and_then(|mut request| {
        request.directory = dir.map(PathBuf::from);
        request.name = name.into();
        request.filter = filter;
        WxDialogs::new(parent).save_file(&request)
    });
    checked(parent, result).flatten().map(|selection| (selection.path, selection.filter))
}

pub fn folder(parent: &impl WxWidget, title: &str) -> Option<PathBuf> {
    checked(parent, WxDialogs::new(parent).folder(title)).flatten()
}

pub fn choice(parent: &impl WxWidget, title: &str, prompt: &str, choices: &[&str]) -> Option<usize> {
    checked(
        parent,
        crate::backend::ensure(parent).and_then(|()| pickers::choice(parent, title, prompt, &choices.iter().map(|s| (*s).into()).collect::<Vec<_>>())),
    )
    .flatten()
}

pub fn colour_of(parent: &impl WxWidget, start: Rgb) -> Option<Rgb> {
    checked(parent, crate::backend::ensure(parent).and_then(|()| pickers::colour(parent, start))).flatten()
}

pub fn font(parent: &impl WxWidget, face: &str, size: i32) -> Option<(String, i32)> {
    checked(parent, crate::backend::ensure(parent).and_then(|()| pickers::font(parent, face, size))).flatten()
}
