//! What a tree panel shows: plain nodes the owner builds, turned into Kit tree items with the facts each row draws.
use gpui::{SharedString, component::tree::TreeItem};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Folder {
        expanded: bool,
    },
    /// A row that opens something.
    Item,
    /// Loading, failure and truncation notices: shown, never activatable.
    Notice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    /// Unique within the panel and stable across updates, so the selection survives them.
    pub id: SharedString,
    pub label: SharedString,
    pub kind: NodeKind,
    pub tags: Vec<SharedString>,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, kind: NodeKind) -> Self {
        Self { id: id.into(), label: label.into(), kind, tags: Vec::new(), children: Vec::new() }
    }

    /// An id for a node standing for `path`. Debug formatting escapes what a lossy string would merge, so the id is as
    /// exact as the path.
    #[allow(clippy::unnecessary_debug_formatting)]
    pub fn path_id(path: &std::path::Path) -> SharedString {
        format!("{path:?}").into()
    }

    /// Nest rows listed depth-first with their depth, as a flat tree model produces them.
    pub fn nest(rows: impl IntoIterator<Item = (usize, Self)>) -> Vec<Self> {
        let mut roots = Vec::new();
        let mut open: Vec<(usize, Self)> = Vec::new();
        for (depth, node) in rows {
            close_to(&mut open, &mut roots, depth);
            open.push((depth, node));
        }
        close_to(&mut open, &mut roots, 0);
        roots
    }
}

/// Close every open node at `depth` or deeper, attaching each to its parent or to the roots.
fn close_to(open: &mut Vec<(usize, TreeNode)>, roots: &mut Vec<TreeNode>, depth: usize) {
    while open.last().is_some_and(|(at, _)| *at >= depth) {
        let Some((_, node)) = open.pop() else { break };
        match open.last_mut() {
            Some((_, parent)) => parent.children.push(node),
            None => roots.push(node),
        }
    }
}

/// What a row draws besides its label.
#[derive(Clone, Debug)]
pub(super) struct Facts {
    pub(super) kind: NodeKind,
    pub(super) tags: Vec<SharedString>,
}

pub(super) fn items(nodes: &[TreeNode], facts: &mut HashMap<SharedString, Facts>) -> Vec<TreeItem> {
    nodes
        .iter()
        .map(|node| {
            facts.insert(node.id.clone(), Facts { kind: node.kind, tags: node.tags.clone() });
            let item = TreeItem::new(node.id.clone(), node.label.clone()).children(items(&node.children, facts));
            match node.kind {
                NodeKind::Folder { expanded } => item.folder(true).expanded(expanded),
                NodeKind::Item => item,
                NodeKind::Notice => item.disabled(true),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> TreeNode {
        TreeNode::new(id, id, NodeKind::Item)
    }

    #[test]
    fn depth_first_rows_nest_under_the_nearest_shallower_row() {
        let roots = TreeNode::nest([(0, node("a")), (1, node("a/b")), (2, node("a/b/c")), (1, node("a/d")), (0, node("e"))]);
        assert_eq!(roots.iter().map(|n| n.id.as_ref()).collect::<Vec<_>>(), ["a", "e"]);
        assert_eq!(roots[0].children.iter().map(|n| n.id.as_ref()).collect::<Vec<_>>(), ["a/b", "a/d"]);
        assert_eq!(roots[0].children[0].children[0].id.as_ref(), "a/b/c");
        assert_eq!(TreeNode::nest([]), Vec::<TreeNode>::new());
    }
}
