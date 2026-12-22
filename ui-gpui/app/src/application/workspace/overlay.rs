//! Quick Open and the Windows selector: a filter list over the workbench, each entry mapped to an exact target.
use super::{
    host::{Overlay, Targets},
    quickopen,
    windows::{self, DocRow, Hosting},
};
use crate::application::{Application, Page};
use gpui_kit::{AppContext as _, Context, Window};
use notepp_ui_gpui::{
    contract::quick_pick::Item,
    quick_pick::{QuickPickEvent, QuickPickView},
};
use std::path::{Path, PathBuf};

const VISIBLE: usize = 12;
const PAGE: i32 = 10;

fn path_items(paths: &[PathBuf], root: Option<&Path>) -> Vec<Item> {
    paths
        .iter()
        .enumerate()
        .map(|(id, path)| {
            let (name, folder) = quickopen::describe(path, root);
            Item::new(name, folder, id)
        })
        .collect()
}

impl Application {
    pub(super) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        bench.update(cx, |bench, cx| {
            bench.state.overlay = None;
            bench.state.scan = None;
            bench.set_overlay(None, cx);
        });
        if let Some(doc) = self.document() {
            let editor = doc.editor.clone();
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }

    pub(super) fn open_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = quickopen::scan_root(self.workspace.as_ref().map(super::tree::TreeModel::root), self.document().and_then(|doc| doc.path.as_deref()));
        let open: Vec<PathBuf> = self.pages.iter().filter_map(|page| if let Page::Document(doc) = page { doc.path.clone() } else { None }).collect();
        let paths = quickopen::merge(&open, &self.documents.lists.recent, &[]);
        let items = path_items(&paths, root.as_deref());
        self.show_overlay("Quick Open", items, Targets::Paths(paths), window, cx);
        let Some(root) = root else { return };
        let (recent, scan_root) = (self.documents.lists.recent.clone(), root.clone());
        let work = cx.background_spawn(async move { notepp_core::files::scan_files(&scan_root, notepp_core::files::INDEX_LIMIT) });
        let task = cx.spawn_in(window, async move |app, cx| {
            let scanned = work.await;
            let result = app.update_in(cx, |app, window, cx| app.finish_scan(&open, &recent, &scanned, &root, window, cx));
            if let Err(error) = result {
                eprintln!("Cannot deliver the Quick Open scan: {error}");
            }
        });
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, _| bench.state.scan = Some(task));
        }
    }

    fn finish_scan(&mut self, open: &[PathBuf], recent: &[PathBuf], scanned: &[PathBuf], root: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let paths = quickopen::merge(open, recent, scanned);
        let items = path_items(&paths, Some(root));
        bench.update(cx, |bench, cx| {
            if let Some(overlay) = &mut bench.state.overlay
                && matches!(overlay.targets, Targets::Paths(_))
            {
                overlay.targets = Targets::Paths(paths);
                overlay.view.update(cx, |view, cx| view.set_items(items, window, cx));
            }
        });
    }

    pub(super) fn open_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.document_rows(cx);
        let items = rows.iter().enumerate().map(|(index, row)| Item::new(row.label(), String::new(), index)).collect();
        let ids = rows.iter().map(|row| row.id).collect();
        self.show_overlay("Windows", items, Targets::Documents(ids), window, cx);
    }

    /// One row per document page, in page order.
    pub(super) fn document_rows(&self, cx: &Context<Self>) -> Vec<DocRow> {
        self.pages
            .iter()
            .filter_map(|page| {
                let Page::Document(doc) = page else { return None };
                let editor = doc.editor.read(cx);
                let name = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into_owned());
                let modified = doc
                    .path
                    .as_ref()
                    .and_then(|path| std::fs::metadata(path).and_then(|meta| meta.modified()).ok())
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |span| span.as_secs());
                Some(DocRow {
                    id: doc.id,
                    name,
                    path: doc.path.clone(),
                    dirty: editor.model.is_dirty(),
                    len: editor.model.len(),
                    modified,
                    hosting: self.hosting_of(doc.id),
                })
            })
            .collect()
    }

    fn hosting_of(&self, id: u64) -> Hosting {
        use crate::application::layout::model::Place;
        match self.layout.place(id) {
            Place::Strip => Hosting::Strip,
            Place::Dock => Hosting::Docked,
            Place::Float => Hosting::Floating,
        }
    }

    /// The command palette: entry ids are command ids.
    pub(in crate::application) fn show_commands(&mut self, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_overlay("Command palette", items, Targets::Commands, window, cx);
    }

    fn show_overlay(&mut self, name: &str, items: Vec<Item>, targets: Targets, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else {
            self.report("The workspace panel is not installed.", cx);
            return;
        };
        let view = match QuickPickView::mount(name.to_owned(), items, VISIBLE, PAGE, window, cx) {
            Ok(view) => view,
            Err(error) => {
                self.report(error, cx);
                return;
            }
        };
        let subscription = cx.subscribe_in(&view, window, |app, _, event, window, cx| app.overlay_event(event, window, cx));
        // After the command finishes: syncing the chrome would otherwise hand the keyboard back to the editor.
        view.update(cx, |view, cx| view.focus(window, cx));
        let focus = view.clone();
        window.defer(cx, move |window, cx| focus.update(cx, |view, cx| view.focus(window, cx)));
        bench.update(cx, |bench, cx| {
            bench.state.scan = None;
            bench.state.overlay = Some(Overlay { view: view.clone(), targets, _subscription: subscription });
            bench.set_overlay(Some(view.into()), cx);
        });
    }

    fn overlay_event(&mut self, event: &QuickPickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let target = match event {
            QuickPickEvent::Activated(index) => {
                self.bench(cx).and_then(|bench| bench.read(cx).state.overlay.as_ref().map(|overlay| (overlay.targets.clone(), *index)))
            }
            QuickPickEvent::Cancelled => None,
        };
        self.close_overlay(window, cx);
        match target {
            Some((Targets::Paths(paths), index)) => match paths.get(index) {
                Some(path) => self.open_paths(vec![path.clone()], window, cx),
                None => self.report("That Quick Open entry is no longer listed.", cx),
            },
            Some((Targets::Documents(ids), index)) => match ids.get(index).and_then(|id| self.document_index(*id)) {
                Some(page) => self.select(page, window, cx),
                None => self.report("That document is no longer open.", cx),
            },
            Some((Targets::Commands, command)) => self.command(command, window, cx),
            None => {}
        }
    }

    /// Window > Sort By: reorder the document tabs by a permutation; no document is copied or reloaded.
    pub(super) fn sort_documents(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some((field, descending)) = windows::sort_command(id) else { return };
        let rows = self.document_rows(cx);
        let order = windows::sorted(&rows, field, descending);
        let active = self.pages.get(self.active).and_then(|page| if let Page::Document(doc) = page { Some(doc.id) } else { None });
        let old = std::mem::take(&mut self.pages);
        let (mut docs, mut others, mut shape) = (Vec::new(), std::collections::VecDeque::new(), Vec::new());
        for page in old {
            shape.push(matches!(page, Page::Document(_)));
            if matches!(page, Page::Document(_)) { docs.push(Some(page)) } else { others.push_back(page) }
        }
        let mut order = order.into_iter();
        for is_doc in shape {
            let next = if is_doc { order.next().and_then(|old| docs.get_mut(old).and_then(Option::take)) } else { others.pop_front() };
            self.pages.extend(next);
        }
        self.pages.extend(docs.into_iter().flatten());
        if let Some(index) = active.and_then(|id| self.document_index(id)) {
            self.active = index;
        }
        self.sync(cx);
    }
}
