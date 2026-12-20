use super::files::{accepted, backend};
use crate::{
    contract::error::{Result, UiError},
    paint::Rgb,
};
use std::path::PathBuf;
use wxdragon::prelude::*;

pub(super) fn folder(parent: &impl WxWidget, title: &str) -> Result<Option<PathBuf>> {
    let dialog = DirDialog::builder(parent, title, "").build();
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    dialog.get_path().filter(|p| !p.is_empty()).map(|p| Some(PathBuf::from(p))).ok_or_else(|| backend("Choosing a folder", "No folder was returned"))
}

pub(super) fn choice(parent: &impl WxWidget, title: &str, prompt: &str, choices: &[String]) -> Result<Option<usize>> {
    if choices.is_empty() {
        return Err(UiError::InvalidInput("A choice dialog needs at least one choice"));
    }
    let labels: Vec<_> = choices.iter().map(String::as_str).collect();
    let dialog = SingleChoiceDialog::builder(parent, prompt, title, &labels).build();
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    let index = usize::try_from(dialog.get_selection()).ok().filter(|&i| i < choices.len());
    index.map(Some).ok_or_else(|| backend("Choosing an item", "The dialog returned an invalid choice"))
}

pub(super) fn colour(parent: &impl WxWidget, start: Rgb) -> Result<Option<Rgb>> {
    let dialog = ColourDialog::builder(parent).with_initial_colour(crate::paint::colour(start)).build();
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    dialog.get_colour().map(|c| Some((c.r, c.g, c.b))).ok_or_else(|| backend("Choosing a colour", "The dialog returned no colour"))
}

pub(super) fn font(parent: &impl WxWidget, face: &str, points: i32) -> Result<Option<(String, i32)>> {
    if points <= 0 {
        return Err(UiError::InvalidInput("Font size must be positive"));
    }
    let mut data = FontData::new();
    let start = Font::builder()
        .with_face_name(face)
        .with_point_size(points)
        .build()
        .ok_or_else(|| backend("Choosing a font", "The initial font could not be created"))?;
    data.set_initial_font(&start);
    let dialog = FontDialog::builder(parent).with_font_data(&data).build();
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    let font = dialog.get_font().ok_or_else(|| backend("Choosing a font", "The dialog returned no font"))?;
    Ok(Some((font.get_face_name(), font.get_point_size())))
}
