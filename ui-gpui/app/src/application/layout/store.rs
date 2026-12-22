//! Persisted layout: dock, floating windows, window place and the workspace folder, in `layout.json` of the profile.
//! Documents are saved by their position among the open documents (as the original session did), never by transient id.
use super::model::{Dock, Float, LayoutModel, MAX_SHARE, MIN_SHARE};
use notepp_core::session::{DockSide, FloatRect};
use serde::{Deserialize, Serialize};
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

const FILE: &str = "layout.json";
const VERSION: u32 = 1;
/// A layout file larger than this is refused rather than read.
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub(crate) enum StoreError {
    Io { path: PathBuf, source: io::Error },
    Format { path: PathBuf, source: serde_json::Error },
    TooLarge { path: PathBuf },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "Cannot access the layout file {}: {source}", path.display()),
            Self::Format { path, source } => write!(f, "The layout file {} is not valid: {source}", path.display()),
            Self::TooLarge { path } => write!(f, "The layout file {} is larger than {MAX_BYTES} bytes", path.display()),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Format { source, .. } => Some(source),
            Self::TooLarge { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stored {
    #[serde(default)]
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) dock: Option<DockEntry>,
    #[serde(default)]
    pub(crate) floats: Vec<FloatEntry>,
    #[serde(default)]
    pub(crate) window: Option<FloatRect>,
    /// The folder shown as the workspace tree.
    #[serde(default)]
    pub(crate) workspace: Option<PathBuf>,
    /// The side panel the user left open; see `panels::Panel::key`.
    #[serde(default)]
    pub(crate) panel: Option<String>,
    #[serde(default)]
    pub(crate) modes: SavedModes,
}

/// The window modes and the tree visibility the user left on. Full screen is deliberately not restored.
#[allow(clippy::struct_excessive_bools, reason = "independent on/off switches that are persisted or compared as one value")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedModes {
    #[serde(default)]
    pub(crate) on_top: bool,
    #[serde(default)]
    pub(crate) postit: bool,
    #[serde(default)]
    pub(crate) distraction: bool,
    #[serde(default)]
    pub(crate) tree_hidden: bool,
}

/// A document as the layout knows it: its runtime id, its stable token (0 when unassigned) and, when saved, its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocKey {
    pub(crate) id: u64,
    pub(crate) token: u64,
    pub(crate) path: Option<PathBuf>,
}

