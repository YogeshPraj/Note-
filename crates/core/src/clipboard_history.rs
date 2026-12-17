//! Clipboard history: the texts copied recently, newest first.

use crate::secret::Fingerprint;

const MAX_ENTRIES: usize = 50;
const MAX_ENTRY_BYTES: usize = 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const PREVIEW_CHARS: usize = 120;

/// One-line, length-limited form of an entry: line breaks become a return arrow.
pub fn preview(s: &str) -> String {
    let mut flat = s.chars().map(|c| {
        if c == '\r' || c == '\n' {
            '\u{21B5}'
        } else if c == '\t' {
            ' '
        } else {
            c
        }
    });
    let mut out: String = flat.by_ref().take(PREVIEW_CHARS).collect();
    if flat.next().is_some() {
        out.push('\u{2026}');
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum Record {
    Stored,
    TooLarge,
    Ignored,
}

#[derive(Default, Debug)]
pub struct History {
    items: Vec<String>,
    enabled: bool,
    last_seen: Option<Fingerprint>,
    oversized: bool,
}

impl History {
    /// Disabling collection immediately drops retained text and its last-seen fingerprint.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.clear();
            self.last_seen = None;
            self.oversized = false;
        }
    }

    /// Drop every retained entry, without immediately recapturing the unchanged clipboard.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Remember complete UTF-8 text, evicting oldest entries to fit the count and total-byte caps.
    /// Oversized text is rejected, never truncated; report it once until a bounded value is observed again.
    pub fn record(&mut self, text: &str) -> Record {
        if !self.enabled {
            return Record::Ignored;
        }
        if text.len() > MAX_ENTRY_BYTES {
            self.last_seen = None;
            return if std::mem::replace(&mut self.oversized, true) { Record::Ignored } else { Record::TooLarge };
        }
        self.oversized = false;
        let fingerprint = Fingerprint::of(text);
        if self.last_seen.as_ref() == Some(&fingerprint) {
            return Record::Ignored;
        }
        self.last_seen = Some(fingerprint);
        if text.is_empty() {
            return Record::Ignored;
        }
        self.items.retain(|x| x != text);
        self.items.insert(0, text.to_string());
        self.items.truncate(MAX_ENTRIES);
        let mut bytes = 0;
        self.items.retain(|item| {
            bytes += item.len();
            bytes <= MAX_TOTAL_BYTES
        });
        Record::Stored
    }

    pub fn get(&self, row: usize) -> Option<&str> {
        self.items.get(row).map(String::as_str)
    }

    pub fn entries(&self) -> impl ExactSizeIterator<Item = &str> {
        self.items.iter().map(String::as_str)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.items.len()
    }
}

impl History {
    pub fn remove(&mut self, row: usize) -> bool {
        if row < self.items.len() {
            self.items.remove(row);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_history() -> History {
        let mut h = History::default();
        h.set_enabled(true);
        h
    }

    #[test]
    fn collection_is_opt_in_and_disabling_discards_retained_text() {
        let mut h = History::default();
        assert_eq!(h.record("private"), Record::Ignored);
        assert_eq!(h.len(), 0);
        h.set_enabled(true);
        assert_eq!(h.record("allowed"), Record::Stored);
        h.set_enabled(false);
        assert_eq!(h.len(), 0);
        assert_eq!(h.get(0), None);
        assert_eq!(h.record("private"), Record::Ignored);
        h.set_enabled(true);
        assert_eq!(h.record("allowed"), Record::Stored);
    }

    #[test]
    fn clear_all_does_not_recapture_unchanged_clipboard_but_allows_new_content() {
        let mut h = enabled_history();
        h.record("first");
        h.record("current");
        h.clear();
        assert_eq!(h.len(), 0);
        assert_eq!(h.get(0), None);
        assert_eq!(h.record("current"), Record::Ignored);
        assert_eq!(h.record("new"), Record::Stored);
        h.record("current");
        assert_eq!(h.get(0), Some("current"));
    }

    #[test]
    fn byte_caps_reject_whole_multibyte_entries_and_evict_oldest() {
        let mut h = enabled_history();
        let boundary = "é".repeat(MAX_ENTRY_BYTES / 2);
        assert_eq!(h.record(&boundary), Record::Stored);
        let oversized = format!("{boundary}a");
        assert_eq!(h.record(&oversized), Record::TooLarge);
        assert_eq!(h.record(&oversized), Record::Ignored, "no repeated notice on each poll");
        assert_eq!(h.len(), 1);
        assert_eq!(h.get(0), Some(boundary.as_str()), "no truncated replacement");
        for letter in ['a', 'b', 'c'] {
            assert_eq!(h.record(&letter.to_string().repeat(MAX_ENTRY_BYTES)), Record::Stored);
        }
        assert_eq!(h.len(), 4, "exact total cap is allowed");
        h.record("next");
        assert_eq!(h.len(), 4);
        assert!(!h.items.contains(&boundary), "oldest is evicted to meet the byte cap");
        assert!(h.items.iter().map(String::len).sum::<usize>() <= MAX_TOTAL_BYTES);
    }

    #[test]
    fn newest_first() {
        let mut h = enabled_history();
        h.record("a");
        h.record("b");
        assert_eq!((h.get(0), h.get(1)), (Some("b"), Some("a")));
    }

    #[test]
    fn repeating_the_newest_changes_nothing() {
        let mut h = enabled_history();
        assert_eq!(h.record("a"), Record::Stored);
        assert_eq!(h.record("a"), Record::Ignored);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn an_older_repeat_moves_to_the_front_without_duplicating() {
        let mut h = enabled_history();
        h.record("a");
        h.record("b");
        assert_eq!(h.record("a"), Record::Stored);
        assert_eq!((h.len(), h.get(0)), (2, Some("a")));
    }

    #[test]
    fn empty_text_is_ignored() {
        let mut h = enabled_history();
        assert_eq!(h.record(""), Record::Ignored);
        assert_eq!(h.len(), 0);
    }

    #[test]
    fn the_history_is_capped() {
        let mut h = enabled_history();
        for i in 0..80 {
            h.record(&i.to_string());
        }
        assert_eq!(h.len(), MAX_ENTRIES);
        assert_eq!(h.get(0), Some("79"));
    }

    #[test]
    fn removing_a_row_drops_only_that_entry() {
        let mut h = enabled_history();
        h.record("a");
        h.record("b");
        assert!(h.remove(0));
        assert_eq!(h.get(0), Some("a"));
        assert!(!h.remove(5));
    }

    #[test]
    fn previews_are_one_line_and_limited() {
        assert_eq!(preview("a\r\nb\tc"), "a\u{21B5}\u{21B5}b c");
        let long = "x".repeat(200);
        let p = preview(&long);
        assert_eq!(p.chars().count(), PREVIEW_CHARS + 1);
        assert!(p.ends_with('\u{2026}'));
    }

    #[test]
    fn activating_a_row_inserts_the_full_text_not_the_preview() {
        let mut h = enabled_history();
        let long = "y".repeat(300);
        h.record(&long);
        assert_eq!(h.get(0), Some(long.as_str()));
    }
}
