//! Pure mappings from original editor command ids to the portable core text transformations.
use notepp_core::{
    commands as c,
    edit::{self, Scope, SortKind},
};

pub(super) type Transform = Box<dyn Fn(&str) -> String>;

/// Block commands that edit whole lines of the selection (or the document / current line when nothing is selected).
pub(super) const LINE_COMMANDS: &[usize] = &[
    c::ID_L_SORT_ASC,
    c::ID_L_SORT_DESC,
    c::ID_L_SORT_NOCASE_ASC,
    c::ID_L_SORT_NOCASE_DESC,
    c::ID_L_SORT_INT_ASC,
    c::ID_L_SORT_INT_DESC,
    c::ID_L_SORT_DOT_ASC,
    c::ID_L_SORT_DOT_DESC,
    c::ID_L_SORT_COMMA_ASC,
    c::ID_L_SORT_COMMA_DESC,
    c::ID_L_DEDUP,
    c::ID_L_RM_CONSEC,
    c::ID_L_NOEMPTY,
    c::ID_L_RM_BLANK,
    c::ID_L_REVERSE,
    c::ID_L_RANDOM,
    c::ID_L_JOIN,
    c::ID_L_SPLIT,
    c::ID_L_TRIM,
    c::ID_B_TRIM_LEAD,
    c::ID_B_TRIM_BOTH,
    c::ID_B_EOL_SPACE,
    c::ID_B_UNNECESSARY,
    c::ID_B_TAB_SPACE,
    c::ID_B_SPACE_TAB_ALL,
    c::ID_B_SPACE_TAB_LEAD,
];

/// Commands that change the case of the selected text only.
pub(super) const CASE_COMMANDS: &[usize] = &[
    c::ID_C_UPPER,
    c::ID_C_LOWER,
    c::ID_CASE_PROPER,
    c::ID_CASE_PROPER_BLEND,
    c::ID_CASE_SENTENCE,
    c::ID_CASE_SENTENCE_BLEND,
    c::ID_CASE_INVERT,
    c::ID_CASE_RANDOM,
];

/// Surrounding settings the line transformations need.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout<'a> {
    pub eol: &'a str,
    pub tab: usize,
    /// Edge column from the settings; 0 means the default of 80 for splitting.
    pub edge: usize,
}

fn sort_kind(id: usize) -> Option<(SortKind, bool)> {
    Some(match id {
        c::ID_L_SORT_ASC => (SortKind::Lexicographic, false),
        c::ID_L_SORT_DESC => (SortKind::Lexicographic, true),
        c::ID_L_SORT_NOCASE_ASC => (SortKind::IgnoreCase, false),
        c::ID_L_SORT_NOCASE_DESC => (SortKind::IgnoreCase, true),
        c::ID_L_SORT_INT_ASC => (SortKind::Integer, false),
        c::ID_L_SORT_INT_DESC => (SortKind::Integer, true),
        c::ID_L_SORT_DOT_ASC => (SortKind::DecimalDot, false),
        c::ID_L_SORT_DOT_DESC => (SortKind::DecimalDot, true),
        c::ID_L_SORT_COMMA_ASC => (SortKind::DecimalComma, false),
        c::ID_L_SORT_COMMA_DESC => (SortKind::DecimalComma, true),
        _ => return None,
    })
}

/// Join and split only make sense on an explicit selection, as in the original editor.
pub(super) fn needs_selection(id: usize) -> bool {
    matches!(id, c::ID_L_JOIN | c::ID_L_SPLIT)
}

pub(super) fn line_transform(id: usize, layout: Layout<'_>) -> Option<(Scope, Transform)> {
    let eol = layout.eol.to_owned();
    if let Some((kind, descending)) = sort_kind(id) {
        return Some((Scope::WholeDocument, Box::new(move |text| edit::sort_lines_by(text, &eol, kind, descending))));
    }
    let tab = layout.tab.max(1);
    let split_width = if layout.edge > 0 { layout.edge } else { 80 };
    let whole: Transform = match id {
        c::ID_L_DEDUP => Box::new(move |text| edit::remove_duplicate_lines(text, &eol)),
        c::ID_L_RM_CONSEC => Box::new(move |text| edit::remove_consecutive_duplicates(text, &eol)),
        c::ID_L_NOEMPTY => Box::new(move |text| edit::remove_empty_lines(text, &eol)),
        c::ID_L_RM_BLANK => Box::new(move |text| edit::remove_blank_lines(text, &eol)),
        c::ID_L_REVERSE => Box::new(move |text| edit::reverse_lines(text, &eol)),
        c::ID_L_RANDOM => {
            let seed = edit::seed_now();
            Box::new(move |text| edit::randomize_lines(text, &eol, seed))
        }
        c::ID_L_JOIN => return Some((Scope::CurrentLine, Box::new(edit::join_lines))),
        c::ID_L_SPLIT => return Some((Scope::CurrentLine, Box::new(move |text| edit::split_lines(text, &eol, split_width)))),
        _ => return blank_transform(id, &eol, tab),
    };
    Some((Scope::WholeDocument, whole))
}