/// How a saved placement finds its document again: by the stable token the recovery snapshot preserves. Files written
/// before tokens existed carry only `tab` and `path`, and use them as a legacy fallback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Slot {
    #[serde(default)]
    pub(crate) tab: usize,
    #[serde(default)]
    pub(crate) token: Option<u64>,
    #[serde(default)]
    pub(crate) path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DockEntry {
    pub(crate) slot: Slot,
    pub(crate) side: DockSide,
    pub(crate) share: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FloatEntry {
    pub(crate) slot: Slot,
    pub(crate) rect: FloatRect,
}

fn slot_of(docs: &[DocKey], id: u64) -> Option<Slot> {
    let tab = docs.iter().position(|doc| doc.id == id)?;
    let token = Some(docs[tab].token).filter(|token| *token != 0);
    let path = docs[tab].path.clone();
    // A slot with a token is found by it; a file open only once also keeps its path, since a session recovered after a
    // crash gives its tabs new identities. Copies of one file are told apart by token alone.
    let unique = path.as_ref().is_some_and(|path| docs.iter().filter(|doc| doc.path.as_ref() == Some(path)).count() == 1);
    Some(Slot { tab: if token.is_some() { 0 } else { tab }, token, path: if token.is_none() || unique { path } else { None } })
}

/// A token names exactly one current document or none; only a slot without one (a legacy file) falls back to path and position.
fn resolve(slot: &Slot, docs: &[DocKey], used: &std::collections::HashSet<u64>) -> Option<u64> {
    let free = |index: usize| docs.get(index).filter(|doc| !used.contains(&doc.id));
    if let Some(token) = slot.token {
        let by_path = || slot.path.as_ref().and_then(|path| docs.iter().find(|doc| doc.path.as_ref() == Some(path) && !used.contains(&doc.id)));
        return docs.iter().find(|doc| doc.token == token && !used.contains(&doc.id)).or_else(by_path).map(|doc| doc.id);
    }
    match &slot.path {
        Some(path) => free(slot.tab)
            .filter(|doc| doc.path.as_ref() == Some(path))
            .or_else(|| docs.iter().find(|doc| doc.path.as_ref() == Some(path) && !used.contains(&doc.id)))
            .map(|doc| doc.id),
        None => free(slot.tab).filter(|doc| doc.path.is_none()).map(|doc| doc.id),
    }
}

impl Stored {
    /// The placement of `model`, with documents named by path and position in `docs` (the open documents, in page order).
    pub(crate) fn capture(model: &LayoutModel, docs: &[DocKey]) -> Self {
        Self {
            version: VERSION,
            dock: model.dock.and_then(|dock| slot_of(docs, dock.doc).map(|slot| DockEntry { slot, side: dock.side, share: dock.share })),
            floats: model.floats.iter().filter_map(|float| slot_of(docs, float.doc).map(|slot| FloatEntry { slot, rect: float.rect })).collect(),
            ..Self::default()
        }
    }

    /// The model this file describes for the documents `docs`. Entries naming missing documents or repeating one are dropped,
    /// and at least one document is always left in the strip.
    pub(crate) fn restore(&self, docs: &[DocKey]) -> LayoutModel {
        let mut model = LayoutModel::default();
        let mut used = std::collections::HashSet::new();
        if let Some(dock) = &self.dock
            && let Some(doc) = resolve(&dock.slot, docs, &used)
        {
            used.insert(doc);
            model.dock = Some(Dock { doc, side: dock.side, share: dock.share.clamp(MIN_SHARE, MAX_SHARE) });
        }
        for float in &self.floats {
            if let Some(doc) = resolve(&float.slot, docs, &used) {
                used.insert(doc);
                model.floats.push(Float { doc, rect: float.rect });
            }
        }
        if docs.len() <= used.len() {
            if let Some(float) = model.floats.pop() {
                used.remove(&float.doc);
            } else {
                model.dock = None;
            }
        }
        model
    }
}

/// Read the layout of `profile`; a missing file is the default layout.
///
/// # Errors
/// An unreadable, oversized or malformed file.
pub(crate) fn load(profile: &Path) -> Result<Stored, StoreError> {
    let path = profile.join(FILE);
    let io = |source| StoreError::Io { path: path.clone(), source };
    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > MAX_BYTES => return Err(StoreError::TooLarge { path }),
        Ok(_) => {}
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Stored::default()),
        Err(source) => return Err(io(source)),
    }
    let bytes = std::fs::read(&path).map_err(io)?;
    serde_json::from_slice(&bytes).map_err(|source| StoreError::Format { path, source })
}

