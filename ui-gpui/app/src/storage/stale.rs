//! Recovery of sessions left by crashed extra instances. A child folder is claimed with its lease, read, and merged into the
//! primary snapshot inside the 8 MiB / 64 KiB / 64 MiB budgets; it is deleted only after the merged checkpoint was written, so
//! a failure at any step leaves the child's files recoverable.
use super::{Document, Lists, Snapshot, restore, validate_snapshot};
use crate::platform::launch::{PrivateDir, adopt, recoverable};
use std::path::{Path, PathBuf};

const SESSION_FILES: [&str; 2] = [super::SESSION_FILE, "gpui-session.json.bak"];

/// Result of merging: the snapshot to restore, the leases of children that are now part of it, and what was left behind.
#[derive(Debug)]
pub(crate) struct Merged<L> {
    pub(crate) snapshot: Option<Snapshot>,
    pub(crate) leases: Vec<L>,
    pub(crate) notes: Vec<String>,
}

/// Claim and read every unclaimed crashed child of `profile` (never `own`). Unreadable ones stay untouched and are reported.
pub(crate) fn claim_stale(profile: &Path, own: &Path) -> (Vec<(PrivateDir, Snapshot)>, Vec<String>) {
    let (mut claimed, mut notes) = (Vec::new(), Vec::new());
    let dirs = match recoverable(profile) {
        Ok(dirs) => dirs,
        Err(error) => return (claimed, vec![format!("Extra-instance sessions could not be checked: {error}")]),
    };
    for dir in dirs.into_iter().filter(|dir| dir != own) {
        match adopt(&dir) {
            Ok(Some(lease)) => match restore(&dir) {
                Ok(Some(snapshot)) => claimed.push((lease, snapshot)),
                Ok(None) => {}
                Err(error) => notes.push(format!("{} was left untouched: {error}", dir.display())),
            },
            Ok(None) => {}
            Err(error) => notes.push(format!("{} could not be claimed: {error}", dir.display())),
        }
    }
    (claimed, notes)
}

/// Append each child's tabs (with fresh identities) to `primary`. A child that would break a budget is skipped whole and
/// its lease dropped so it stays recoverable; lists and the active tab are never taken from a child.
pub(crate) fn merge_stale<L>(primary: Option<Snapshot>, children: Vec<(L, Snapshot)>) -> Merged<L> {
    let (mut leases, mut notes) = (Vec::new(), Vec::new());
    let mut base = primary;
    for (lease, child) in children {
        if child.documents.is_empty() && child.media.is_empty() {
            leases.push(lease);
            continue;
        }
        let mut merged = base.take().unwrap_or_else(|| Snapshot {
            documents: Vec::new(),
            active: 0,
            lists: Lists::default(),
            media: Vec::new(),
            media_identity: Vec::new(),
            next_identity: 0,
        });
        let (documents, media) = (merged.documents.len(), merged.media.len());
        merged.media_identity.resize(media, 0);
        merged.documents.extend(child.documents.into_iter().map(|document| Document { identity: 0, ..document }));
        merged.media.extend(child.media);
        merged.media_identity.resize(merged.media.len(), 0);
        merged.next_identity = merged.next_identity.max(child.next_identity);
        match validate_snapshot(&merged) {
            Ok(()) => leases.push(lease),
            Err(error) => {
                merged.documents.truncate(documents);
                merged.media.truncate(media);
                merged.media_identity.truncate(media);
                notes.push(format!("An unfinished extra-instance session was not recovered and stays on disk: {error}"));
            }
        }
        base = Some(merged);
    }
    let mut snapshot = base.filter(|snapshot| !snapshot.documents.is_empty() || !snapshot.media.is_empty());
    if let Some(snapshot) = &mut snapshot {
        drop_redundant(snapshot);
    }
    Merged { snapshot, leases, notes }
}

