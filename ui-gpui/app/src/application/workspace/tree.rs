//! The workspace tree model: exact native paths, bounded lazy listings and the visible rows derived from them.
//! Nothing here reads the disk or knows a toolkit; `loader` fills listings and the panel draws rows.
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Entries shown per folder; the rest are announced by a placeholder row rather than silently dropped.
pub(crate) const MAX_ENTRIES_PER_DIR: usize = 5000;
/// Rows the tree ever produces, however many folders are open.
pub(crate) const MAX_ROWS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Dir,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) entries: Vec<Entry>,
    /// More entries exist than `MAX_ENTRIES_PER_DIR` or the scan bound allowed.
    pub(crate) omitted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Loading,
    Ready(Listing),
    Failed { kind: ErrorKind, text: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    Dir {
        expanded: bool,
    },
    File,
    /// Loading, failure and truncation notices: shown, never activatable.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The exact path of an entry; for a note, the folder it speaks about.
    pub(crate) path: PathBuf,
    pub(crate) depth: usize,
    pub(crate) kind: RowKind,
    pub(crate) label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Toggle {
    Collapsed,
    /// Expanded and the listing is already there.
    Expanded,
    /// Expanded; its folder must now be read.
    Load(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reveal {
    Found(usize),
    /// Listings along the way are still being read.
    Waiting,
    /// Every folder on the way is read and the file is not there.
    Missing,
}

enum Item {
    Entry(PathBuf, Kind, usize),
    Note(PathBuf, String, usize),
}

#[derive(Debug)]
pub(crate) struct TreeModel {
    root: PathBuf,
    slots: HashMap<PathBuf, Slot>,
    expanded: HashSet<PathBuf>,
    reveal: Option<PathBuf>,
}

impl TreeModel {
    /// A tree whose root is open and waiting for its read.
    pub(crate) fn new(root: PathBuf) -> Self {
        let mut slots = HashMap::new();
        slots.insert(root.clone(), Slot::Loading);
        Self { expanded: HashSet::from([root.clone()]), root, slots, reveal: None }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.slots.values().any(|slot| *slot == Slot::Loading)
    }

    /// Open or close a folder of this tree. Failed folders are read again when reopened.
    pub(crate) fn toggle(&mut self, dir: &Path) -> Toggle {
        if self.expanded.remove(dir) {
            return Toggle::Collapsed;
        }
        self.expanded.insert(dir.to_path_buf());
        self.load_if_missing(dir)
    }

    fn load_if_missing(&mut self, dir: &Path) -> Toggle {
        if matches!(self.slots.get(dir), None | Some(Slot::Failed { .. })) {
            self.slots.insert(dir.to_path_buf(), Slot::Loading);
            return Toggle::Load(dir.to_path_buf());
        }
        Toggle::Expanded
    }

    /// Store a finished read; results for folders no longer waiting for one (a refresh intervened) are refused.
    pub(crate) fn set_slot(&mut self, dir: &Path, slot: Slot) -> bool {
        if self.slots.get(dir) != Some(&Slot::Loading) {
            return false;
        }
        self.slots.insert(dir.to_path_buf(), slot);
        true
    }

    /// Forget every listing and read the open folders again.
    pub(crate) fn refresh(&mut self) -> Vec<PathBuf> {
        self.slots.clear();
        let mut open: Vec<_> = self.expanded.iter().cloned().collect();
        open.sort();
        for dir in &open {
            self.slots.insert(dir.clone(), Slot::Loading);
        }
        open
    }

    /// Open the folders from the root down to `file`'s folder; returns those that still need reading.
    /// Only a path under the root can be revealed.
    pub(crate) fn begin_reveal(&mut self, file: &Path) -> Option<Vec<PathBuf>> {
        if !file.starts_with(&self.root) || file == self.root {
            return None;
        }
        let mut dirs: Vec<&Path> = file.ancestors().skip(1).take_while(|dir| dir.starts_with(&self.root)).collect();
        dirs.reverse();
        let mut loads = Vec::new();
        for dir in dirs {
            self.expanded.insert(dir.to_path_buf());
            if let Toggle::Load(path) = self.load_if_missing(dir) {
                loads.push(path);
            }
        }
        self.reveal = Some(file.to_path_buf());
        Some(loads)
    }

    /// Where the pending reveal stands; a found or missing target ends it.
    pub(crate) fn resolve_reveal(&mut self) -> Option<Reveal> {
        let target = self.reveal.clone()?;
        if let Some(index) = self.rows().iter().position(|row| row.path == target && row.kind != RowKind::Note) {
            self.reveal = None;
            return Some(Reveal::Found(index));
        }
        if self.is_loading() {
            return Some(Reveal::Waiting);
        }
        self.reveal = None;
        Some(Reveal::Missing)
    }

    /// The visible rows, depth first, in listing order. Bounded by `MAX_ROWS`.
    pub(crate) fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut stack = vec![Item::Entry(self.root.clone(), Kind::Dir, 0)];
        while let Some(item) = stack.pop() {
            if rows.len() >= MAX_ROWS {
                rows.push(Row { path: self.root.clone(), depth: 0, kind: RowKind::Note, label: format!("More than {MAX_ROWS} rows; collapse some folders.") });
                break;
            }
            match item {
                Item::Note(path, label, depth) => rows.push(Row { path, depth, kind: RowKind::Note, label }),
                Item::Entry(path, Kind::File, depth) => rows.push(Row { label: name(&path), path, depth, kind: RowKind::File }),
                Item::Entry(path, Kind::Dir, depth) => {
                    let expanded = self.expanded.contains(&path);
                    let label = if depth == 0 { path.display().to_string() } else { name(&path) };
                    rows.push(Row { path: path.clone(), depth, kind: RowKind::Dir { expanded }, label });
                    if expanded {
                        self.push_children(&path, depth + 1, &mut stack);
                    }
                }
            }
        }
        rows
    }

    fn push_children(&self, dir: &Path, depth: usize, stack: &mut Vec<Item>) {
        let note = |text: String| Item::Note(dir.to_path_buf(), text, depth);
        match self.slots.get(dir) {
            None | Some(Slot::Loading) => stack.push(note("Loading...".into())),
            Some(Slot::Failed { text, .. }) => stack.push(note(format!("Cannot read this folder: {text}"))),
            Some(Slot::Ready(listing)) => {
                if listing.omitted {
                    stack.push(note("More entries exist but are not shown.".into()));
                }
                stack.extend(listing.entries.iter().rev().map(|e| Item::Entry(e.path.clone(), e.kind, depth)));
            }
        }
    }
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(p: &str) -> Entry {
        Entry { path: PathBuf::from(p), kind: Kind::Dir }
    }
    fn file(p: &str) -> Entry {
        Entry { path: PathBuf::from(p), kind: Kind::File }
    }
    fn ready(entries: Vec<Entry>) -> Slot {
        Slot::Ready(Listing { entries, omitted: false })
    }

    #[test]
    fn a_new_tree_shows_its_root_loading_until_the_read_lands() {
        let mut tree = TreeModel::new("w".into());
        assert_eq!(tree.rows().iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["w", "Loading..."]);
        assert!(tree.set_slot(Path::new("w"), ready(vec![dir("w/a"), file("w/b.txt")])));
        assert_eq!(tree.rows().len(), 3);
        let rows = tree.rows();
        assert_eq!((&rows[2].kind, &rows[2].path), (&RowKind::File, &PathBuf::from("w/b.txt")));
        assert_eq!((&rows[1].kind, &rows[1].path), (&RowKind::Dir { expanded: false }, &PathBuf::from("w/a")));
    }

    #[test]
    fn stale_results_are_refused_and_failures_are_retried_on_reopen() {
        let mut tree = TreeModel::new("w".into());
        assert!(tree.set_slot(Path::new("w"), ready(vec![dir("w/a")])));
        assert!(!tree.set_slot(Path::new("w"), ready(Vec::new())));
        assert_eq!(tree.toggle(Path::new("w/a")), Toggle::Load("w/a".into()));
        assert!(tree.set_slot(Path::new("w/a"), Slot::Failed { kind: ErrorKind::PermissionDenied, text: "denied".into() }));
        assert!(tree.rows().iter().any(|r| r.label.contains("denied") && r.kind == RowKind::Note));
        assert_eq!(tree.toggle(Path::new("w/a")), Toggle::Collapsed);
        assert_eq!(tree.toggle(Path::new("w/a")), Toggle::Load("w/a".into()));
    }

    #[test]
    fn truncated_listings_say_so_and_notes_do_nothing() {
        let mut tree = TreeModel::new("w".into());
        tree.set_slot(Path::new("w"), Slot::Ready(Listing { entries: vec![file("w/a")], omitted: true }));
        assert_eq!(tree.rows()[2].kind, RowKind::Note);
        assert!(tree.rows().get(99).is_none());
    }

    #[test]
    fn exact_paths_distinguish_same_named_files() {
        let mut tree = TreeModel::new("w".into());
        tree.set_slot(Path::new("w"), ready(vec![dir("w/a"), dir("w/b")]));
        tree.toggle(Path::new("w/a"));
        tree.toggle(Path::new("w/b"));
        tree.set_slot(Path::new("w/a"), ready(vec![file("w/a/x.txt")]));
        tree.set_slot(Path::new("w/b"), ready(vec![file("w/b/x.txt")]));
        let opened: Vec<_> = tree.rows().into_iter().filter(|row| row.kind == RowKind::File).map(|row| row.path).collect();
        assert_eq!(opened, [PathBuf::from("w/a/x.txt"), PathBuf::from("w/b/x.txt")]);
    }

    #[test]
    fn reveal_opens_ancestors_and_finds_or_misses_the_file() {
        let mut tree = TreeModel::new("w".into());
        tree.set_slot(Path::new("w"), ready(vec![dir("w/a")]));
        assert_eq!(tree.begin_reveal(Path::new("w/a/x.txt")), Some(vec![PathBuf::from("w/a")]));
        assert_eq!(tree.resolve_reveal(), Some(Reveal::Waiting));
        tree.set_slot(Path::new("w/a"), ready(vec![file("w/a/x.txt")]));
        assert_eq!(tree.resolve_reveal(), Some(Reveal::Found(2)));
        assert_eq!(tree.resolve_reveal(), None);
        assert_eq!(tree.begin_reveal(Path::new("w/a/gone.txt")), Some(Vec::new()));
        assert_eq!(tree.resolve_reveal(), Some(Reveal::Missing));
        assert_eq!(tree.begin_reveal(Path::new("elsewhere/x.txt")), None);
    }

    #[test]
    fn refresh_rereads_only_the_open_folders() {
        let mut tree = TreeModel::new("w".into());
        tree.set_slot(Path::new("w"), ready(vec![dir("w/a"), dir("w/z")]));
        tree.toggle(Path::new("w/a"));
        assert_eq!(tree.refresh(), [PathBuf::from("w"), PathBuf::from("w/a")]);
        assert!(tree.is_loading());
    }

    #[test]
    fn rows_are_bounded() {
        let mut tree = TreeModel::new("w".into());
        let entries = (0..MAX_ROWS + 10).map(|i| file(&format!("w/{i}"))).collect();
        tree.set_slot(Path::new("w"), ready(entries));
        let rows = tree.rows();
        assert_eq!(rows.len(), MAX_ROWS + 1);
        assert_eq!(rows[MAX_ROWS].kind, RowKind::Note);
    }
}
