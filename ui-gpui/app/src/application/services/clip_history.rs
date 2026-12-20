//! Clipboard history: the texts copied recently, newest first, kept in memory only (nothing is written to disk).
//! A copy that carries the "exclude from monitoring" mark, or that the application itself made as a secret, is never recorded.
use notepp_core::secret::{Fingerprint, SecretGuard};
use std::time::Instant;

const MAX_ENTRIES: usize = 50;
const PREVIEW_CHARS: usize = 120;
/// Longer texts are not captured (the 8 MiB document limit, so nothing kept could not be inserted).
pub(super) const MAX_CAPTURE: usize = 8 * 1024 * 1024;

/// One-line, length-limited form of an entry: line breaks become a return arrow.
pub(super) fn preview(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| match c {
            '\r' | '\n' => '\u{21B5}',
            '\t' => ' ',
            other => other,
        })
        .collect();
    let mut out: String = flat.chars().take(PREVIEW_CHARS).collect();
    if flat.chars().count() > PREVIEW_CHARS {
        out.push('\u{2026}');
    }
    out
}

/// The history and what the monitor has already looked at.
#[derive(Debug, Default)]
pub(in crate::application) struct Clips {
    items: Vec<String>,
    /// The clipboard sequence number last looked at.
    seen: Option<u32>,
    /// The sequence number of the application's own secret copy.
    hidden: Option<u32>,
    /// The application's last secret copy, known by its digest only; it is never recorded, whatever the platform says.
    secret: SecretGuard,
    /// Without sequence numbers: the digest of the text last looked at, so a deleted entry does not come back.
    seen_text: Option<Fingerprint>,
}

impl Clips {
    /// Remember the secret copy made at `sequence` (when known): it is never recorded.
    pub(in crate::application) fn hide(&mut self, sequence: u32, secret: &str) {
        self.hidden = Some(sequence);
        self.secret.arm(secret, Instant::now());
    }

    pub(in crate::application) fn previews(&self) -> Vec<String> {
        self.items.iter().map(|text| preview(text)).collect()
    }

    pub(in crate::application) fn get(&self, row: usize) -> Option<&str> {
        self.items.get(row).map(String::as_str)
    }

    pub(in crate::application) fn remove(&mut self, row: usize) -> bool {
        if row >= self.items.len() {
            return false;
        }
        self.items.remove(row);
        true
    }

    /// Remember a copied text (newest first, no repeats). False when it was empty, too long or already the newest.
    fn record(&mut self, text: &str) -> bool {
        if text.is_empty() || text.len() > MAX_CAPTURE || self.items.first().map(String::as_str) == Some(text) {
            return false;
        }
        self.items.retain(|item| item != text);
        self.items.insert(0, text.to_string());
        self.items.truncate(MAX_ENTRIES);
        true
    }

    /// Look at the clipboard. With a `sequence` number only when it changed; without one (`None`) the text itself is compared
    /// by digest. `read` fetches the text and runs only for a copy that may be recorded.
    pub(in crate::application) fn observe(&mut self, sequence: Option<u32>, excluded: bool, read: impl FnOnce() -> Option<String>) -> bool {
        if let Some(sequence) = sequence {
            if self.seen == Some(sequence) {
                return false;
            }
            self.seen = Some(sequence);
            if self.hidden == Some(sequence) {
                return false;
            }
        }
        if excluded {
            return false;
        }
        let Some(text) = read() else { return false };
        if self.secret.is_secret(&text) {
            return false;
        }
        if sequence.is_none() {
            let digest = Fingerprint::of(&text);
            if self.seen_text.as_ref() == Some(&digest) {
                return false;
            }
            self.seen_text = Some(digest);
        }
        self.record(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(clips: &mut Clips, sequence: u32, text: &str) -> bool {
        clips.observe(Some(sequence), false, || Some(text.to_string()))
    }

    #[test]
    fn newest_first_without_repeats() {
        let mut clips = Clips::default();
        copy(&mut clips, 1, "a");
        copy(&mut clips, 2, "b");
        assert!(!copy(&mut clips, 3, "b"));
        assert!(copy(&mut clips, 4, "a"));
        assert_eq!((clips.get(0), clips.get(1), clips.items.len()), (Some("a"), Some("b"), 2));
    }

    #[test]
    fn the_same_sequence_is_not_read_twice() {
        let mut clips = Clips::default();
        assert!(copy(&mut clips, 7, "a"));
        assert!(!clips.observe(Some(7), false, || panic!("read again")));
    }

    #[test]
    fn secrets_and_excluded_copies_are_never_recorded() {
        let mut clips = Clips::default();
        clips.hide(5, "hunter2");
        assert!(!clips.observe(Some(5), false, || panic!("a secret was read")));
        assert!(!clips.observe(Some(6), true, || panic!("an excluded copy was read")));
        assert!(!clips.observe(None, false, || Some("hunter2".into())), "the secret is known by its digest even without sequence numbers");
        assert_eq!(clips.items.len(), 0);
    }

    #[test]
    fn without_sequence_numbers_the_text_is_compared_and_a_removed_entry_stays_removed() {
        let mut clips = Clips::default();
        assert!(clips.observe(None, false, || Some("a".into())));
        assert!(!clips.observe(None, false, || Some("a".into())));
        assert!(clips.remove(0));
        assert!(!clips.observe(None, false, || Some("a".into())));
        assert!(clips.observe(None, false, || Some("b".into())));
        assert_eq!(clips.get(0), Some("b"));
    }

    #[test]
    fn empty_and_huge_texts_are_skipped_and_the_list_is_capped() {
        let mut clips = Clips::default();
        assert!(!copy(&mut clips, 1, ""));
        assert!(!copy(&mut clips, 2, &"x".repeat(MAX_CAPTURE + 1)));
        for i in 0..80_u32 {
            copy(&mut clips, 10 + i, &i.to_string());
        }
        assert_eq!((clips.items.len(), clips.get(0)), (MAX_ENTRIES, Some("79")));
    }

    #[test]
    fn removing_a_row_drops_only_that_entry() {
        let mut clips = Clips::default();
        copy(&mut clips, 1, "a");
        copy(&mut clips, 2, "b");
        assert!(clips.remove(0));
        assert_eq!(clips.get(0), Some("a"));
        assert!(!clips.remove(5));
    }

    #[test]
    fn previews_are_one_line_and_limited() {
        assert_eq!(preview("a\r\nb\tc"), "a\u{21B5}\u{21B5}b c");
        let shown = preview(&"x".repeat(200));
        assert_eq!(shown.chars().count(), PREVIEW_CHARS + 1);
        assert!(shown.ends_with('\u{2026}'));
    }
}
