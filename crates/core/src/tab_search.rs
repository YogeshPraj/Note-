//! Local search over snapshots of open documents.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug)]
pub struct Document {
    pub id: u64,
    pub title: String,
    pub path: String,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: u64,
    pub title: String,
    pub detail: String,
}

fn snippet(text: &str, at: usize) -> String {
    let before = text[..at].char_indices().rev().take(30).take_while(|(_, c)| !matches!(c, '\r' | '\n')).last().map_or(at, |p| p.0);
    let context = &text[before..];
    let shown: String = context.chars().take_while(|c| !matches!(c, '\r' | '\n')).take(120).collect();
    let prefix = if before > 0 && !text[..before].ends_with(['\n', '\r']) { "..." } else { "" };
    let suffix = if context[shown.len()..].chars().next().is_some_and(|c| !matches!(c, '\r' | '\n')) { "..." } else { "" };
    format!("{prefix}{}{suffix}", shown.trim())
}

fn content_hit(text: &str, query: &str, generation: &AtomicU64, expected: u64) -> Result<Option<String>, crate::error::Error> {
    let pattern: Vec<char> = query.chars().collect();
    let mut prefix = vec![0; pattern.len()];
    let mut matched = 0;
    for i in 1..pattern.len() {
        while matched > 0 && pattern[i] != pattern[matched] {
            matched = prefix[matched - 1];
        }
        if pattern[i] == pattern[matched] {
            matched += 1;
        }
        prefix[i] = matched;
    }
    matched = 0;
    let mut positions = std::collections::VecDeque::with_capacity(pattern.len());
    let mut checkpoint = 0;
    for (offset, original) in text.char_indices() {
        if offset >= checkpoint {
            if generation.load(Ordering::Relaxed) != expected {
                return Err(crate::error::Error::Cancelled);
            }
            checkpoint = offset.saturating_add(4096);
        }
        for c in original.to_lowercase() {
            positions.push_back(offset);
            if positions.len() > pattern.len() {
                positions.pop_front();
            }
            while matched > 0 && c != pattern[matched] {
                matched = prefix[matched - 1];
            }
            if c == pattern[matched] {
                matched += 1;
            }
            if matched == pattern.len() {
                return Ok(Some(snippet(text, positions.front().copied().unwrap_or(offset))));
            }
        }
    }
    Ok(None)
}

/// Name/path matches precede content matches; ties retain tab order. Stale work is cancelled.
pub fn search(documents: &[Document], query: &str, generation: &AtomicU64, expected: u64) -> Option<Vec<Hit>> {
    let query = query.trim().to_lowercase();
    let mut names = Vec::new();
    let mut contents = Vec::new();
    for doc in documents {
        if generation.load(Ordering::Relaxed) != expected {
            return None;
        }
        let name_match = query.is_empty() || doc.title.to_lowercase().contains(&query) || doc.path.to_lowercase().contains(&query);
        if name_match {
            names.push(Hit { id: doc.id, title: doc.title.clone(), detail: doc.path.clone() });
            continue;
        }
        if let Some(detail) = content_hit(&doc.text, &query, generation, expected).ok()? {
            contents.push(Hit { id: doc.id, title: doc.title.clone(), detail });
        }
    }
    names.extend(contents);
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: u64, title: &str, text: &str) -> Document {
        Document { id, title: title.into(), path: String::new(), text: text.into() }
    }

    #[test]
    fn names_precede_content_and_empty_queries_preserve_all_tabs() {
        let docs = [doc(1, "draft", "unsaved Needle text"), doc(2, "needle.md", ""), doc(3, "picture.png", "")];
        let generation = AtomicU64::new(1);
        let hits = search(&docs, "NEEDLE", &generation, 1).unwrap();
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![2, 1]);
        assert!(hits[1].detail.contains("Needle"));
        assert_eq!(search(&docs, "", &generation, 1).unwrap().len(), 3);
        assert!(search(&docs, "missing", &generation, 1).unwrap().is_empty());
        assert!(search(&docs, "", &generation, 2).is_none());
    }

    #[test]
    fn paths_and_unicode_content_match_with_bounded_context() {
        let mut docs = [doc(7, "same.md", &format!("{}İSTANBUL café{}", "界".repeat(200), "x".repeat(200)))];
        docs[0].path = "C:\\project\\notes".into();
        let generation = AtomicU64::new(0);
        assert_eq!(search(&docs, "PROJECT", &generation, 0).unwrap()[0].id, 7);
        let hits = search(&docs, "CAFÉ", &generation, 0).unwrap();
        assert!(hits[0].detail.contains("café"));
        assert!(hits[0].detail.chars().count() <= 126);
    }

    #[test]
    fn overlapping_patterns_and_unicode_case_expansion_keep_original_snippets() {
        let docs = [doc(1, "overlap", "ababababac"), doc(2, "unicode", "before İSTANBUL after")];
        let generation = AtomicU64::new(0);
        assert_eq!(search(&docs, "ababac", &generation, 0).unwrap()[0].id, 1);
        let hits = search(&docs, "i\u{307}stanbul", &generation, 0).unwrap();
        assert_eq!(hits[0].id, 2);
        assert_eq!(hits[0].detail, "before İSTANBUL after");
    }
}