fn blank_transform(id: usize, eol: &str, tab: usize) -> Option<(Scope, Transform)> {
    let eol = eol.to_owned();
    let transform: Transform = match id {
        c::ID_L_TRIM => Box::new(move |text| edit::trim_trailing(text, &eol)),
        c::ID_B_TRIM_LEAD => Box::new(move |text| edit::trim_leading(text, &eol)),
        c::ID_B_TRIM_BOTH => Box::new(move |text| edit::trim_both(text, &eol)),
        c::ID_B_EOL_SPACE => Box::new(edit::join_all),
        c::ID_B_UNNECESSARY => Box::new(move |text| edit::remove_unnecessary_blanks(text, &eol)),
        c::ID_B_TAB_SPACE => Box::new(move |text| edit::tabs_to_spaces(text, &eol, tab)),
        c::ID_B_SPACE_TAB_ALL => Box::new(move |text| edit::spaces_to_tabs(text, &eol, tab, false)),
        c::ID_B_SPACE_TAB_LEAD => Box::new(move |text| edit::spaces_to_tabs(text, &eol, tab, true)),
        _ => return None,
    };
    Some((Scope::WholeDocument, transform))
}

pub(super) fn case_transform(id: usize) -> Option<Transform> {
    let seed = edit::seed_now();
    Some(match id {
        c::ID_C_UPPER => Box::new(str::to_uppercase),
        c::ID_C_LOWER => Box::new(str::to_lowercase),
        c::ID_CASE_PROPER => Box::new(|text| edit::proper_case(text, false)),
        c::ID_CASE_PROPER_BLEND => Box::new(|text| edit::proper_case(text, true)),
        c::ID_CASE_SENTENCE => Box::new(|text| edit::sentence_case(text, false)),
        c::ID_CASE_SENTENCE_BLEND => Box::new(|text| edit::sentence_case(text, true)),
        c::ID_CASE_INVERT => Box::new(edit::invert_case),
        c::ID_CASE_RANDOM => Box::new(move |text| edit::random_case(text, seed)),
        _ => return None,
    })
}

/// The indentation of a line after one step, following the original editor: a single line gains a full level,
/// several selected lines move to the next tab stop, and dedenting moves to the previous one.
pub(super) fn reindent(line: &str, tab: usize, use_spaces: bool, increase: bool, to_stop: bool) -> String {
    let tab = tab.max(1);
    let body = line.trim_start_matches([' ', '\t']);
    let lead = &line[..line.len() - body.len()];
    let width = lead.chars().fold(0, |column, c| if c == '\t' { column + tab - column % tab } else { column + 1 });
    let target = match (increase, to_stop) {
        (true, false) => width + tab,
        (true, true) => width - width % tab + tab,
        (false, _) if width % tab == 0 => width.saturating_sub(tab),
        (false, _) => width - width % tab,
    };
    if body.is_empty() && to_stop {
        return line.to_owned();
    }
    let indent = if use_spaces { " ".repeat(target) } else { "\t".repeat(target / tab) + &" ".repeat(target % tab) };
    format!("{indent}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: usize, text: &str) -> String {
        let (_, transform) = line_transform(id, Layout { eol: "\r\n", tab: 4, edge: 0 }).unwrap();
        transform(text)
    }

    #[test]
    fn every_listed_line_command_has_a_transformation() {
        for id in LINE_COMMANDS {
            assert!(line_transform(*id, Layout { eol: "\n", tab: 4, edge: 0 }).is_some(), "{id}");
        }
        for id in CASE_COMMANDS {
            assert!(case_transform(*id).is_some(), "{id}");
        }
    }

    #[test]
    fn line_operations_keep_the_block_line_ending() {
        assert_eq!(run(c::ID_L_SORT_INT_DESC, "2\r\n10\r\n1"), "10\r\n2\r\n1");
        assert_eq!(run(c::ID_L_DEDUP, "a\r\nb\r\na\r\n"), "a\r\nb\r\n");
        assert_eq!(run(c::ID_L_REVERSE, "a\r\nb\r\nc"), "c\r\nb\r\na");
        assert_eq!(run(c::ID_B_TAB_SPACE, "\tx"), "    x");
    }

    #[test]
    fn indentation_follows_tab_stops_with_tabs_or_spaces() {
        assert_eq!(reindent("  x", 4, true, true, false), "      x");
        assert_eq!(reindent("  x", 4, true, true, true), "    x");
        assert_eq!(reindent("\t\tx", 4, false, false, false), "\tx");
        assert_eq!(reindent("      x", 4, true, false, false), "    x");
        assert_eq!(reindent("x", 4, false, true, false), "\tx");
        assert_eq!(reindent("x", 4, false, false, false), "x");
    }
}
