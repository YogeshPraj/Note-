use super::*;
use notepp_core::search::Hit;

fn entry(line: usize, start: usize, end: usize, text: &str) -> Entry {
    Entry::new(Hit { path: None, line, start, end, text: String::new() }, text, None)
}

fn set(origin: Origin, count: usize) -> ResultSet {
    ResultSet::new(origin, (0..count).map(|n| entry(1, n, n + 1, "abcdef")).collect(), String::new())
}

#[test]
fn stepping_wraps_and_handles_empty_lists() {
    let mut results = set(Origin::Document { id: 1, revision: 1 }, 3);
    assert_eq!(results.step(true), Some(0));
    assert_eq!(results.step(false), Some(2));
    assert_eq!(results.step(true), Some(0));
    assert_eq!(set(Origin::Document { id: 1, revision: 1 }, 0).step(true), None);
}

#[test]
fn document_results_go_stale_when_the_revision_changes() {
    let results = set(Origin::Document { id: 1, revision: 4 }, 1);
    assert!(results.validate(0, Some(4)).is_ok());
    assert!(matches!(results.validate(0, Some(5)), Err(SearchError::Stale(_))));
    assert!(matches!(results.validate(0, None), Err(SearchError::Stale(_))));
    assert!(matches!(results.validate(9, Some(4)), Err(SearchError::Stale(_))));
}

#[test]
fn locate_follows_shifted_text_and_rejects_missing_lines() {
    let found = entry(2, 4, 7, "one\nfoo bar");
    assert_eq!(locate("one\nfoo bar", &found).unwrap(), 4..7);
    assert_eq!(locate("one\n  foo bar", &found).unwrap(), 6..9);
    assert!(matches!(locate("one\nbar", &found), Err(SearchError::Stale(_))));
    assert!(matches!(locate("one", &found), Err(SearchError::Stale(_))));
}

#[test]
fn locate_selects_the_line_when_the_match_is_too_long_to_keep() {
    let long = "x".repeat(5000);
    let text = format!("a\n{long}\nb");
    let found = entry(2, 2, 2 + 5000, &text);
    assert!(found.matched.is_none());
    assert_eq!(locate(&text, &found).unwrap(), 2..5002);
}
