//! Window > Windows: the document list, its numbered activation commands and its sort orders. Rows describe documents by
//! identity; reordering is a permutation applied by the owner of the pages, never a copy of any document.
use notepp_core::{
    commands::{ID_WINDOW_DOC_BASE, ID_WINDOW_SORT_BASE},
    main_menu::SORTS,
    workspace::{SortField, SortKeys, sort_order},
};
use std::path::PathBuf;

/// Tabs reachable by the numbered window commands.
pub(crate) const NUMBERED: usize = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocRow {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) len: usize,
    /// Seconds since the epoch of the file's last change; 0 without a file.
    pub(crate) modified: u64,
    pub(crate) hosting: Hosting,
}

/// Where a document is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hosting {
    Strip,
    Docked,
    Floating,
}

impl DocRow {
    /// The one-line text of the selector: dirty mark, name, where it is shown and its folder.
    pub(crate) fn label(&self) -> String {
        let place = match self.hosting {
            Hosting::Strip => "",
            Hosting::Docked => " [docked]",
            Hosting::Floating => " [window]",
        };
        let folder = self.path.as_ref().and_then(|path| path.parent()).map_or_else(String::new, |dir| format!("  {}", dir.display()));
        format!("{}{}{place}{folder}", if self.dirty { "*" } else { "" }, self.name)
    }

    fn keys(&self) -> SortKeys {
        let kind = self.path.as_ref().and_then(|path| path.extension()).map_or_else(|| "txt".to_owned(), |ext| ext.to_string_lossy().to_lowercase());
        SortKeys {
            name: self.name.clone(),
            path: self.path.as_ref().map_or_else(String::new, |path| path.display().to_string()),
            kind,
            len: self.len,
            modified: self.modified,
        }
    }
}

/// The new order of the rows, as indices of the old order; ties fall back to the full path.
pub(crate) fn sorted(rows: &[DocRow], field: SortField, descending: bool) -> Vec<usize> {
    let keys: Vec<SortKeys> = rows.iter().map(DocRow::keys).collect();
    sort_order(&keys, field, descending)
}

/// The sort a Window > Sort By command asks for.
pub(crate) fn sort_command(id: usize) -> Option<(SortField, bool)> {
    id.checked_sub(ID_WINDOW_SORT_BASE).and_then(|n| SORTS.get(n)).map(|&(_, field, descending)| (field, descending))
}

/// The tab position a numbered window command (Window > 1..9) activates.
pub(crate) fn numbered_command(id: usize) -> Option<usize> {
    id.checked_sub(ID_WINDOW_DOC_BASE).filter(|n| *n < NUMBERED)
}

/// Every command id of this module's feature that is not a plain constant.
pub(crate) fn is_window_command(id: usize) -> bool {
    sort_command(id).is_some() || numbered_command(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, name: &str, path: Option<&str>, dirty: bool, len: usize) -> DocRow {
        DocRow { id, name: name.into(), path: path.map(PathBuf::from), dirty, len, modified: 0, hosting: Hosting::Strip }
    }

    #[test]
    fn labels_show_dirty_hosting_and_folder() {
        let mut r = row(1, "a.rs", Some("w/src/a.rs"), true, 3);
        r.hosting = Hosting::Floating;
        assert!(r.label().starts_with("*a.rs [window]"));
        assert!(r.label().ends_with("src"));
        assert_eq!(row(2, "Untitled 2", None, false, 0).label(), "Untitled 2");
    }

    #[test]
    fn sorting_is_a_permutation_and_descending_reverses_it() {
        let rows = [row(1, "b", Some("x/b"), false, 5), row(2, "A", Some("x/A"), false, 9), row(3, "c", None, false, 1)];
        assert_eq!(sorted(&rows, SortField::Name, false), [1, 0, 2]);
        assert_eq!(sorted(&rows, SortField::Name, true), [2, 0, 1]);
        assert_eq!(sorted(&rows, SortField::Length, false), [2, 0, 1]);
    }

    #[test]
    fn command_ranges_map_to_their_targets_and_nothing_else() {
        assert_eq!(numbered_command(ID_WINDOW_DOC_BASE), Some(0));
        assert_eq!(numbered_command(ID_WINDOW_DOC_BASE + NUMBERED), None);
        assert_eq!(sort_command(ID_WINDOW_SORT_BASE + 1), Some((SortField::Name, true)));
        assert_eq!(sort_command(ID_WINDOW_SORT_BASE + SORTS.len()), None);
        assert!(!is_window_command(1));
        assert_eq!(sort_command(0), None);
    }
}
