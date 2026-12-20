//! Quick Open candidates: open documents first, then recent files, then the files found under the project folder.
//! Every candidate keeps its exact path; the list shown to the user is only a rendering of it.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Most candidates offered, however long the recent list and the scan are.
pub(crate) const MAX_CANDIDATES: usize = notepp_core::files::INDEX_LIMIT + 256;

/// Merge the sources in priority order without duplicates (exact path equality).
pub(crate) fn merge(open: &[PathBuf], recent: &[PathBuf], scanned: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    open.iter().chain(recent).chain(scanned).filter(|path| seen.insert(path.as_path())).take(MAX_CANDIDATES).cloned().collect()
}

/// The folder Quick Open scans: the workspace folder, else the project root of the active document's folder.
pub(crate) fn scan_root(workspace: Option<&Path>, active: Option<&Path>) -> Option<PathBuf> {
    workspace.map(Path::to_path_buf).or_else(|| active.and_then(Path::parent).map(notepp_core::files::project_root))
}

/// The file name and the folder (relative to `root` when it lies under it) shown for a candidate.
pub(crate) fn describe(path: &Path, root: Option<&Path>) -> (String, String) {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let folder = path.parent().map(|dir| root.and_then(|r| dir.strip_prefix(r).ok()).unwrap_or(dir)).map_or_else(String::new, |d| d.display().to_string());
    (name, folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn open_documents_win_and_duplicates_collapse() {
        let merged = merge(&paths(&["a", "b"]), &paths(&["b", "c"]), &paths(&["c", "d", "a"]));
        assert_eq!(merged, paths(&["a", "b", "c", "d"]));
    }

    #[test]
    fn the_candidate_list_is_bounded() {
        let scanned: Vec<PathBuf> = (0..MAX_CANDIDATES + 50).map(|i| PathBuf::from(i.to_string())).collect();
        assert_eq!(merge(&[], &[], &scanned).len(), MAX_CANDIDATES);
    }

    #[test]
    fn the_workspace_folder_beats_the_project_root() {
        assert_eq!(scan_root(Some(Path::new("ws")), Some(Path::new("x/y.txt"))), Some(PathBuf::from("ws")));
        assert_eq!(scan_root(None, None), None);
    }

    #[test]
    fn folders_are_shown_relative_to_the_root_when_possible() {
        assert_eq!(describe(Path::new("r/src/a.rs"), Some(Path::new("r"))), ("a.rs".into(), "src".into()));
        assert_eq!(describe(Path::new("o/a.rs"), Some(Path::new("r"))).1, "o");
    }
}
