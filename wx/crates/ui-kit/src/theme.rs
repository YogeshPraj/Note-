//! wx theme subscriptions, per-window metrics and native font/style adapters.

use crate::paint::colour;
pub use notepp_ui_contract::theme::*;
use std::{cell::RefCell, rc::Rc};
use wxdragon::prelude::*;

/// Native font construction, deliberately outside the portable theme.
pub trait WxFonts {
    fn ui_font(self) -> Option<Font>;
    fn strong_font(self) -> Option<Font>;
    fn title_font(self) -> Option<Font>;
}

fn font(theme: Theme, size: i32, weight: FontWeight) -> Option<Font> {
    let f = Font::builder().with_point_size(size).with_weight(weight);
    if theme.font.ui_family.is_empty() { f.build() } else { f.with_face_name(theme.font.ui_family).build() }
}

impl WxFonts for Theme {
    fn ui_font(self) -> Option<Font> {
        font(self, self.font.ui_size, FontWeight::Normal)
    }
    fn strong_font(self) -> Option<Font> {
        font(self, self.font.ui_size, FontWeight::Bold)
    }
    fn title_font(self) -> Option<Font> {
        font(self, self.font.ui_size * 2, FontWeight::Normal)
    }
}

type Listener = Rc<dyn Fn(&Theme) -> bool>;

#[derive(Default)]
pub struct Hub {
    current: Option<Theme>,
    listeners: Vec<(u64, Listener)>,
    next_id: u64,
    scale: Option<f64>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").finish_non_exhaustive()
    }
}

impl Hub {
    pub fn current(&self) -> Theme {
        self.scaled(self.current.unwrap_or_default())
    }
    fn scaled(&self, mut theme: Theme) -> Theme {
        if let Some(scale) = self.scale {
            theme.scale = scale;
        }
        theme
    }
    pub fn subscribe(&mut self, f: Listener) -> (u64, Option<Theme>) {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.push((id, f));
        (id, self.current)
    }
    pub fn remove(&mut self, ids: &[u64]) {
        self.listeners.retain(|(id, _)| !ids.contains(id));
    }
    pub fn set(&mut self, theme: Theme) -> Vec<(u64, Listener)> {
        let theme = self.scaled(theme);
        if self.current == Some(theme) {
            return Vec::new();
        }
        self.current = Some(theme);
        self.listeners.clone()
    }
}

thread_local! { static HUB: RefCell<Hub> = RefCell::new(Hub::default()); }

mod runtime;
pub use runtime::{current, for_window, in_window, init_display_scale, is_dark};

pub fn set(theme: Theme) {
    let listeners = HUB.with(|h| h.borrow_mut().set(theme));
    let theme = current();
    let dead: Vec<u64> = listeners.iter().filter(|(_, listener)| !listener(&theme)).map(|(id, _)| *id).collect();
    if !dead.is_empty() {
        HUB.with(|h| h.borrow_mut().remove(&dead));
    }
}

pub fn subscribe_while(f: impl Fn(&Theme) -> bool + 'static) {
    let f: Listener = Rc::new(f);
    let (id, now) = HUB.with(|h| h.borrow_mut().subscribe(f.clone()));
    if let Some(theme) = now
        && !f(&theme)
    {
        HUB.with(|h| h.borrow_mut().remove(&[id]));
    }
}

pub fn subscribe(f: impl Fn(&Theme) + 'static) {
    subscribe_while(move |theme| {
        f(theme);
        true
    });
}

mod apply;
pub use apply::*;
#[cfg(test)]
mod tests;
