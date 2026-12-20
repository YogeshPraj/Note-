#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn every_original_lifecycle_family_maps_and_unknown_ids_do_not() {
    assert_eq!(action(id::ID_CLOSE_LEFT), Some(Action::Close(CloseOp::ToTheLeft)));
    assert_eq!(action(id::ID_RECENT_BASE + 9), Some(Action::Recent(9)));
    assert_eq!(action(id::ID_RECENT_BASE + 10), None);
    assert_eq!(action(id::ID_TAB_COLOR_BASE + 7), Some(Action::Colour(7)));
    assert_eq!(action(id::ID_CONVERT_BASE), Some(Action::Convert(Enc::Ansi)));
    assert_eq!(action(id::ID_ENCODE_BASE + 1), Some(Action::Reopen(Enc::Utf8)));
    assert_eq!(action(id::ID_CHARSET_BASE), Some(Action::Reopen(Enc::Cs(0))));
    assert_eq!(action(id::ID_CHARSET_BASE + CHARSETS.len()), Some(Action::Reopen(Enc::Ansi)));
    assert_eq!(action(id::ID_CHARSET_BASE + CHARSETS.len() + 1), None);
    assert!(!handles(0));
}

#[test]
fn close_sets_skip_pinned_tabs_and_move_stays_in_its_group() {
    let dirty = [false, true, false, true];
    let pinned = [true, false, false, false];
    assert_eq!(close_set(CloseOp::All, 2, &dirty, &pinned), vec![1, 2, 3]);
    assert_eq!(close_set(CloseOp::Unchanged, 2, &dirty, &pinned), vec![2]);
    assert_eq!(close_set(CloseOp::ToTheLeft, 3, &dirty, &pinned), vec![1, 2]);
    assert_eq!(move_target(&pinned, 0, 1), 0);
    assert_eq!(move_target(&pinned, 1, -1), 1);
    assert_eq!(move_target(&pinned, 1, 5), 3);
    assert_eq!(pin_target(&[true, true, false], 2), 2);
    assert_eq!(pin_target(&[true, false, true], 2), 1);
    assert_eq!(pin_target(&[false, false, false], 1), 0);
}

#[test]
fn lists_keep_most_recent_first_and_skip_vanished_closed_files() {
    let mut lists = Lists::default();
    for index in 0..12 {
        lists.note_recent(&PathBuf::from(format!("{index}.txt")));
    }
    assert_eq!(lists.recent.len(), MAX_RECENT);
    assert_eq!(lists.recent[0], PathBuf::from("11.txt"));
    lists.note_recent(std::path::Path::new("5.txt"));
    assert_eq!(lists.recent[0], PathBuf::from("5.txt"));
    assert!(lists.toggle_favourite(std::path::Path::new("f.txt")) && !lists.toggle_favourite(std::path::Path::new("f.txt")));
    lists.note_closed(std::path::Path::new("gone.txt"));
    lists.note_closed(std::path::Path::new("kept.txt"));
    lists.note_closed(std::path::Path::new("newest-gone.txt"));
    assert_eq!(lists.take_closed(|path| path == std::path::Path::new("kept.txt")), Some(PathBuf::from("kept.txt")));
    assert_eq!(lists.closed, vec![PathBuf::from("gone.txt")]);
    assert_eq!(Lists::from_stored(&lists.stored()), lists);
}

#[test]
fn eol_conversion_normalizes_mixed_breaks_and_enforces_limits() {
    assert_eq!(convert_eol("a\r\nb\nc\rd", Eol::Lf).unwrap(), "a\nb\nc\nd");
    assert_eq!(convert_eol("a\nb", Eol::Crlf).unwrap(), "a\r\nb");
    assert_eq!(convert_eol("a\r\n\r\nb", Eol::Cr).unwrap(), "a\r\rb");
    assert!(convert_eol(&"x".repeat(LINE_LIMIT + 1), Eol::Lf).is_err());
}
