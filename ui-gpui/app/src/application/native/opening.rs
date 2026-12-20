//! The path, viewer, browser and selection commands: Copy Path (five forms), Open in Default Viewer, Open in a browser,
//! Open / Show Folder / Search for the selected text, and the choice of search engine. Copying uses the portable GPUI
//! clipboard, so it needs no native window handle.

use std::path::PathBuf;

use gpui_kit::{Context, Window};
use notepp_core::commands::{
    ID_BROWSER_BASE, ID_CP_ALLNAMES, ID_CP_ALLPATHS, ID_CP_DIR, ID_CP_FULLPATH, ID_CP_NAME, ID_ENGINE_BASE, ID_OPEN_VIEWER, ID_SEL_FOLDER, ID_SEL_OPEN,
    ID_SEL_SEARCH,
};
use notepp_core::edit::{SEARCH_ENGINES, search_url};
use notepp_core::tables::BROWSERS;
use notepp_core::workspace::PathText;
use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Reply, Request, Response};

use super::targets::{Found, TabName, find_existing, path_candidates, path_text, runs_code};
use crate::application::{Application, Page};
use crate::platform::clipboard;
use crate::platform::native::{NativeError, open_default, open_with, reveal};

const FIXED: [usize; 9] = [ID_CP_FULLPATH, ID_CP_NAME, ID_CP_DIR, ID_CP_ALLNAMES, ID_CP_ALLPATHS, ID_OPEN_VIEWER, ID_SEL_OPEN, ID_SEL_FOLDER, ID_SEL_SEARCH];
/// What a selection resolved to, and how showing it in Explorer went when that was asked for.
struct Resolved {
    found: Found,
    revealed: Option<Result<(), NativeError>>,
}

const COUNT: usize = FIXED.len() + BROWSERS.len() + SEARCH_ENGINES.len();

/// The ids this module answers: the fixed ones, every browser and every search engine.
pub(super) const IDS: [usize; COUNT] = ids();

const fn ids() -> [usize; COUNT] {
    let mut all = [0; COUNT];
    let mut at = 0;
    while at < FIXED.len() {
        all[at] = FIXED[at];
        at += 1;
    }
    let mut n = 0;
    while n < BROWSERS.len() {
        all[at] = ID_BROWSER_BASE + n;
        at += 1;
        n += 1;
    }
    n = 0;
    while n < SEARCH_ENGINES.len() {
        all[at] = ID_ENGINE_BASE + n;
        at += 1;
        n += 1;
    }
    all
}
/// What a command id asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Copy(PathText),
    Viewer,
    Selected { show_folder: bool },
    Search,
    Engine(usize),
    Browser(usize),
}

fn route(id: usize) -> Option<Route> {
    Some(match id {
        ID_CP_FULLPATH => Route::Copy(PathText::FullPath),
        ID_CP_NAME => Route::Copy(PathText::FileName),
        ID_CP_DIR => Route::Copy(PathText::Directory),
        ID_CP_ALLNAMES => Route::Copy(PathText::AllNames),
        ID_CP_ALLPATHS => Route::Copy(PathText::AllPaths),
        ID_OPEN_VIEWER => Route::Viewer,
        ID_SEL_OPEN => Route::Selected { show_folder: false },
        ID_SEL_FOLDER => Route::Selected { show_folder: true },
        ID_SEL_SEARCH => Route::Search,
        _ if (ID_ENGINE_BASE..ID_ENGINE_BASE + SEARCH_ENGINES.len()).contains(&id) => Route::Engine(id - ID_ENGINE_BASE),
        _ if (ID_BROWSER_BASE..ID_BROWSER_BASE + BROWSERS.len()).contains(&id) => Route::Browser(id - ID_BROWSER_BASE),
        _ => return None,
    })
}
impl Application {
    /// The search engine the Search on Internet command uses (an index into `SEARCH_ENGINES`), for the menu's check mark.
    pub(crate) fn native_search_engine(&self) -> usize {
        self.native.as_ref().map_or(0, |hosted| hosted.search_engine)
    }

    /// `None` when `id` is not one of this module's.
    pub(super) fn opening_enabled(&self, id: usize, cx: &Context<Self>) -> Option<bool> {
        route(id)?;
        Some(match id {
            ID_CP_NAME | ID_CP_ALLNAMES | ID_CP_ALLPATHS => self.tab_names(cx).1.is_some(),
            ID_SEL_OPEN | ID_SEL_FOLDER | ID_SEL_SEARCH => self.document().is_some(),
            _ if (ID_ENGINE_BASE..ID_ENGINE_BASE + SEARCH_ENGINES.len()).contains(&id) => true,
            _ => self.native_active_path(cx).is_some(),
        })
    }

