//! The workspace tree pane: the shared tree panel showing the exact rows the tree model produces.
use super::{
    bench::Workbench,
    pane::{Event, TreePane},
    tree::{Row, RowKind},
};
use gpui_kit::{AppContext as _, Context, Entity, SharedString, Subscription, Window, component::IconName};
use notepp_ui_gpui::tree_panel::{HeaderAction, NodeKind, TreeNode, TreePanel, TreePanelEvent};
use std::{collections::HashMap, path::PathBuf};

impl Workbench {
    pub(super) fn tree_panel(window: &mut Window, cx: &mut Context<Self>) -> (Entity<TreePanel>, Subscription) {
        let panel = cx.new(|cx| {
            let mut panel = TreePanel::new("workspace-tree", "Folder", None, window, cx);
            panel.set_actions(vec![HeaderAction { key: "refresh".into(), icon: IconName::RefreshCw, tooltip: "Refresh".into() }], cx);
            panel
        });
        let subscription = cx.subscribe(&panel, |bench, _, event, cx| bench.tree_event(event, cx));
        (panel, subscription)
    }

    fn tree_event(&mut self, event: &TreePanelEvent, cx: &mut Context<Self>) {
        let path = |id: &SharedString| self.tree_paths.get(id).cloned();
        let event = match event {
            TreePanelEvent::Activate(id) => path(id).map(Event::Open),
            // Kit has already flipped its own row; the model follows and the rows it then produces agree.
            TreePanelEvent::Expanded(id) | TreePanelEvent::Collapsed(id) => path(id).map(Event::Toggle),
            TreePanelEvent::Action(_) => Some(Event::Refresh),
            TreePanelEvent::Close => Some(Event::CloseTree),
            TreePanelEvent::Query(_) => None,
        };
        if let Some(event) = event {
            cx.emit(event);
        }
    }

    pub(crate) fn set_tree(&mut self, tree: Option<TreePane>, cx: &mut Context<Self>) {
        if let Some(pane) = &tree {
            let mut paths = HashMap::new();
            let nodes = TreeNode::nest(pane.rows.iter().map(|row| (row.depth, node(row, &mut paths))));
            self.tree_paths = paths;
            let title = pane.title.clone();
            self.tree_panel.update(cx, |panel, cx| {
                panel.set_title(title, cx);
                panel.set_nodes(&nodes, cx);
            });
        }
        self.tree = tree;
        cx.notify();
    }

    pub(crate) fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.tree.as_ref().and_then(|pane| pane.rows.get(row)).map(|row| TreeNode::path_id(&row.path)) {
            self.tree_panel.update(cx, |panel, cx| panel.reveal(&id, cx));
        }
    }
}

fn node(row: &Row, paths: &mut HashMap<SharedString, PathBuf>) -> TreeNode {
    let (id, kind) = match row.kind {
        RowKind::Dir { expanded } => (TreeNode::path_id(&row.path), NodeKind::Folder { expanded }),
        RowKind::File => (TreeNode::path_id(&row.path), NodeKind::Item),
        RowKind::Note => (format!("{}#{}", TreeNode::path_id(&row.path), row.label).into(), NodeKind::Notice),
    };
    paths.insert(id.clone(), row.path.clone());
    TreeNode::new(id, row.label.clone(), kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_become_nested_nodes_whose_ids_lead_back_to_exact_paths() {
        let row = |path: &str, depth, kind| Row { path: PathBuf::from(path), depth, kind, label: path.rsplit('/').next().unwrap_or(path).to_owned() };
        let rows = [row("r", 0, RowKind::Dir { expanded: true }), row("r/a.md", 1, RowKind::File), row("r", 1, RowKind::Note)];
        let mut paths = HashMap::new();
        let nodes = TreeNode::nest(rows.iter().map(|row| (row.depth, node(row, &mut paths))));
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].children.len(), 2);
        assert_eq!(nodes[0].children[1].kind, NodeKind::Notice);
        assert_ne!(nodes[0].id, nodes[0].children[1].id);
        assert_eq!(paths.get(&nodes[0].children[0].id), Some(&PathBuf::from("r/a.md")));
    }
}
