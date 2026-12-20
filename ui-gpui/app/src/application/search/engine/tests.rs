use super::*;
use std::sync::atomic::AtomicBool;

fn opts(find: &str) -> Opts {
    Opts { find: find.into(), wrap: true, ..Opts::default() }
}

fn idle() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn forward_and_backward_steps_wrap_only_when_asked() {
    let text = "ab ab ab";
    let o = opts("ab");
    assert_eq!(step(text, &o, &(3..5), true, &idle()).unwrap(), Step::Found { range: 6..8, wrapped: false });
    assert_eq!(step(text, &o, &(6..8), true, &idle()).unwrap(), Step::Found { range: 0..2, wrapped: true });
    assert_eq!(step(text, &o, &(0..2), false, &idle()).unwrap(), Step::Found { range: 6..8, wrapped: true });
    let no_wrap = Opts { wrap: false, ..o };
    assert_eq!(step(text, &no_wrap, &(6..8), true, &idle()).unwrap(), Step::NotFound);
    assert_eq!(step(text, &no_wrap, &(0..2), false, &idle()).unwrap(), Step::NotFound);
}

#[test]
fn zero_width_matches_make_progress_in_both_directions() {
    let o = Opts { regex: true, ..opts("^") };
    let text = "a\nb";
    assert_eq!(step(text, &o, &(0..0), true, &idle()).unwrap(), Step::Found { range: 2..2, wrapped: false });
    assert_eq!(step(text, &o, &(2..2), true, &idle()).unwrap(), Step::Found { range: 0..0, wrapped: true });
    assert_eq!(step(text, &o, &(2..2), false, &idle()).unwrap(), Step::Found { range: 0..0, wrapped: false });
}

#[test]
fn bad_patterns_are_errors_not_empty_results() {
    let bad = Opts { regex: true, ..opts("(") };
    assert!(matches!(step("x", &bad, &(0..0), true, &idle()), Err(SearchError::Pattern(_))));
    assert!(matches!(count("x", &bad, &(0..0), &idle()), Err(SearchError::Pattern(_))));
    assert!(matches!(find_all("x", &opts(""), &(0..0), &idle()), Err(SearchError::Pattern(_))));
}

#[test]
fn in_selection_limits_count_and_an_empty_selection_means_the_whole_document() {
    let text = "aa aa aa";
    let o = Opts { in_selection: true, ..opts("aa") };
    assert_eq!(count(text, &o, &(3..8), &idle()).unwrap(), 2);
    assert_eq!(count(text, &o, &(3..3), &idle()).unwrap(), 3);
    assert_eq!(count(text, &opts("aa"), &(3..3), &idle()).unwrap(), 3);
}

#[test]
fn cancellation_stops_a_scan() {
    let flag = AtomicBool::new(true);
    assert!(matches!(count("aaa", &opts("a"), &(0..0), &flag), Err(SearchError::Cancelled)));
}

#[test]
fn match_cap_is_reported_as_incomplete() {
    let scanned = scan("aaaa", &opts("a"), 2, &idle()).unwrap();
    assert!(!scanned.complete);
    assert_eq!(scanned.spans.len(), 2);
}

#[test]
fn replace_all_expands_captures_and_normalizes_line_endings() {
    let o = Opts { regex: true, replace: "$2-$1\n".into(), ..opts("(a)(b)") };
    let edits = replace_all("ab ab", &o, &(0..0), "\r\n", &idle()).unwrap();
    assert_eq!(applied("ab ab", &edits), "b-a\r\n b-a\r\n");
}

#[test]
fn replace_all_in_selection_and_extended() {
    let o = Opts { extended: true, in_selection: true, replace: "\\t".into(), ..opts("x") };
    let edits = replace_all("x x x", &o, &(2..5), "\n", &idle()).unwrap();
    assert_eq!(applied("x x x", &edits), "x \t \t");
}

#[test]
fn replace_all_refuses_to_split_a_crlf_pair() {
    let o = Opts { regex: true, replace: "!".into(), ..opts("\\n") };
    assert!(matches!(replace_all("a\r\nb", &o, &(0..0), "\r\n", &idle()), Err(SearchError::SplitsLineEnding)));
}

#[test]
fn replace_one_only_replaces_an_exact_match() {
    let o = Opts { replace: "Z".into(), ..opts("ab") };
    assert_eq!(replace_one("ab ab", &o, &(3..5), "\n").unwrap(), Some(Edit { range: 3..5, with: "Z".into() }));
    assert_eq!(replace_one("ab ab", &o, &(3..4), "\n").unwrap(), None);
}

#[test]
fn hits_carry_one_based_lines_and_previews() {
    let text = "one\n  two\nthree two";
    let hits = hits_from_spans(text, &[6..9, 16..19]);
    assert_eq!((hits[0].line, hits[0].text.as_str()), (2, "two"));
    assert_eq!((hits[1].line, hits[1].text.as_str()), (3, "three two"));
}

#[test]
fn word_at_uses_the_surrounding_word() {
    assert_eq!(word_at("foo bar_1 baz", 6), Some(4..9));
    assert_eq!(word_at("foo  baz", 4), None);
}

#[test]
fn marks_skip_empty_matches() {
    let o = Opts { regex: true, ..opts("b*") };
    assert_eq!(marks("abb", &o, &(0..0), &idle()).unwrap(), vec![1..3]);
}