    pub(super) fn opening_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        match route(id) {
            Some(Route::Copy(kind)) => self.copy_path_text(kind, window, cx),
            Some(Route::Viewer) => self.open_viewer(window, cx),
            Some(Route::Selected { show_folder }) => self.open_selected(show_folder, window, cx),
            Some(Route::Search) => self.search_selected(window, cx),
            Some(Route::Engine(index)) => {
                if let Some(hosted) = self.native.as_mut() {
                    hosted.search_engine = index;
                }
            }
            Some(Route::Browser(index)) => self.open_in_browser(index, window, cx),
            None => {}
        }
    }
    /// The names of the tabs that are files or pictures and the index of the active one among them.
    fn tab_names(&self, cx: &Context<Self>) -> (Vec<TabName>, Option<usize>) {
        let (mut names, mut active) = (Vec::new(), None);
        for (index, page) in self.pages.iter().enumerate() {
            let tab = match page {
                Page::Document(doc) => TabName {
                    title: doc.path.as_deref().and_then(std::path::Path::file_name).map_or_else(|| "Untitled".to_owned(), |n| n.to_string_lossy().into_owned()),
                    path: doc.path.clone(),
                },
                Page::Media(media) => {
                    let media = media.read(cx);
                    TabName { title: media.title().to_owned(), path: media.path().map(std::path::Path::to_path_buf) }
                }
                _ => continue,
            };
            if index == self.active {
                active = Some(names.len());
            }
            names.push(tab);
        }
        (names, active)
    }

    fn copy_path_text(&mut self, kind: PathText, window: &mut Window, cx: &mut Context<Self>) {
        let (names, active) = self.tab_names(cx);
        let Some(text) = active.and_then(|active| path_text(kind, &names, active)) else {
            return self.report("Save the file first: it has no place on disk.", cx);
        };
        // Success is claimed only after the checked clipboard publication returned.
        match clipboard::owner(window).and_then(|owner| clipboard::copy_text(owner, &text)) {
            Ok(()) => {
                self.message = "Copied to the clipboard.".into();
                self.sync(cx);
            }
            Err(error) => self.report(format!("Cannot copy to the clipboard: {error}"), cx),
        }
    }
    fn open_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.native_active_path(cx) else { return self.report("Save the file first: it has no place on disk.", cx) };
        if !runs_code(&path) {
            return Self::start_viewer(&path, window, cx);
        }
        let text = format!("{} is a program or script. Opening it will run it.\n\nRun it?", path.display());
        let message = Message { title: "Open in Default Viewer".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => Self::start_viewer(&path, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn start_viewer(path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let (target, shown) = (path.display().to_string(), path.display().to_string());
        Self::native_offload(
            move || open_default(&target).map_err(|error| error.to_string()),
            move |app, result, _, cx| {
                if let Err(error) = result {
                    app.report(format!("Cannot open {shown} in its default program: {error}"), cx);
                }
            },
            window,
            cx,
        );
    }

    fn open_in_browser(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((name, program)), Some(path)) = (BROWSERS.get(index), self.native_active_path(cx)) else {
            return self.report("Save the file first: it has no place on disk.", cx);
        };
        Self::native_offload(
            move || open_with(program, &path).map_err(|error| error.to_string()),
            move |app, result, _, cx| {
                if let Err(error) = result {
                    app.report(format!("Cannot open the file in {name}: {error}"), cx);
                }
            },
            window,
            cx,
        );
    }

    fn selection(&self, cx: &Context<Self>) -> Option<String> {
        self.document().map(|doc| doc.editor.read(cx).model.selected_text())
    }

    /// Resolve the selection on the background executor (it may name a network path), then open or reveal what it found.
    fn open_selected(&mut self, show_folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selection) = self.selection(cx) else { return };
        let beside = self.native_active_path(cx).and_then(|path| path.parent().map(std::path::Path::to_path_buf));
        let root: Option<PathBuf> = self.workspace.as_ref().map(|tree| tree.root().to_path_buf());
        Self::native_offload(
            move || -> std::io::Result<Option<Resolved>> {
                let Some(found) = find_existing(&path_candidates(&selection, &[beside.as_deref(), root.as_deref()]))? else {
                    return Ok(None);
                };
                let revealed = match (&found, show_folder) {
                    (Found::File(path) | Found::Folder(path), true) => Some(reveal(path)),
                    _ => None,
                };
                Ok(Some(Resolved { found, revealed }))
            },
            move |app, result, window, cx| match result {
                Err(error) => app.report(format!("Cannot look up the selection: {error}"), cx),
                Ok(None) => app.report("No file or folder with that name.", cx),
                Ok(Some(Resolved { revealed: Some(Err(error)), .. })) => app.report(format!("Cannot show it in Explorer: {error}"), cx),
                Ok(Some(Resolved { revealed: Some(Ok(())), .. })) => {}
                Ok(Some(Resolved { found: Found::File(path), revealed: None })) => app.open_paths(vec![path], window, cx),
                Ok(Some(Resolved { found: Found::Folder(path), revealed: None })) => app.set_workspace(path, cx),
            },
            window,
            cx,
        );
    }

    fn search_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection(cx).unwrap_or_default();
        if selection.trim().is_empty() {
            return self.report("Select some text first.", cx);
        }
        let url = search_url(self.native_search_engine(), selection.trim());
        Self::native_offload(
            move || open_default(&url).map_err(|error| error.to_string()),
            |app, result, _, cx| {
                if let Err(error) = result {
                    app.report(format!("Cannot open the browser: {error}"), cx);
                }
            },
            window,
            cx,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_id_has_one_route_and_unrelated_ids_have_none() {
        for (index, id) in IDS.iter().enumerate() {
            assert!(route(*id).is_some(), "{id} is listed but has no route");
            assert!(!IDS[..index].contains(id), "{id} is listed twice");
        }
        assert_eq!(route(1), None);
        assert_eq!(route(ID_ENGINE_BASE + SEARCH_ENGINES.len()), None, "the id after the last engine is not an engine");
        assert_eq!(route(ID_BROWSER_BASE + BROWSERS.len()), None, "the id after the last browser is not a browser");
    }

    #[test]
    fn ids_map_to_the_original_actions() {
        assert_eq!(route(ID_CP_DIR), Some(Route::Copy(PathText::Directory)));
        assert_eq!(route(ID_CP_ALLPATHS), Some(Route::Copy(PathText::AllPaths)));
        assert_eq!(route(ID_SEL_FOLDER), Some(Route::Selected { show_folder: true }));
        assert_eq!(route(ID_ENGINE_BASE + 2), Some(Route::Engine(2)));
        assert_eq!(route(ID_BROWSER_BASE + BROWSERS.len() - 1), Some(Route::Browser(BROWSERS.len() - 1)));
    }
}