/// Drop clean tabs whose file an earlier tab already shows, as merged sessions of crashed instances produce. A tab with
/// unsaved text is always kept. The active tab stays on the same file.
fn drop_redundant(snapshot: &mut Snapshot) {
    let active_path = snapshot.documents.get(snapshot.active).and_then(|document| document.path.clone());
    let mut kept: Vec<(usize, Document)> = Vec::new();
    for (index, document) in std::mem::take(&mut snapshot.documents).into_iter().enumerate() {
        let shown = document.path.as_ref().is_some_and(|path| kept.iter().any(|(_, other)| other.path.as_ref() == Some(path)));
        if !shown || document.dirty {
            kept.push((index, document));
        }
    }
    // A dropped active copy hands over to the tab that kept its file.
    snapshot.active = kept
        .iter()
        .position(|(index, _)| *index == snapshot.active)
        .or_else(|| kept.iter().position(|(_, document)| document.path.is_some() && document.path == active_path))
        .unwrap_or(0);
    snapshot.documents = kept.into_iter().map(|(_, document)| document).collect();
}

/// Delete the session files of merged children, after the merged checkpoint is safely written. Browser state is kept.
pub(crate) fn discard_stale(dirs: &[PathBuf]) -> Vec<String> {
    let mut notes = Vec::new();
    for dir in dirs {
        for name in SESSION_FILES {
            match std::fs::remove_file(dir.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => notes.push(format!("{} could not be cleaned: {error}", dir.join(name).display())),
            }
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::storage::TabMeta;

    /// Valid filler of about `size` bytes: short lines, so only the aggregate budget can be exceeded.
    fn filler(size: usize) -> String {
        format!("{}\n", "x".repeat(1023)).repeat(size / 1024)
    }

    fn snapshot(texts: &[&str], size: usize) -> Snapshot {
        let documents = texts
            .iter()
            .map(|text| Document {
                path: None,
                text: if size == 0 { (*text).to_owned() } else { format!("{text}\n{}", filler(size)) },
                encoding: "utf8".into(),
                dirty: true,
                baseline: None,
                meta: TabMeta::default(),
                identity: 9,
            })
            .collect();
        Snapshot { documents, active: 0, lists: Lists::default(), media: Vec::new(), media_identity: Vec::new(), next_identity: 0 }
    }

    #[test]
    fn child_tabs_are_appended_with_fresh_identities_after_the_primary_ones() {
        let merged = merge_stale(Some(snapshot(&["a"], 0)), vec![(1, snapshot(&["b", "c"], 0))]);
        let result = merged.snapshot.unwrap();
        assert_eq!(result.documents.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(result.documents[1..].iter().all(|d| d.identity == 0));
        assert_eq!(merged.leases, [1]);
    }

    #[test]
    fn a_child_over_budget_is_skipped_whole_and_its_lease_is_not_kept() {
        let big = 8 * 1024 * 1024 - 1;
        let child = |label| snapshot(&[label; 1], 0);
        let mut primary = snapshot(&["p"; 1], 0);
        primary.documents = (0..7).map(|_| snapshot(&["p"], big).documents.remove(0)).collect();
        let merged = merge_stale(Some(primary), vec![(1, child("ok")), (2, snapshot(&["huge"; 3], big))]);
        assert_eq!(merged.leases, [1]);
        assert_eq!(merged.snapshot.unwrap().documents.len(), 8);
        assert_eq!(merged.notes.len(), 1);
    }

    #[test]
    fn clean_copies_of_one_file_collapse_but_edited_copies_stay() {
        let mut primary = snapshot(&["a", "b", "c", "d"], 0);
        for (document, (path, dirty)) in primary.documents.iter_mut().zip([("x", false), ("y", false), ("x", false), ("x", true)]) {
            document.path = Some(PathBuf::from(path));
            document.dirty = dirty;
        }
        primary.active = 2;
        let result = merge_stale::<u8>(Some(primary), Vec::new()).snapshot.unwrap();
        assert_eq!(result.documents.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["a", "b", "d"]);
        assert_eq!(result.active, 0);
    }

    #[test]
    fn discarding_removes_only_session_files() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("storage-test-data").join(format!("stale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["gpui-session.json", "gpui-session.json.bak", "browser.dat"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(discard_stale(std::slice::from_ref(&dir)), Vec::<String>::new());
        assert!(!dir.join("gpui-session.json").exists() && dir.join("browser.dat").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
