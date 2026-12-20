//! The pure rules behind the path, viewer, browser and selection commands: which files run code, which file a selection
//! names, and the text the Copy Path commands put on the clipboard.

use std::path::{Path, PathBuf};

use notepp_core::workspace::PathText;

/// Files that run code when "opened" (programs, scripts, shortcuts, installers).
const RUNNABLE: [&str; 28] = [
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "msi",
    "msp",
    "reg",
    "cpl",
    "jar",
    "msc",
    "appx",
    "msix",
    "application",
    "gadget",
    "url",
    "dll",
];

pub(super) fn runs_code(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| RUNNABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// The places a selection may name, in lookup order: as given, then relative to each of `bases`. Pure: nothing is
/// touched on disk, so the caller can test them on a background thread.
pub(super) fn path_candidates(selection: &str, bases: &[Option<&Path>]) -> Vec<PathBuf> {
    let Some(first) = selection.lines().next().map(|line| line.trim().trim_matches(['"', '\'']).trim()) else { return Vec::new() };
    if first.is_empty() {
        return Vec::new();
    }
    let mut all = vec![PathBuf::from(first)];
    all.extend(bases.iter().flatten().map(|base| base.join(first)));
    all
}

/// What a selection resolved to on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    File(PathBuf),
    Folder(PathBuf),
}

/// The first candidate that exists. A candidate that is simply not there is skipped; any other failure (permission,
/// invalid name, unreachable share) is returned as it is. Blocking (network paths can be slow): call it off the UI thread.
pub(super) fn find_existing(candidates: &[PathBuf]) -> std::io::Result<Option<Found>> {
    for path in candidates {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => return Ok(Some(Found::Folder(path.clone()))),
            Ok(_) => return Ok(Some(Found::File(path.clone()))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}
/// One tab as the path commands see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TabName {
    pub title: String,
    pub path: Option<PathBuf>,
}

/// The text of a Copy Path command for the tab at `active`; `None` when that tab has no file for a command that needs one.
pub(super) fn path_text(kind: PathText, tabs: &[TabName], active: usize) -> Option<String> {
    let current = tabs.get(active)?;
    let display = |path: &Path| path.display().to_string();
    let named = |tab: &TabName| tab.path.as_deref().map_or_else(|| tab.title.clone(), display);
    match kind {
        PathText::FullPath => current.path.as_deref().map(display),
        PathText::FileName => {
            Some(current.path.as_deref().and_then(Path::file_name).map_or_else(|| current.title.clone(), |n| n.to_string_lossy().into_owned()))
        }
        PathText::Directory => current.path.as_deref().and_then(Path::parent).map(display),
        PathText::AllNames => Some(tabs.iter().map(|tab| tab.title.clone()).collect::<Vec<_>>().join("\r\n")),
        PathText::AllPaths => Some(tabs.iter().map(named).collect::<Vec<_>>().join("\r\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(title: &str, path: Option<&str>) -> TabName {
        TabName { title: title.into(), path: path.map(PathBuf::from) }
    }

    #[test]
    fn programs_and_scripts_are_recognised_by_extension_in_any_case() {
        assert!(runs_code(Path::new("C:\\x\\Setup.EXE")) && runs_code(Path::new("run.ps1")));
        assert!(!runs_code(Path::new("notes.txt")) && !runs_code(Path::new("README")));
    }

    #[test]
    fn a_selection_names_a_file_directly_or_beside_a_base_and_ignores_quotes_and_extra_lines() {
        let folder = std::env::temp_dir().join(format!("notepp-targets-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a b.txt"), b"x").unwrap();
        let quoted = "  \"a b.txt\" \nsecond line";
        let found = find_existing(&path_candidates(quoted, &[None, Some(folder.as_path())]));
        assert_eq!(found.unwrap(), Some(Found::File(folder.join("a b.txt"))));
        assert_eq!(find_existing(&path_candidates("missing.txt", &[Some(folder.as_path())])).unwrap(), None);
        assert_eq!(find_existing(&path_candidates(&folder.display().to_string(), &[])).unwrap(), Some(Found::Folder(folder.clone())));
        assert_eq!(path_candidates("  \n", &[Some(folder.as_path())]), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_failure_other_than_not_found_is_reported_not_skipped() {
        let error = find_existing(&[PathBuf::from("bad\0name"), PathBuf::from("also-missing")]).unwrap_err();
        assert_ne!(error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn candidates_are_given_first_then_each_base_without_touching_disk() {
        let base = Path::new("C:\\base");
        let all = path_candidates("'x y'", &[Some(base), None]);
        assert_eq!(all, vec![PathBuf::from("x y"), base.join("x y")]);
    }

    #[test]
    fn path_texts_follow_the_original_rules() {
        let tabs = [tab("Untitled", None), tab("b.txt", Some("C:\\d\\b.txt"))];
        assert_eq!(path_text(PathText::FullPath, &tabs, 0), None);
        assert_eq!(path_text(PathText::FileName, &tabs, 0).as_deref(), Some("Untitled"));
        assert_eq!(path_text(PathText::FileName, &tabs, 1).as_deref(), Some("b.txt"));
        assert_eq!(path_text(PathText::Directory, &tabs, 1).as_deref(), Some("C:\\d"));
        assert_eq!(path_text(PathText::AllNames, &tabs, 1).as_deref(), Some("Untitled\r\nb.txt"));
        assert_eq!(path_text(PathText::AllPaths, &tabs, 0).as_deref(), Some("Untitled\r\nC:\\d\\b.txt"));
        assert_eq!(path_text(PathText::AllNames, &[], 0), None);
    }
}
