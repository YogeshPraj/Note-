use super::{Application, Page, layout::model::Place, menus};
use gpui_kit::{Context, Window};
use notepp_core::{commands as c, keymap::KeyMap, menu::MenuSpec};

pub(super) const ENCODING: isize = 1;
pub(super) const LINE_ENDING: isize = 2;
pub(super) const LANGUAGE: isize = 3;
pub(super) const ZOOM: isize = 5;
pub(super) const AGENTS: isize = 6;

impl Application {
    pub(super) fn tab_popup(&mut self, index: usize, x: i32, y: i32, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.pages.len() {
            self.report("The context-menu tab no longer exists.", cx);
            return;
        }
        self.select(index, window, cx);
        let documents = self.pages.iter().filter(|page| matches!(page, Page::Document(_) | Page::Media(_))).count();
        let facts = match &self.pages[index] {
            Page::Document(doc) => notepp_core::context_menus::TabFacts {
                has_path: doc.path.is_some(),
                is_text: true,
                pinned: doc.meta.pinned,
                favourite: doc.path.as_ref().is_some_and(|path| self.documents.lists.favourites.contains(path)),
                color: doc.meta.color.map(|[r, g, b]| (r, g, b)),
                can_dock: self.layout.place(doc.id) == Place::Dock || self.layout.can_leave_strip(doc.id, documents),
                can_float: self.layout.can_leave_strip(doc.id, documents),
                out_of_strip: self.layout.place(doc.id) != Place::Strip,
            },
            Page::Media(view) => {
                let media = view.read(cx);
                let place = self.layout.place(media.id());
                let can_leave = self.layout.can_leave_strip(media.id(), documents);
                notepp_core::context_menus::TabFacts {
                    has_path: media.path().is_some(),
                    is_text: false,
                    pinned: media.meta().pinned,
                    favourite: media.path().is_some_and(|path| self.documents.lists.favourites.iter().any(|item| item == path)),
                    color: media.meta().color.map(|[r, g, b]| (r, g, b)),
                    can_dock: media.kind() == crate::media::Kind::Image && (place == Place::Dock || can_leave),
                    can_float: can_leave,
                    out_of_strip: place != Place::Strip,
                }
            }
            _ => {
                self.report("This auxiliary page has no document context menu.", cx);
                return;
            }
        };
        self.popup(&notepp_core::context_menus::tab_menu(&facts), x, y, window, cx);
    }

    pub(super) fn popup(&mut self, menu: &MenuSpec, x: i32, y: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.popup_at(menu, (x, y), false, window, cx);
    }

    /// Show `menu` below the point `at`, or above it (`up`).
    fn popup_at(&mut self, menu: &MenuSpec, at: (i32, i32), up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let keys = KeyMap::build(&self.settings.shortcuts);
        let entries = menus::entries(menu, &keys, &|id| self.enabled(id, cx), &|_| None);
        let chrome = self.floating_chrome(window, cx).unwrap_or_else(|| self.chrome.clone());
        let at = crate::platform::logical_point(at.0, at.1);
        let result =
            chrome.update(cx, |chrome, cx| if up { chrome.open_popup_above(entries, at, window, cx) } else { chrome.open_popup(entries, at, window, cx) });
        if let Err(error) = result {
            self.report(error, cx);
        }
    }

    pub(super) fn status_popup(&mut self, id: isize, x: i32, y: i32, window: &mut Window, cx: &mut Context<Self>) {
        let command = match id {
            ENCODING => c::ID_ENCODE_BASE,
            LINE_ENDING => c::ID_EOL_CRLF,
            LANGUAGE => c::ID_LANG_BASE,
            ZOOM => c::ID_ZOOMIN,
            AGENTS => {
                self.command(c::ID_MCP_LOG, window, cx);
                return;
            }
            _ => {
                self.report("Unknown status-bar action.", cx);
                return;
            }
        };
        let Some(menu) = self.menu_specs.iter().find_map(|(_, menu)| menus::containing(menu, command)).cloned() else {
            self.report("The status-bar command menu is unavailable.", cx);
            return;
        };
        self.popup_at(&menu, (x, y), true, window, cx);
    }
}
