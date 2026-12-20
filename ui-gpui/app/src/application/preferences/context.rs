//! Editor right-click menu rules: the `contextmenu.txt` format, validated command names and list edits.
//!
//! Entries are registry palette names (the one label every surface uses) with `-` for a separator.
use notepp_core::{context_menus, menu::MenuSpec, registry};
use std::{collections::BTreeMap, fmt};

pub(super) const SEPARATOR: &str = "-";
const MAX_ENTRIES: usize = 200;
const MAX_TEXT: usize = 64 * 1024;

const HEADER: &str = "# Right-click menu of the editor. One command per line, as named in the Command Palette;\n\
# a line with just - makes a separator. Save the file and the next right-click uses it.\n";

const DEFAULT_ENTRIES: &str = "Edit: Cut\nEdit: Copy\nEdit: Paste\nEdit: Delete\nEdit: Select All\n-\n\
Edit: Open Selected File\nEdit: Search Selection on Internet\n-\n\
Edit: Toggle Line Comment\nEdit: Block Comment\nEdit: Block Uncomment\n-\n\
Edit: UPPERCASE\nEdit: lowercase\nEdit: Proper Case\n-\n\
Search: Style All Occurrences of Token (1st)\nSearch: Clear all Styles\n-\n\
View: Fold All\nView: Unfold All\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ContextError {
    UnknownCommand(String),
    TooLong,
}

impl fmt::Display for ContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(name) => write!(f, "\"{name}\" is not a command in the palette"),
            Self::TooLong => write!(f, "The right-click menu is too large: at most {MAX_ENTRIES} entries and {} KiB", MAX_TEXT / 1024),
        }
    }
}

impl std::error::Error for ContextError {}

/// The file text a profile starts with.
pub(super) fn default_text() -> String {
    format!("{HEADER}{DEFAULT_ENTRIES}")
}

/// The entries of file text; names that are no command are passed over, as the original menu does.
pub(super) fn names(text: &str) -> Vec<String> {
    context_menus::editor_entries(text).into_iter().map(|entry| entry.map_or_else(|| SEPARATOR.to_string(), |(name, _, _)| name.to_string())).collect()
}

pub(super) fn default_names() -> Vec<String> {
    names(&default_text())
}

/// Every command that can be offered, once each, in palette order.
pub(super) fn available() -> Vec<&'static str> {
    let mut seen = std::collections::HashSet::new();
    registry::palette().filter(|spec| seen.insert(spec.palette)).map(|spec| spec.palette).collect()
}

/// The file text for a list of entries.
///
/// # Errors
/// Rejects names that are not palette commands and menus that are too long.
pub(super) fn text(entries: &[String]) -> Result<String, ContextError> {
    if entries.len() > MAX_ENTRIES {
        return Err(ContextError::TooLong);
    }
    let known = available();
    let mut body = String::new();
    for entry in entries {
        if entry != SEPARATOR && !known.contains(&entry.as_str()) {
            return Err(ContextError::UnknownCommand(entry.clone()));
        }
        body.push_str(entry);
        body.push('\n');
    }
    Ok(format!("{HEADER}{body}"))
}

/// The stored text, or the default menu's text while nothing is stored.
pub(super) fn base(stored: &str) -> String {
    if stored.trim().is_empty() { default_text() } else { stored.to_string() }
}

fn is_entry(line: &str, known: &[&str]) -> bool {
    let line = line.trim();
    line == SEPARATOR || known.contains(&line)
}

