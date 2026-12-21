use super::{Application, Page, documents, media, menus, popups, preferences, preview, search, services};
use gpui_kit::{Context, Window};
use notepp_core::{commands as c, keymap::KeyMap, registry};
use notepp_ui_gpui::{
    chrome::{ChromeEvent, MenuHeading},
    contract::chrome::{Segment, StatusEvent, Tab, ToolEvent},
};

const GROUPS: &[(&str, &[usize])] = &[
    ("&File", &[c::ID_NEW, c::ID_OPEN, c::ID_SAVE, c::ID_SAVEAS, c::ID_SAVEALL, c::ID_CLOSE, c::ID_CLOSE_ALL, c::ID_EXIT]),
    ("&Edit", &[c::ID_UNDO, c::ID_REDO, c::ID_CUT, c::ID_COPY, c::ID_PASTE, c::ID_SELALL, c::ID_C_UPPER, c::ID_C_LOWER]),
    ("&Search", &[c::ID_FIND, c::ID_REPLACE, c::ID_FINDNEXT, c::ID_FINDPREV, c::ID_PALETTE]),
    ("&View", &[c::ID_LIBRARY, c::ID_PREVIEW, c::ID_THEME, c::ID_NEXT_TAB, c::ID_PREV_TAB, c::ID_READONLY]),
    (
        "&Tools",
        &[
            c::ID_JSON_PRETTY,
            c::ID_JSON_MIN,
            c::ID_XML_PRETTY,
            c::ID_XML_MIN,
            c::ID_B64_ENC,
            c::ID_B64_DEC,
            c::ID_URL_ENC,
            c::ID_URL_DEC,
            c::ID_L_SORT_ASC,
            c::ID_L_SORT_DESC,
            c::ID_L_DEDUP,
            c::ID_L_NOEMPTY,
            c::ID_L_TRIM,
        ],
    ),
    ("&Settings", &[c::ID_PREFS]),
];

pub(super) fn commands(app: &Application) -> impl Iterator<Item = usize> {
    app.menu_specs
        .iter()
        .flat_map(|(_, menu)| menu.ids())
        .chain(registry::SPECS.iter().map(|spec| spec.id))
        .chain(crate::rust_editor::command_ids())
        .chain(super::workspace::COMMANDS.iter().copied())
        .chain(super::layout::COMMANDS.iter().copied())
        .chain((0..app.documents.lists.recent.len().min(100)).map(|index| c::ID_RECENT_BASE + index))
        .chain((0..app.documents.lists.favourites.len().min(100)).map(|index| c::ID_FAV_BASE + index))
        .chain((0..app.pages.len().min(9)).map(|index| c::ID_WINDOW_DOC_BASE + index))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
}

pub(super) fn supported(id: usize) -> bool {
    GROUPS.iter().any(|(_, ids)| ids.contains(&id))
        || preferences::handles(id)
        || documents::handles(id)
        || media::COMMANDS.contains(&id)
        || services::COMMANDS.contains(&id)
        || preview::EXPORT_COMMANDS.contains(&id)
        || preview::PRINT_COMMANDS.contains(&id)
        || search::COMMANDS.contains(&id)
        || super::navigation::tab_index(id).is_some()
        || super::native::COMMANDS.contains(&id)
        || crate::rust_editor::handles(id)
        || crate::rust_editor::is_language(id)
        || super::workspace::handles(id)
        || super::layout::COMMANDS.contains(&id)
        || (c::ID_LIBRARY_FOLDER..=c::ID_LIBRARY_CANCEL).contains(&id)
        || matches!(id, c::ID_PAGE_SETUP | c::ID_CANCEL_FILE_WORK | c::ID_NEXT_AREA | c::ID_PREV_AREA | c::ID_UPDATE_PILL | c::ID_COLUMN_EDITOR)
}

