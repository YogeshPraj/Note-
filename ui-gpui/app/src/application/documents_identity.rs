//! Stable tab identities across restarts. Page creation takes `next_id + 1`, so a recovered tab keeps its identity by
//! setting `next_id` to `identity - 1` just before it is created; colliding or missing identities get fresh ones.
use std::collections::HashSet;

/// Hands out identities while recovered tabs are recreated.
#[derive(Debug)]
pub(super) struct Identities {
    used: HashSet<u64>,
    ceiling: u64,
}

impl Identities {
    /// `existing` are identities of open tabs, `stored` those about to be restored; fresh ones are above all of them.
    pub(super) fn new(next_id: u64, existing: impl IntoIterator<Item = u64>, stored: impl IntoIterator<Item = u64>) -> Self {
        let used: HashSet<u64> = existing.into_iter().collect();
        let ceiling = used.iter().copied().chain(stored).fold(next_id, u64::max);
        Self { used, ceiling }
    }

    /// The `next_id` to set before creating the tab, or `None` when identities are exhausted.
    pub(super) fn claim(&mut self, identity: u64) -> Option<u64> {
        if identity > 0 && self.used.insert(identity) {
            return Some(identity - 1);
        }
        self.ceiling = self.ceiling.checked_add(1)?;
        self.used.insert(self.ceiling);
        Some(self.ceiling - 1)
    }

    /// The `next_id` to leave in place afterwards: above every identity in use.
    pub(super) fn ceiling(&self) -> u64 {
        self.ceiling
    }
}

#[cfg(test)]
mod tests {
    use super::Identities;

    #[test]
    fn gaps_from_closed_tabs_are_kept_not_compacted() {
        let mut ids = Identities::new(0, [], [2, 5, 9]);
        let claimed: Vec<_> = [2, 5, 9].into_iter().map(|id| ids.claim(id)).collect();
        assert_eq!(claimed, [Some(1), Some(4), Some(8)]);
        assert_eq!(ids.claim(0), Some(9), "a new tab continues after the highest identity");
    }

    #[test]
    fn stored_identities_are_kept_and_the_counter_advances_past_them() {
        let mut ids = Identities::new(2, [], [7, 3]);
        assert_eq!(ids.claim(7), Some(6));
        assert_eq!(ids.claim(3), Some(2));
        assert_eq!(ids.ceiling(), 7);
    }

    #[test]
    fn missing_or_duplicate_identities_get_unused_ones() {
        let mut ids = Identities::new(0, [4], [4, 4, 0]);
        assert_eq!(ids.claim(4), Some(4), "4 is already open, so a fresh identity 5 is created");
        assert_eq!(ids.claim(0), Some(5));
        assert_eq!(ids.claim(5), Some(6), "5 was handed out, so 7 follows");
        assert_eq!(ids.ceiling(), 7);
    }
}
