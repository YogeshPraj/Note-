//! What the Library shows in its tree panel: notes grouped by folder, the header buttons, progress and the empty state.
use super::{ID_LIBRARY_CANCEL, ID_LIBRARY_FOLDER, ID_LIBRARY_REFRESH, LibraryEvent, LibraryView, Row};
use gpui_kit::{Context, Entity, SharedString, Window, component::IconName};
use notepp_core::{keymap::KeyMap, registry};
use notepp_ui_gpui::{
    GpuiContext,
    contract::{
        control::Callback,
        error::{Result, UiError},
    },
    tree_panel::{HeaderAction, NodeKind, TreeNode, TreePanel, TreePanelEvent},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::Ordering,
};

pub(super) fn label(id: usize, keys: &KeyMap) -> String {
    let Some(spec) = registry::spec(id) else { return String::new() };
    let text = spec.menu.replace('&', "");
    let shortcut = keys.shown(id).unwrap_or(spec.shortcut);
    if shortcut.is_empty() { text } else { format!("{text} ({shortcut})") }
}

/// The notes of one folder and its subfolders, by name.
#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a OsStr, Folder<'a>>,
    notes: Vec<&'a Row>,
}

fn group(rows: &[Row]) -> Folder<'_> {
    let mut root = Folder::default();
    for row in rows {
        let parent = row.relative.parent().into_iter().flat_map(Path::components);
        let folder = parent.fold(&mut root, |folder, part| folder.folders.entry(part.as_os_str()).or_default());
        folder.notes.push(row);
    }
    root
}

fn nodes(folder: &Folder<'_>, at: &Path, collapsed: &HashSet<SharedString>, paths: &mut HashMap<SharedString, PathBuf>) -> Vec<TreeNode> {
    let mut found = Vec::new();
    for (name, inner) in &folder.folders {
        let path = at.join(name);
        let id = TreeNode::path_id(&path);
        let mut node = TreeNode::new(id.clone(), name.to_string_lossy().into_owned(), NodeKind::Folder { expanded: !collapsed.contains(&id) });
        node.children = nodes(inner, &path, collapsed, paths);
        paths.insert(id, path);
        found.push(node);
    }
    for row in &folder.notes {
        let id = TreeNode::path_id(&row.path);
        let mut node = TreeNode::new(id.clone(), row.title.clone(), NodeKind::Item);
        node.tags = row.tags.iter().map(|tag| format!("#{tag}").into()).collect();
        paths.insert(id, row.path.clone());
        found.push(node);
    }
    found
}

impl LibraryView {
    pub(super) fn panel_event(&mut self, _: &Entity<TreePanel>, event: &TreePanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TreePanelEvent::Activate(id) => self.open(Some(id), cx),
            TreePanelEvent::Expanded(id) => {
                self.collapsed.remove(id);
            }
            TreePanelEvent::Collapsed(id) => {
                self.collapsed.insert(id.clone());
            }
            TreePanelEvent::Query(_) => self.start(false, window, cx),
            TreePanelEvent::Action(key) => {
                if let Ok(id) = key.parse() {
                    self.command(id, window, cx);
                }
            }
            TreePanelEvent::Close => cx.emit(LibraryEvent::Close),
        }
    }

    fn action(&self, id: usize, icon: IconName) -> HeaderAction {
        HeaderAction { key: id.to_string().into(), icon, tooltip: label(id, &self.keys).into() }
    }

    /// Show the header, progress and empty state; the rows follow with [`Self::publish`].
    pub(super) fn publish_status(&self, cx: &mut Context<Self>) {
        let busy = self.jobs.active().cloned();
        let actions = if busy.is_some() {
            vec![self.action(ID_LIBRARY_CANCEL, IconName::CircleX)]
        } else {
            let refresh = self.root.as_ref().map(|_| self.action(ID_LIBRARY_REFRESH, IconName::RefreshCw));
            [Some(self.action(ID_LIBRARY_FOLDER, IconName::FolderOpen)), refresh].into_iter().flatten().collect()
        };
        let title = self
            .root
            .as_ref()
            .and_then(|root| root.file_name())
            .map_or_else(|| "Personal Library".to_owned(), |name| format!("Library: {}", name.to_string_lossy()));
        let message = match &busy {
            Some(progress) => {
                Some(format!("{} {} entries, {} notes", self.status, progress.entries.load(Ordering::Relaxed), progress.notes.load(Ordering::Relaxed)))
            }
            None => self.root.as_ref().map(|_| self.status.clone()).filter(|status| !status.is_empty()),
        };
        let choose = Some(self.action(ID_LIBRARY_FOLDER, IconName::FolderOpen));
        let (empty, offer) = if self.root.is_none() {
            ("Choose a folder of Markdown notes to browse and search them here.", choose)
        } else if busy.is_some() {
            ("Reading notes…", None)
        } else if !self.panel.read(cx).query(cx).trim().is_empty() {
            ("No notes match. Every word must appear, and #tags match exactly.", None)
        } else {
            ("No Markdown notes here.", choose)
        };
        self.panel.update(cx, |panel, cx| {
            panel.set_title(title, cx);
            panel.set_actions(actions, cx);
            panel.set_message(message.map(SharedString::from), cx);
            panel.set_empty(empty, offer, cx);
        });
    }

    pub(super) fn publish(&mut self, cx: &mut Context<Self>) {
        let mut paths = HashMap::new();
        let root = self.snapshot.as_ref().map_or_else(PathBuf::new, |snapshot| snapshot.root().to_path_buf());
        let nodes = nodes(&group(&self.rows), &root, &self.collapsed, &mut paths);
        self.paths = paths;
        self.panel.update(cx, |panel, cx| panel.set_nodes(&nodes, cx));
        self.publish_status(cx);
    }

    pub(super) fn bridge<T: 'static>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, T, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
    ) -> Result<Callback<T>> {
        let weak = cx.entity().downgrade();
        self.owner.callback(
            &GpuiContext { window, app: cx },
            move |event, context| {
                weak.update(context.app, |view, cx| {
                    if let Err(error) = action(view, event, context.window, cx) {
                        view.fail(error, cx);
                    }
                })
                .map_err(|_| UiError::Detached)
            },
            Rc::new(|error| eprintln!("Library callback: {error}")),
        )
    }
}

impl gpui_kit::Render for LibraryView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        self.panel.clone()
    }
}
