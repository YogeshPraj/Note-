//! Shortcut mapper rules: the mappable commands, validated overrides and capture of a pressed chord.
//!
//! Conflicts are never resolved here: `KeyMap::build` owns that rule (a command on its default keeps it; between two
//! overrides the lower id wins; the loser keeps its default) and its problems are reported to the user.
use notepp_core::{
    commands as c,
    keymap::{KeyMap, Problem},
    registry, shortcuts,
};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
};

/// Edit commands the focused control handles itself, as in the original mapper.
const NATIVE: [usize; 6] = [c::ID_UNDO, c::ID_REDO, c::ID_SELALL, c::ID_CUT, c::ID_COPY, c::ID_PASTE];
const MODIFIER_KEYS: [&str; 6] = ["control", "shift", "alt", "platform", "function", "meta"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MapRow {
    pub id: usize,
    /// The registry's palette name, the one label every surface uses.
    pub name: &'static str,
    pub default: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ShortcutError {
    Invalid(String),
    Unknown(usize),
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(text) => write!(f, "\"{text}\" is not a usable shortcut; letters, digits and Space need Ctrl or Alt"),
            Self::Unknown(id) => write!(f, "Command {id} has no editable shortcut"),
        }
    }
}

impl std::error::Error for ShortcutError {}

/// What pressing keys in the capture box means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Capture {
    /// Only a modifier is down so far.
    Waiting,
    Cancel,
    Chord(String),
    Rejected(String),
}

/// The mappable commands, one row per command id, in palette order.
pub(super) fn rows() -> Vec<MapRow> {
    let mut seen = HashSet::new();
    registry::palette()
        .filter(|spec| !NATIVE.contains(&spec.id) && seen.insert(spec.id))
        .map(|spec| MapRow { id: spec.id, name: spec.palette, default: spec.hint() })
        .collect()
}

pub(super) fn row(id: usize) -> Option<MapRow> {
    rows().into_iter().find(|row| row.id == id)
}

/// The shortcut text in force for a row, after conflict resolution.
pub(super) fn effective(keys: &KeyMap, row: &MapRow) -> String {
    keys.shown(row.id).map_or_else(|| row.default.to_string(), str::to_string)
}

/// Set (or with empty text remove) the shortcut of command `id`. An override equal to the default is dropped.
///
/// # Errors
/// Rejects commands the mapper does not offer and text that is not a usable shortcut.
pub(super) fn assign(overrides: &mut BTreeMap<String, String>, id: usize, text: &str) -> Result<(), ShortcutError> {
    let row = row(id).ok_or(ShortcutError::Unknown(id))?;
    let text = text.trim();
    let key = id.to_string();
    if text.is_empty() {
        if row.default.is_empty() {
            overrides.remove(&key);
        } else {
            overrides.insert(key, String::new());
        }
        return Ok(());
    }
    let chord = shortcuts::parse(text).ok_or_else(|| ShortcutError::Invalid(text.to_string()))?;
    if shortcuts::parse(row.default) == Some(chord) {
        overrides.remove(&key);
    } else {
        overrides.insert(key, shortcuts::format(&chord));
    }
    Ok(())
}

pub(super) fn reset(overrides: &mut BTreeMap<String, String>, id: usize) {
    overrides.remove(&id.to_string());
}

/// Keep only overrides for commands the mapper offers.
pub(super) fn sanitize(overrides: &mut BTreeMap<String, String>) {
    let known: HashSet<String> = rows().iter().map(|row| row.id.to_string()).collect();
    overrides.retain(|key, _| known.contains(key));
}

/// Overrides `KeyMap` could not honour, as the original mapper reported them.
pub(super) fn problems(overrides: &BTreeMap<String, String>) -> Vec<Problem> {
    KeyMap::build(overrides).problems().to_vec()
}

pub(super) fn problem_command(problem: &Problem) -> usize {
    match problem {
        Problem::Duplicate { command, .. } | Problem::Invalid { command, .. } => *command,
    }
}

pub(super) fn conflicted(problems: &[Problem]) -> HashSet<usize> {
    problems.iter().map(problem_command).collect()
}

fn core_key(key: &str) -> String {
    let named = match key {
        "pageup" => "PgUp",
        "pagedown" => "PgDn",
        "escape" => "Esc",
        "delete" => "Del",
        "insert" => "Ins",
        "printscreen" => "Print Screen",
        "enter" => "Enter",
        "space" => "Space",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "home" => "Home",
        "end" => "End",
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        _ => "",
    };
    if named.is_empty() { key.to_ascii_uppercase() } else { named.to_string() }
}

