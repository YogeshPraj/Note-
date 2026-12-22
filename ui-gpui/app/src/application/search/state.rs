//! What the application keeps between searches. The parent `Application` holds one [`SearchState`] (field `search`).
use super::view::SearchView;
use crate::application::results::Entry;
use gpui_kit::Entity;

/// A file result waiting for its document to finish opening; see `Application::search_after_open`.
#[derive(Debug)]
pub(super) struct Pending {
    pub entry: Entry,
}

#[derive(Debug, Default)]
pub(crate) struct SearchState {
    pub(crate) view: Option<Entity<SearchView>>,
    pub(super) pending: Option<Pending>,
    /// Whether the panel is currently hosted above the editor (F7 toggles it).
    pub(super) shown: bool,
}