impl Application {
    pub(super) fn update_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let modes = self.modes.visible(self.settings.show_toolbar, self.settings.show_tabbar, self.settings.show_statusbar);
        for page in &self.pages {
            if let Page::Document(doc) = page {
                doc.editor.update(cx, |editor, cx| editor.set_margins_visible(modes.margins, cx));
            }
        }
        let visibility = notepp_ui_gpui::chrome::Visibility {
            menus: modes.menu,
            tools: modes.toolbar,
            tabs: modes.tabs,
            status: modes.status || self.recovery.last_error.is_some(),
        };
        self.chrome.update(cx, |chrome, cx| chrome.set_visibility(visibility, window, cx));
    }

    pub(super) fn update_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use notepp_ui_gpui::{GpuiContext, contract::window::Window as _};
        let title = self.pages.get(self.active).map_or_else(
            || "Note++".into(),
            |page| match page {
                Page::Document(doc) => {
                    let name = doc.path.as_ref().map_or_else(|| format!("Untitled {}", doc.id), |path| shown_path(path));
                    format!("{}{name} - Note++", if doc.editor.read(cx).model.is_dirty() { "*" } else { "" })
                }
                Page::Media(view) => {
                    let media = view.read(cx);
                    format!("{}{} - Note++", if media.dirty() { "*" } else { "" }, media.title())
                }
                Page::Compare(view) => format!("{} - Note++", view.read(cx).title()),
                _ => format!("{} - Note++", page.title()),
            },
        );
        if self.last_title == title {
            return;
        }
        self.last_title.clone_from(&title);
        if let Some(owner) = self.owner.clone()
            && let Err(error) = owner.set_title(&mut GpuiContext { window, app: cx }, &title)
        {
            self.report(format!("Cannot update window title: {error}"), cx);
        }
    }

    pub(super) fn sync(&mut self, cx: &mut Context<Self>) {
        let pages = &self.pages;
        self.editor_subscriptions.retain(|source, _| pages.iter().any(|page| matches!(page, Page::Document(doc) if doc.editor.entity_id() == *source)));
        let workbench = self.workbench_show(cx);
        if self.markdown_tools != self.markdown_tools_visible(cx) {
            self.configure_chrome(cx);
        }
        self.refresh_update_pill(cx);
        let tabs = self.chrome_tabs(cx);
        let menus = self.chrome_menus(cx);
        let mut segments = self.segments(cx);
        if let Some(label) = self.mcp_connected_label() {
            segments.push(Segment::button(label, popups::AGENTS));
        }
        if self.recovery.last_error.is_some() {
            segments.push(Segment::text("Recovery failed"));
        }
        let selected = self.strip_indices(cx).iter().position(|&index| index == self.active);
        let tools: Vec<_> =
            self.toolbar_commands.iter().map(|&id| (id, self.enabled(id, cx), id != c::ID_THEME && self.checked(id, cx) == Some(true))).collect();
        let result = self.chrome.update(cx, |chrome, cx| {
            chrome.set_tabs(tabs, selected, cx)?;
            for (id, enabled, pressed) in tools {
                chrome.set_tool_enabled(id, enabled, cx)?;
                chrome.set_tool_pressed(id, pressed, cx);
            }
            chrome.set_menus(menus, cx);
            chrome.set_status(self.message.clone(), segments, cx);
            if !workbench && let Some(page) = self.pages.get(self.active) {
                match page {
                    Page::Document(doc) => chrome.set_content(doc.editor.clone(), cx),
                    Page::Media(view) => chrome.set_content(view.clone(), cx),
                    Page::Compare(view) => chrome.set_content(view.clone(), cx),
                    Page::Library(view) => chrome.set_content(view.clone(), cx),
                    Page::Preferences(view) => chrome.set_content(view.clone(), cx),
                    Page::Palette(view) => chrome.set_content(view.clone(), cx),
                }
            }
            Ok::<(), notepp_ui_gpui::contract::error::UiError>(())
        });
        if let Err(error) = result {
            eprintln!("Cannot update application chrome: {error}");
            self.message = error.to_string();
        }
        cx.notify();
    }

    fn chrome_tabs(&self, cx: &Context<Self>) -> Vec<Tab> {
        self.strip_indices(cx).into_iter().map(|index| self.chrome_tab(&self.pages[index], cx)).collect()
    }

    pub(super) fn chrome_tab(&self, page: &Page, cx: &Context<Self>) -> Tab {
        match page {
            Page::Document(doc) => Tab {
                title: doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into()),
                dirty: doc.editor.read(cx).model.is_dirty(),
                badge: None,
                pinned: doc.meta.pinned,
                color: doc.meta.color.map(|[r, g, b]| (r, g, b)),
                level: 0,
                beside: self.layout.place(doc.id) == super::layout::model::Place::Dock,
            },
            Page::Media(view) => {
                let media = view.read(cx);
                Tab {
                    title: media.title().into(),
                    dirty: media.dirty(),
                    badge: None,
                    pinned: media.meta().pinned,
                    color: media.meta().color.map(|[r, g, b]| (r, g, b)),
                    level: 0,
                    beside: self.layout.place(media.id()) == super::layout::model::Place::Dock,
                }
            }
            Page::Compare(view) => Tab { title: view.read(cx).title().into(), dirty: false, badge: None, pinned: false, color: None, level: 0, beside: false },
            _ => Tab { title: page.title().into(), dirty: false, badge: None, pinned: false, color: None, level: 0, beside: false },
        }
    }

    fn chrome_menus(&self, cx: &Context<Self>) -> Vec<MenuHeading> {
        let keys = KeyMap::build(&self.settings.shortcuts);
        let titles: Vec<_> = self.pages.iter().map(|page| self.chrome_tab(page, cx).title).collect();
        let path = self.active_path(cx);
        let dynamic = menus::Dynamic {
            recent: &self.documents.lists.recent,
            favourites: &self.documents.lists.favourites,
            titles: &titles,
            active: self.active,
            favourite: path.as_ref().is_some_and(|path| self.documents.lists.favourites.contains(path)),
            can_toggle: path.is_some(),
            can_restore: self.documents.lists.can_restore(),
        };
        self.menu_specs
            .iter()
            .map(|(name, spec)| MenuHeading {
                label: name.clone(),
                entries: menus::entries(&menus::live(name, spec, &dynamic), &keys, &|id| self.enabled(id, cx), &|id| self.checked(id, cx)),
            })
            .collect()
    }

    /// Whether toggle `id` is on; `None` for commands that are not toggles.
    fn checked(&self, id: usize, cx: &Context<Self>) -> Option<bool> {
        match id {
            c::ID_THEME => Some(self.dark),
            c::ID_PREVIEW => Some(self.preview.enabled),
            c::ID_ENC_TOGGLE => self.document().map(|doc| doc.meta.protected),
            c::ID_READONLY => self.document().map(|doc| doc.editor.read(cx).model.is_read_only()),
            id if (c::ID_ENGINE_BASE..c::ID_ENGINE_BASE + notepp_core::edit::SEARCH_ENGINES.len()).contains(&id) => {
                Some(self.native_search_engine() == id - c::ID_ENGINE_BASE)
            }
            _ => self
                .workspace_checked(id, cx)
                .or_else(|| self.layout_checked(id))
                .or_else(|| self.update_checked_state(id))
                .or_else(|| self.editor_checked(id, cx)),
        }
    }

    fn segments(&self, cx: &Context<Self>) -> Vec<Segment> {
        self.document().map_or_else(Vec::new, |doc| {
            let editor = doc.editor.read(cx);
            let position = match editor.model.position_at(editor.model.cursor()) {
                Ok(position) => position,
                Err(error) => {
                    eprintln!("Cannot show document position: {error}");
                    return vec![Segment::text("Invalid editor caret")];
                }
            };
            let mut segments = vec![
                Segment::text(format!("Ln {}, Col {}", position.line + 1, position.column + 1)),
                Segment::button(doc.encoding.label(), popups::ENCODING),
                Segment::button(
                    if editor.model.eol() == "\r\n" {
                        "CRLF"
                    } else if editor.model.eol() == "\r" {
                        "CR"
                    } else {
                        "LF"
                    },
                    popups::LINE_ENDING,
                ),
            ];
            segments.extend(self.editor_segments(cx));
            segments
        })
    }

    pub(super) fn chrome_event(&mut self, event: &ChromeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ChromeEvent::Command(id) => self.command(*id, window, cx),
            ChromeEvent::Tool(ToolEvent::Command(id)) => {
                if self.markdown_tools && matches!(*id, c::ID_PREVIEW_PDF | c::ID_PREVIEW_COPY) {
                    self.markdown_dropdown(*id, window, cx);
                } else {
                    self.command(*id, window, cx);
                }
            }
            ChromeEvent::Tab(event) => self.tab_event(event, window, cx),
            ChromeEvent::Error(error) => self.report(error, cx),
            ChromeEvent::Overlay(open) => {
                self.preview.overlay = *open;
                self.update_preview_visibility(cx);
                self.update_media_visibility(cx);
            }
            ChromeEvent::Exit(exit) => self.exit_area(*exit, window, cx),
            ChromeEvent::Status(StatusEvent::Clicked(id, x, y)) => self.status_popup(*id, *x, *y, window, cx),
            _ => {}
        }
    }
}

impl Page {
    fn title(&self) -> &'static str {
        match self {
            Self::Document(_) => "Document",
            Self::Media(_) => "Media",
            Self::Compare(_) => "Compare",
            Self::Library(_) => "Personal Library",
            Self::Preferences(_) => "Preferences",
            Self::Palette(_) => "Command palette",
        }
    }
}

/// `path` with the system's own separators throughout.
fn shown_path(path: &std::path::Path) -> String {
    path.components().collect::<std::path::PathBuf>().display().to_string()
}

pub(super) fn label(id: usize, keys: &KeyMap) -> String {
    registry::spec(id).map_or_else(
        || format!("Command {id}"),
        |spec| {
            let label = if spec.menu.is_empty() { spec.palette } else { spec.menu };
            let shortcut = keys.chord(id).map(|key| notepp_core::shortcuts::format(&key));
            format!("{}{}", label.replace('&', ""), shortcut.map_or_else(String::new, |key| format!("\t{key}")))
        },
    )
}