/// Translate a key press into the core's shortcut text, validated by the core parser.
pub(super) fn capture(key: &str, ctrl: bool, alt: bool, shift: bool) -> Capture {
    let key = key.to_ascii_lowercase();
    if MODIFIER_KEYS.contains(&key.as_str()) {
        return Capture::Waiting;
    }
    if key == "escape" && !(ctrl || alt || shift) {
        return Capture::Cancel;
    }
    let mut text = String::new();
    for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")] {
        if on {
            text.push_str(name);
        }
    }
    text.push_str(&core_key(&key));
    match shortcuts::parse(&text) {
        Some(chord) => Capture::Chord(shortcuts::format(&chord)),
        None => Capture::Rejected(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_edit_commands_are_not_mappable_and_rows_are_unique() {
        let rows = rows();
        assert!(rows.iter().all(|row| !NATIVE.contains(&row.id)));
        let ids: HashSet<_> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids.len(), rows.len());
        assert!(rows.iter().any(|row| row.id == c::ID_NEW));
    }

    #[test]
    fn assigning_validates_canonicalizes_and_drops_defaults() {
        let mut map = BTreeMap::new();
        assign(&mut map, c::ID_NEW, "ctrl + alt + k").unwrap();
        assert_eq!(map.get(&c::ID_NEW.to_string()).map(String::as_str), Some("Ctrl+Alt+K"));
        assert_eq!(assign(&mut map, c::ID_NEW, "K"), Err(ShortcutError::Invalid("K".into())));
        assert_eq!(assign(&mut map, c::ID_UNDO, "Ctrl+K"), Err(ShortcutError::Unknown(c::ID_UNDO)));
        let default = registry::default_shortcut(c::ID_NEW).unwrap_or_default();
        assign(&mut map, c::ID_NEW, default).unwrap();
        assert!(map.is_empty(), "an override equal to the default is not stored");
    }

    #[test]
    fn removing_a_default_shortcut_is_stored_as_empty() {
        let mut map = BTreeMap::new();
        assign(&mut map, c::ID_NEW, "").unwrap();
        assert_eq!(map.get(&c::ID_NEW.to_string()).map(String::as_str), Some(""));
        assert_eq!(KeyMap::build(&map).chord(c::ID_NEW), None);
        reset(&mut map, c::ID_NEW);
        assert!(map.is_empty());
    }

    #[test]
    fn a_duplicate_is_reported_by_the_core_rule_and_the_loser_keeps_its_default() {
        let held = registry::default_shortcut(c::ID_OPEN).unwrap_or_default();
        let mut map = BTreeMap::new();
        assign(&mut map, c::ID_NEW, held).unwrap();
        let found = problems(&map);
        assert!(matches!(found.as_slice(), [Problem::Duplicate { command, held_by, .. }] if *command == c::ID_NEW && *held_by == c::ID_OPEN));
        assert_eq!(conflicted(&found), HashSet::from([c::ID_NEW]));
        let keys = KeyMap::build(&map);
        assert_eq!(keys.command_for(&shortcuts::parse(held).unwrap()), Some(c::ID_OPEN));
        assert_eq!(effective(&keys, &row(c::ID_NEW).unwrap()), row(c::ID_NEW).unwrap().default);
    }

    #[test]
    fn sanitize_drops_unknown_and_native_commands() {
        let mut map =
            BTreeMap::from([("abc".to_string(), "Ctrl+K".to_string()), (c::ID_UNDO.to_string(), "Ctrl+K".into()), (c::ID_NEW.to_string(), "Ctrl+K".into())]);
        sanitize(&mut map);
        assert_eq!(map.keys().collect::<Vec<_>>(), [&c::ID_NEW.to_string()]);
    }

    #[test]
    fn captured_keys_map_to_core_text() {
        assert_eq!(capture("shift", false, false, true), Capture::Waiting);
        assert_eq!(capture("escape", false, false, false), Capture::Cancel);
        assert_eq!(capture("k", true, false, true), Capture::Chord("Ctrl+Shift+K".into()));
        assert_eq!(capture("pagedown", true, true, false), Capture::Chord("Ctrl+Alt+PgDn".into()));
        assert_eq!(capture("f5", false, false, false), Capture::Chord("F5".into()));
        assert_eq!(capture("k", false, false, false), Capture::Rejected("K".into()));
    }
}