/// Write the layout atomically.
///
/// # Errors
/// Serialisation or write failures; the previous file is untouched on failure.
pub(crate) fn save(profile: &Path, stored: &Stored) -> Result<(), StoreError> {
    let path = profile.join(FILE);
    let bytes = serde_json::to_vec_pretty(stored).map_err(|source| StoreError::Format { path: path.clone(), source })?;
    notepp_core::files::atomic_write(&path, &bytes).map_err(|source| StoreError::Io { path, source })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepp_core::session::DockSide;

    const RECT: FloatRect = FloatRect { x: 1, y: 2, w: 300, h: 200, maximized: false };

    fn key(id: u64, path: Option<&str>) -> DocKey {
        DocKey { id, token: id % 100, path: path.map(PathBuf::from) }
    }

    fn unsaved(id: u64, token: u64) -> DocKey {
        DocKey { id, token, path: None }
    }

    #[test]
    fn a_layout_survives_a_restart_by_document_identity() {
        let mut model = LayoutModel::default();
        model.dock(11, DockSide::Right);
        model.set_share(333);
        model.float(13, RECT);
        let before = [key(10, Some("a")), key(11, Some("b")), key(12, None), key(13, Some("d"))];
        let stored = Stored::capture(&model, &before);
        assert_eq!((stored.dock.as_ref().map(|d| d.slot.token), stored.floats.len()), (Some(Some(11)), 1));
        // Fresh runtime ids after the restart (tokens survive), and document 10 failed to restore: every position shifted.
        let after = [
            DocKey { id: 221, token: 11, path: Some("b".into()) },
            DocKey { id: 222, token: 12, path: None },
            DocKey { id: 223, token: 13, path: Some("d".into()) },
        ];
        let restored = stored.restore(&after);
        assert_eq!(restored.dock, Some(Dock { doc: 221, side: DockSide::Right, share: 333 }));
        assert_eq!(restored.floats, [Float { doc: 223, rect: RECT }]);
    }

    #[test]
    fn unsaved_and_duplicate_path_documents_follow_their_token_not_their_position() {
        let mut model = LayoutModel::default();
        model.dock(2, DockSide::Left);
        let stored = Stored::capture(&model, &[unsaved(1, 41), unsaved(2, 42), unsaved(3, 43)]);
        // The first unsaved document was skipped on restore: the second must keep the dock, the third must not get it.
        let restored = stored.restore(&[unsaved(8, 42), unsaved(9, 43)]);
        assert_eq!(restored.dock.map(|dock| dock.doc), Some(8));
        // Two copies of one file are told apart by token too.
        let mut copies = LayoutModel::default();
        copies.float(102, RECT);
        let stored = Stored::capture(&copies, &[key(101, Some("same")), key(102, Some("same")), key(3, None)]);
        let restored = stored.restore(&[key(302, Some("same")), key(301, Some("same")), key(303, None)]);
        assert_eq!(restored.floats, [Float { doc: 302, rect: RECT }]);
        // The documented document is gone: nothing is invented for its neighbour.
        assert_eq!(stored.restore(&[key(301, Some("same")), key(303, None)]).floats, []);
    }

    #[test]
    fn a_file_keeps_its_place_when_a_recovered_session_renumbers_the_tabs() {
        let mut model = LayoutModel::default();
        model.dock(11, DockSide::Right);
        let stored = Stored::capture(&model, &[key(10, Some("a")), key(11, Some("b"))]);
        let restored = stored.restore(&[DocKey { id: 79, token: 79, path: Some("a".into()) }, DocKey { id: 80, token: 80, path: Some("b".into()) }]);
        assert_eq!(restored.dock.map(|dock| dock.doc), Some(80));
    }

    #[test]
    fn a_legacy_file_without_tokens_falls_back_to_path_and_position() {
        let slot = |tab, path: Option<&str>| Slot { tab, token: None, path: path.map(PathBuf::from) };
        let stored =
            Stored { floats: vec![FloatEntry { slot: slot(1, Some("b")), rect: RECT }, FloatEntry { slot: slot(2, None), rect: RECT }], ..Stored::default() };
        let restored = stored.restore(&[key(5, Some("a")), key(6, Some("b")), key(7, None), key(8, Some("z"))]);
        assert_eq!(restored.floats.iter().map(|float| float.doc).collect::<Vec<_>>(), [6, 7]);
    }

    #[test]
    fn invalid_entries_are_dropped_and_the_strip_keeps_a_document() {
        let slot = |tab| Slot { tab, token: None, path: None };
        let stored = Stored {
            dock: Some(DockEntry { slot: slot(9), side: DockSide::Left, share: 5000 }),
            floats: vec![FloatEntry { slot: slot(0), rect: RECT }, FloatEntry { slot: slot(0), rect: RECT }, FloatEntry { slot: slot(1), rect: RECT }],
            ..Stored::default()
        };
        let model = stored.restore(&[key(1, None), key(2, None)]);
        assert_eq!((model.dock, model.floats.len()), (None, 1));
        let docked = Stored { dock: Some(DockEntry { slot: slot(0), side: DockSide::Top, share: 5000 }), ..Stored::default() };
        assert_eq!(docked.restore(&[key(1, None)]).dock, None);
        assert_eq!(docked.restore(&[key(1, None), key(2, None)]).dock.map(|d| d.share), Some(MAX_SHARE));
    }

    #[test]
    fn files_round_trip_and_bad_files_are_explicit_errors() {
        let dir = std::env::temp_dir().join(format!("notepp_layout_store_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir).unwrap(), Stored::default());
        let stored = Stored { workspace: Some(PathBuf::from("w")), panel: Some("tree".into()), window: Some(RECT), ..Stored::default() };
        save(&dir, &stored).unwrap();
        assert_eq!(load(&dir).unwrap(), stored);
        std::fs::write(dir.join(FILE), "{ nope").unwrap();
        assert!(matches!(load(&dir), Err(StoreError::Format { .. })));
        std::fs::write(dir.join(FILE), vec![b' '; usize::try_from(MAX_BYTES).unwrap() + 1]).unwrap();
        assert!(matches!(load(&dir), Err(StoreError::TooLarge { .. })));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