/// Pairs (old slot, new entry) of a longest common subsequence, so unchanged entries keep their place in the text.
fn common(old: &[&str], new: &[String]) -> Vec<(usize, usize)> {
    let mut table = vec![vec![0_usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i][j] = if old[i] == new[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut pairs) = (0, 0, Vec::new());
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// The text after a list edit: comments, blank lines and unknown lines of `stored` stay where they are; removed entries go,
/// added entries appear before the next surviving one (or at the end).
///
/// # Errors
/// Rejects names that are not palette commands and menus that are too long.
pub(super) fn rewrite(stored: &str, entries: &[String]) -> Result<String, ContextError> {
    text(entries)?;
    let source = base(stored);
    let known = available();
    let lines: Vec<&str> = source.lines().collect();
    let slots: Vec<usize> = (0..lines.len()).filter(|&row| is_entry(lines[row], &known)).collect();
    let old: Vec<&str> = slots.iter().map(|&row| lines[row].trim()).collect();
    let pairs = common(&old, entries);
    let mut out = String::new();
    let mut next = 0;
    for (row, line) in lines.iter().enumerate() {
        let Some(slot) = slots.iter().position(|&candidate| candidate == row) else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        let Some(&(_, new)) = pairs.iter().find(|(old, _)| *old == slot) else { continue };
        for added in &entries[next..new] {
            out.push_str(added);
            out.push('\n');
        }
        out.push_str(line);
        out.push('\n');
        next = new + 1;
    }
    for added in &entries[next..] {
        out.push_str(added);
        out.push('\n');
    }
    validate_text(&out)
}
/// Text typed into the file editor: kept as typed (comments included) when it is within bounds.
///
/// # Errors
/// Rejects text over the size bound and menus with too many entries.
pub(super) fn validate_text(text: &str) -> Result<String, ContextError> {
    if text.len() > MAX_TEXT || names(text).len() > MAX_ENTRIES { Err(ContextError::TooLong) } else { Ok(text.to_string()) }
}

/// Keep stored text within bounds; an oversized or foreign file falls back to the default menu.
pub(super) fn sanitize(stored: &str) -> String {
    if stored.len() > MAX_TEXT || names(stored).len() > MAX_ENTRIES { String::new() } else { stored.to_string() }
}

/// The menu of stored text (empty = default) for the editor's right-click, with the user's shortcuts.
pub(super) fn menu(stored: &str, shortcuts: &BTreeMap<String, String>, json: bool) -> MenuSpec {
    let source = if stored.trim().is_empty() { default_text() } else { stored.to_string() };
    context_menus::editor_menu(&context_menus::editor_entries(&source), shortcuts, json)
}

/// Insert `picked` after row `after` (or at the end).
pub(super) fn insert(entries: &mut Vec<String>, after: Option<usize>, picked: &[String]) -> usize {
    let at = after.map_or(entries.len(), |row| row + 1).min(entries.len());
    for (offset, name) in picked.iter().enumerate() {
        entries.insert(at + offset, name.clone());
    }
    at
}

pub(super) fn remove(entries: &mut Vec<String>, row: usize) -> bool {
    (row < entries.len()).then(|| entries.remove(row)).is_some()
}

/// Swap a row with its neighbour; returns the row's new position.
pub(super) fn shift(entries: &mut [String], row: usize, up: bool) -> Option<usize> {
    let to = if up { row.checked_sub(1)? } else { row.checked_add(1).filter(|to| *to < entries.len())? };
    (row < entries.len()).then(|| entries.swap(row, to))?;
    Some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_menu_round_trips_and_names_are_palette_commands() {
        let default = default_names();
        assert!(default.contains(&"Edit: Cut".to_string()) && default.iter().any(|n| n == SEPARATOR));
        assert_eq!(names(&text(&default).unwrap()), default);
    }

    #[test]
    fn unknown_commands_and_oversized_menus_are_rejected() {
        assert_eq!(text(&["Nope".into()]), Err(ContextError::UnknownCommand("Nope".into())));
        assert_eq!(text(&vec![SEPARATOR.to_string(); MAX_ENTRIES + 1]), Err(ContextError::TooLong));
        assert_eq!(sanitize(&"x".repeat(MAX_TEXT + 1)), "");
        assert_eq!(validate_text(&"x".repeat(MAX_TEXT + 1)), Err(ContextError::TooLong));
        assert_eq!(validate_text("# note\nEdit: Cut\n").unwrap(), "# note\nEdit: Cut\n");
    }

    #[test]
    fn list_edits_insert_after_the_selection_and_move_neighbours() {
        let mut list = vec!["a".to_string(), "b".into()];
        assert_eq!(insert(&mut list, Some(0), &["x".into(), "y".into()]), 1);
        assert_eq!(list, ["a", "x", "y", "b"]);
        assert_eq!(shift(&mut list, 3, true), Some(2));
        assert_eq!(shift(&mut list, 0, true), None);
        assert_eq!(shift(&mut list, 3, false), None);
        assert!(remove(&mut list, 0) && !remove(&mut list, 9));
        assert_eq!(list, ["x", "b", "y"]);
    }

    #[test]
    fn stored_text_builds_the_editor_menu_with_default_fallback() {
        assert_eq!(menu("", &BTreeMap::default(), false).entries().len(), menu(&default_text(), &BTreeMap::default(), false).entries().len());
    }
}
