//! Which pages the layout can place: documents (strip, dock, float), images (strip, dock, float) and whiteboards (strip, float).
use crate::{
    application::{Application, Page},
    media::{Kind, Media},
};
use gpui_kit::{App, Entity};

/// Where a page may be shown besides the tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::application) struct Caps {
    pub(in crate::application) dock: bool,
    pub(in crate::application) float: bool,
}

impl Application {
    /// The page's layout identity: a document's or a media tab's id. Other pages are never placed.
    pub(in crate::application) fn page_id(page: &Page, cx: &App) -> Option<u64> {
        match page {
            Page::Document(doc) => Some(doc.id),
            Page::Media(media) => Some(media.read(cx).id()),
            _ => None,
        }
    }

    pub(in crate::application) fn page_index_of(&self, id: u64, cx: &App) -> Option<usize> {
        self.pages.iter().position(|page| Self::page_id(page, cx) == Some(id))
    }

    pub(in crate::application) fn media_entity(&self, id: u64, cx: &App) -> Option<Entity<Media>> {
        self.pages.iter().find_map(|page| match page {
            Page::Media(media) if media.read(cx).id() == id => Some(media.clone()),
            _ => None,
        })
    }

    pub(in crate::application) fn page_caps(page: &Page, cx: &App) -> Caps {
        match page {
            Page::Document(_) => Caps { dock: true, float: true },
            Page::Media(media) => Caps { dock: media.read(cx).kind() == Kind::Image, float: true },
            _ => Caps { dock: false, float: false },
        }
    }

    /// The active page's id and what it may do, when it can be placed at all.
    pub(in crate::application) fn active_placeable(&self, cx: &App) -> Option<(u64, Caps)> {
        let page = self.pages.get(self.active)?;
        Some((Self::page_id(page, cx)?, Self::page_caps(page, cx)))
    }
}
