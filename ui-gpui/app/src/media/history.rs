//! Bounded undo/redo over authoritative whiteboard scenes. Restoring goes through the page's public `wb-load`.
use std::collections::VecDeque;

const MAX_STEPS: usize = 200;
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct History {
    past: VecDeque<String>,
    future: Vec<String>,
    bytes: usize,
}

impl History {
    /// A new edit leaves `previous` behind and invalidates anything that could be redone.
    pub(crate) fn record(&mut self, previous: String) {
        self.future.clear();
        self.bytes += previous.len();
        self.past.push_back(previous);
        while self.past.len() > MAX_STEPS || (self.bytes > MAX_BYTES && self.past.len() > 1) {
            if let Some(oldest) = self.past.pop_front() {
                self.bytes -= oldest.len();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// The scene to restore, given the current one (which becomes redoable).
    pub(crate) fn undo(&mut self, current: String) -> Option<String> {
        let target = self.past.pop_back()?;
        self.bytes -= target.len();
        self.future.push(current);
        Some(target)
    }

    pub(crate) fn redo(&mut self, current: String) -> Option<String> {
        let target = self.future.pop()?;
        self.bytes += current.len();
        self.past.push_back(current);
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_the_exact_scenes_and_a_new_edit_drops_redo() {
        let mut history = History::default();
        history.record("a".into());
        history.record("b".into());
        assert_eq!(history.undo("c".into()).as_deref(), Some("b"));
        assert_eq!(history.undo("b".into()).as_deref(), Some("a"));
        assert!(history.undo("a".into()).is_none());
        assert_eq!(history.redo("a".into()).as_deref(), Some("b"));
        history.record("b".into());
        assert!(!history.can_redo() && history.can_undo());
    }

    #[test]
    fn history_is_bounded() {
        let mut history = History::default();
        for step in 0..MAX_STEPS + 5 {
            history.record(step.to_string());
        }
        assert_eq!(history.past.len(), MAX_STEPS);
        assert_eq!(history.past.front().map(String::as_str), Some("5"));
    }
}
