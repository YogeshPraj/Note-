//! The application side of the workspace tree: choosing a folder, lazy bounded reads, expand/collapse, refresh, reveal.
use super::{
    bench::Workbench,
    host::Load,
    loader::{self, WorkspaceError},
    pane::{Event, TreePane},
    tree::{Listing, Reveal, Slot, Toggle, TreeModel},
};
use crate::application::{Application, Page};
use gpui_kit::{AnyView, AppContext as _, Context, Entity, Window};
use notepp_ui_gpui::contract::dialog::{Request, Response};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

fn page_view(page: &Page) -> AnyView {
    match page {
        Page::Document(doc) => doc.editor.clone().into(),
        Page::Media(view) => view.clone().into(),
        Page::Library(view) => view.clone().into(),
        Page::Preferences(view) => view.clone().into(),
        Page::Palette(view) => view.clone().into(),
        Page::Compare(view) => view.clone().into(),
    }
}

impl Application {
    /// Create the workbench and make it the chrome content. Call once at start-up, before the first `sync`.
    pub(in crate::application) fn workbench_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.is_some() {
            return;
        }
        let bench = cx.new(Workbench::new);
        self.workbench = Some(bench.clone());
        let subscription = cx.subscribe_in(&bench, window, Self::workbench_event);
        self.subscriptions.push(subscription);
        self.chrome.update(cx, |chrome, cx| chrome.set_content(bench, cx));
    }

    pub(in crate::application) fn bench(&self, _: &gpui_kit::App) -> Option<Entity<Workbench>> {
        self.workbench.clone()
    }

    /// Show the active page in the workbench's main pane. False when no workbench is installed (the caller then sets the
    /// page as chrome content itself).
    pub(in crate::application) fn workbench_show(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(bench) = self.bench(cx) else { return false };
        self.layout_reconcile(cx);
        let main = self.main_index(cx);
        let view = main.and_then(|index| self.pages.get(index)).map(page_view);
        let main_doc = main.and_then(|index| match self.pages.get(index) {
            Some(Page::Document(doc)) => Some(doc.id),
            _ => None,
        });
        let heading = main.and_then(|index| self.main_heading(index, cx));
        let dock = self.dock_view(cx);
        bench.update(cx, |bench, cx| {
            bench.remember_main(main_doc);
            bench.set_main(view, heading, cx);
            bench.set_dock(dock, cx);
        });
        self.float_titles(cx);
        self.refresh_side(cx);
        self.layout_autosave(cx);
        self.chrome.update(cx, |chrome, cx| chrome.set_content(bench, cx));
        true
    }
    fn workbench_event(&mut self, _: &Entity<Workbench>, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Open(path) => self.open_paths(vec![path.clone()], window, cx),
            Event::Toggle(path) => self.toggle_folder(path, cx),
            Event::Refresh => self.refresh_tree(cx),
            Event::CloseTree => self.close_workspace(cx),
            Event::Side(target) => self.side_activated(*target, window, cx),
            Event::CloseSide => self.close_side(cx),
            Event::SideDelete(target) => self.side_deleted(*target, cx),
            Event::Share(share) => self.layout.set_share(*share),
            Event::DockBack => self.dock_back(window, cx),
            Event::Pane(pane) => self.pane_pressed(*pane, window, cx),
        }
    }

    pub(super) fn choose_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.present(
            Request::Folder { title: "Open Folder as Workspace".into() },
            |app, result, _, cx| match result {
                Ok(Response::Folder(Some(root))) => app.set_workspace(root, cx),
                Ok(Response::Folder(None)) => {}
                Ok(_) => app.report("Unexpected response from the folder picker.", cx),
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    pub(in crate::application) fn set_workspace(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else {
            self.report("The workspace panel is not installed.", cx);
            return;
        };
        bench.update(cx, |bench, _| {
            bench.state.loads.clear();
            bench.state.tree_hidden = false;
        });
        self.message = format!("Workspace: {}", root.display());
        self.workspace = Some(TreeModel::new(root.clone()));
        self.start_load(root, cx);
        self.sync_tree(cx);
        self.sync(cx);
    }

    pub(super) fn close_workspace(&mut self, cx: &mut Context<Self>) {
        self.workspace = None;
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, _| bench.state.loads.clear());
        }
        self.sync_tree(cx);
        self.report("Workspace closed.", cx);
    }

    /// Show or hide the tree without forgetting what it has read.
    pub(super) fn toggle_tree(&mut self, cx: &mut Context<Self>) {
        let (Some(bench), Some(_)) = (self.bench(cx), &self.workspace) else {
            self.report("Open a folder as workspace first.", cx);
            return;
        };
        bench.update(cx, |bench, _| bench.state.tree_hidden = !bench.state.tree_hidden);
        self.sync_tree(cx);
    }

    pub(super) fn toggle_folder(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.workspace else { return };
        if let Toggle::Load(path) = tree.toggle(dir) {
            self.start_load(path, cx);
        }
        self.sync_tree(cx);
    }

    pub(super) fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.workspace else { return };
        for dir in tree.refresh() {
            self.start_load(dir, cx);
        }
        self.sync_tree(cx);
    }

    /// Expand to the active document's file and select its row.
    pub(super) fn reveal_in_tree(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.document().and_then(|doc| doc.path.clone()) else {
            self.report("Save the file first.", cx);
            return;
        };
        let Some(tree) = &mut self.workspace else {
            self.report("Open a folder as workspace first.", cx);
            return;
        };
        let Some(loads) = tree.begin_reveal(&path) else {
            self.report("The file is not inside the workspace folder.", cx);
            return;
        };
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, _| bench.state.tree_hidden = false);
        }
        for dir in loads {
            self.start_load(dir, cx);
        }
        self.tree_changed(cx);
    }

    /// Read one folder off the UI thread. A newer read of the same folder cancels this one.
    fn start_load(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let (path, flag) = (dir.clone(), cancel.clone());
        let work = cx.background_spawn(async move { loader::list_dir(&path, &flag) });
        let target = dir.clone();
        let task = cx.spawn(async move |app, cx| {
            let result = work.await;
            if let Err(error) = app.update(cx, |app, cx| app.finish_load(&target, result, cx)) {
                eprintln!("Cannot deliver a folder listing: {error}");
            }
        });
        bench.update(cx, |bench, _| {
            bench.state.loads.insert(dir, Load { cancel, _task: task });
        });
    }

    fn finish_load(&mut self, dir: &Path, result: Result<Listing, WorkspaceError>, cx: &mut Context<Self>) {
        let slot = match result {
            Ok(listing) => Some(Slot::Ready(listing)),
            Err(error) => error.into_slot(),
        };
        let (Some(tree), Some(slot)) = (&mut self.workspace, slot) else { return };
        if tree.set_slot(dir, slot) {
            self.tree_changed(cx);
        }
    }

    fn tree_changed(&mut self, cx: &mut Context<Self>) {
        let reveal = self.workspace.as_mut().and_then(TreeModel::resolve_reveal);
        self.sync_tree(cx);
        match (reveal, self.bench(cx)) {
            (Some(Reveal::Found(row)), Some(bench)) => bench.update(cx, |bench, cx| bench.scroll_to_row(row, cx)),
            (Some(Reveal::Missing), _) => self.report("The file was not found in the workspace tree.", cx),
            _ => {}
        }
    }

    pub(super) fn sync_tree(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let hidden = bench.read(cx).state.tree_hidden;
        let pane = self.workspace.as_ref().filter(|_| !hidden).map(|tree| TreePane {
            title: tree.root().file_name().map_or_else(|| tree.root().display().to_string(), |name| name.to_string_lossy().into_owned()),
            rows: Rc::new(tree.rows()),
        });
        bench.update(cx, |bench, cx| bench.set_tree(pane, cx));
    }
}
