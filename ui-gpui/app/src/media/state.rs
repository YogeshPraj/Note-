//! Authoritative picture/scene content for one media tab. The page engine owns fine-grained undo; the shell owns what is saved.
use super::history::History;
use notepp_core::{image, whiteboard};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Image,
    Whiteboard,
}

impl Kind {
    pub(crate) fn same(self, a: &str, b: &str) -> bool {
        match self {
            Self::Image => a == b,
            Self::Whiteboard => whiteboard::same_drawing(a, b),
        }
    }
}

/// Content handed to a save worker; committing it never marks later edits clean.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub kind: Kind,
    pub content: String,
}

#[derive(Clone, Debug)]
pub(crate) struct State {
    kind: Kind,
    content: String,
    baseline: String,
    revision: u64,
    dirty: bool,
    /// Set when the tab must be written although its content matches the baseline (e.g. protection changed).
    forced: bool,
    history: History,
}

impl State {
    /// A freshly opened (clean) or unsaved (dirty, e.g. a clipboard picture) tab.
    pub(crate) fn new(kind: Kind, content: String, dirty: bool) -> Self {
        let baseline = if dirty { String::new() } else { content.clone() };
        Self { kind, content, baseline, revision: 0, dirty, forced: false, history: History::default() }
    }

    /// Step the board's scene history; returns the scene the page must now show. Pictures keep the page's own history.
    pub(crate) fn step(&mut self, redo: bool) -> Option<String> {
        if self.kind != Kind::Whiteboard {
            return None;
        }
        let current = self.content.clone();
        let target = if redo { self.history.redo(current)? } else { self.history.undo(current)? };
        self.revision += 1;
        self.dirty = self.forced || !self.kind.same(&target, &self.baseline);
        self.content.clone_from(&target);
        Some(target)
    }

    pub(crate) fn blank_board() -> Self {
        Self::new(Kind::Whiteboard, whiteboard::empty_scene(), false)
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn content(&self) -> &str {
        &self.content
    }

    pub(crate) fn dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Adopt content reported by the page. `edited` is false for an echo such as a format normalisation, which never dirties the tab.
    /// Returns whether the dirty flag changed.
    pub(crate) fn report(&mut self, content: String, edited: bool) -> bool {
        let before = self.dirty;
        if content != self.content {
            self.revision += 1;
            if self.kind == Kind::Whiteboard && edited && !self.kind.same(&content, &self.content) {
                self.history.record(self.content.clone());
            }
        }
        if self.kind == Kind::Image && !edited {
            if !self.dirty {
                self.baseline.clone_from(&content);
            }
        } else {
            self.dirty = self.forced || !self.kind.same(&content, &self.baseline);
        }
        self.content = content;
        before != self.dirty
    }

    pub(crate) fn force_dirty(&mut self) {
        self.forced = true;
        self.dirty = true;
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot { kind: self.kind, content: self.content.clone() }
    }

    /// The snapshot reached disk: it becomes the baseline, and edits made while it was written stay dirty.
    pub(crate) fn committed(&mut self, snapshot: &Snapshot) {
        self.baseline.clone_from(&snapshot.content);
        self.forced = false;
        self.dirty = !self.kind.same(&self.content, &self.baseline);
    }

    /// The bytes a picture tab stands for, for the clipboard.
    pub(crate) fn picture_bytes(&self) -> Vec<u8> {
        image::from_content(&self.content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_dirty_and_undoing_back_to_the_baseline_cleans_a_board() {
        let drawn = r#"{"__wb__":true,"elements":[{"id":"a","type":"rectangle","x":1,"y":2,"width":3,"height":4}],"appState":{},"files":{}}"#.to_owned();
        let mut state = State::blank_board();
        assert!(state.report(drawn, true) && state.dirty());
        assert!(state.report(whiteboard::empty_scene(), true) && !state.dirty());
        assert_eq!(state.revision(), 2);
    }

    #[test]
    fn board_undo_and_redo_restore_exact_scenes_and_track_dirty() {
        let one = r#"{"__wb__":true,"elements":[{"id":"a","type":"rectangle","x":1,"y":2,"width":3,"height":4}],"appState":{},"files":{}}"#.to_owned();
        let two = one.replace("\"x\":1", "\"x\":9");
        let mut state = State::blank_board();
        state.report(one.clone(), true);
        state.report(two.clone(), true);
        assert_eq!(state.step(false), Some(one.clone()));
        assert_eq!(state.content(), one);
        assert_eq!(state.step(false), Some(whiteboard::empty_scene()));
        assert!(!state.dirty());
        assert_eq!(state.step(true), Some(one));
        assert!(state.dirty());
        assert!(State::new(Kind::Image, "A".into(), false).step(false).is_none());
    }

    #[test]
    fn picture_echo_never_dirties_but_edit_does_and_save_keeps_later_edits_dirty() {
        let mut state = State::new(Kind::Image, "AAAA".into(), false);
        assert!(!state.report("BBBB".into(), false) && !state.dirty());
        assert!(state.report("CCCC".into(), true));
        let snapshot = state.snapshot();
        state.report("DDDD".into(), true);
        state.committed(&snapshot);
        assert!(state.dirty());
        let snapshot = state.snapshot();
        state.committed(&snapshot);
        assert!(!state.dirty());
    }

    #[test]
    fn unsaved_clipboard_pictures_start_dirty_and_echoes_do_not_clean_them() {
        let mut state = State::new(Kind::Image, "AAAA".into(), true);
        state.report("AAAA".into(), false);
        assert!(state.dirty());
    }
}
