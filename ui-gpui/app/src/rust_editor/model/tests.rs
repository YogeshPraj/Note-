use super::{Model, Movement, Position};
use std::io::ErrorKind;

#[test]
fn newly_joined_crlf_boundaries_remain_canonical_and_undoable() {
    for (original, range, inserted) in [("a\rb", 2..2, "\n"), ("a\nb", 1..1, "\r"), ("a\rX\nb", 2..3, "")] {
        let mut model = Model::new(original);
        model.replace_exact(range, inserted).unwrap();
        assert_eq!(model.text(), "a\r\nb");
        assert_eq!(model.lines(), &["a", "b"]);
        assert!(model.position_at(2).is_err());
        model.undo().unwrap();
        assert_eq!(model.text(), original);
        model.redo().unwrap();
        assert_eq!(model.text(), "a\r\nb");
        assert_eq!(model.lines(), &["a", "b"]);
    }
}

#[test]
fn unicode_offsets_reject_partial_characters_and_original_crlf() {
    let model = Model::new("a😀é\r\n中\nz\r");
    assert_eq!(model.text(), "a😀é\r\n中\nz\r");
    for (bytes, units, position) in [
        (0, 0, Position::new(0, 0)),
        (1, 1, Position::new(0, 1)),
        (5, 3, Position::new(0, 2)),
        (7, 4, Position::new(0, 3)),
        (9, 6, Position::new(1, 0)),
        (12, 7, Position::new(1, 1)),
        (13, 8, Position::new(2, 0)),
        (15, 10, Position::new(3, 0)),
    ] {
        assert_eq!(model.position_at(bytes).unwrap(), position);
        assert_eq!(model.offset_at(position).unwrap(), bytes);
        assert_eq!(model.offset_from_utf16(units).unwrap(), bytes);
        assert_eq!(model.offset_to_utf16(bytes).unwrap(), units);
    }
    for bytes in [2, 3, 4, 6, 8, 10, 11, 16, usize::MAX] {
        assert!(model.position_at(bytes).is_err());
    }
    for units in [2, 5, 11, usize::MAX] {
        assert!(model.offset_from_utf16(units).is_err());
    }
    assert!(model.position_from_utf16(0, 2).is_err());
    assert_eq!(model.position_from_utf16(0, 3).unwrap(), Position::new(0, 2));
    assert_eq!(model.utf16_column(Position::new(0, 2)).unwrap(), 3);
    assert!(model.offset_at(Position::new(0, 4)).is_err());
}

#[test]
fn replacement_preserves_mixed_eol_and_undo_selection_direction() {
    let original = "a😀\r\nβ\nc\r";
    let mut model = Model::new(original);
    model.set_selection(10, 1).unwrap();
    assert!(model.selection_reversed());
    assert_eq!(model.selected_text(), "😀\r\nβ\n");
    model.replace(1..10, "x\ny\rz").unwrap();
    assert_eq!(model.text(), "ax\r\ny\r\nzc\r");
    assert_eq!(model.cursor(), 8);
    assert!(model.is_dirty());
    assert_eq!(model.revision(), 1);
    assert!(model.undo().unwrap());
    assert_eq!(model.text(), original);
    assert_eq!(model.selection(), 1..10);
    assert!(model.selection_reversed());
    assert!(!model.is_dirty());
    assert_eq!(model.revision(), 2);
    assert!(model.redo().unwrap());
    assert_eq!(model.text(), "ax\r\ny\r\nzc\r");
    model.mark_saved();
    assert!(!model.is_dirty());
    model.undo().unwrap();
    assert!(model.is_dirty());
    model.redo().unwrap();
    assert!(!model.is_dirty());
}

#[test]
fn transaction_deltas_savepoints_and_divergent_redo() {
    let mut model = Model::new("");
    model.begin_transaction();
    model.replace(0..0, "😀").unwrap();
    model.begin_transaction();
    model.replace(4..4, "\nx").unwrap();
    assert!(model.undo().is_err());
    model.end_transaction();
    model.replace(0..4, "a").unwrap();
    model.end_transaction();
    assert_eq!(model.text(), "a\nx");
    assert!(model.undo().unwrap());
    assert_eq!(model.text(), "");
    assert!(!model.undo().unwrap());
    assert!(model.redo().unwrap());
    model.mark_saved();
    model.replace(3..3, "z").unwrap();
    model.undo().unwrap();
    assert!(!model.is_dirty());
    model.replace(3..3, "q").unwrap();
    assert!(model.is_dirty());
    assert!(!model.redo().unwrap());
    assert_eq!(model.text(), "a\nxq");
}

#[test]
fn scalar_navigation_deletion_read_only_and_invalid_ranges() {
    let mut model = Model::new("a😀\r\nb\r\nxyz");
    model.set_selection(5, 5).unwrap();
    model.delete(false).unwrap();
    assert_eq!(model.text(), "a😀b\r\nxyz");
    model.undo().unwrap();
    model.set_selection(7, 7).unwrap();
    model.delete(true).unwrap();
    assert_eq!(model.text(), "a😀b\r\nxyz");
    model.undo().unwrap();
    model.set_selection(model.len(), model.len()).unwrap();
    model.move_cursor(Movement::Up, false);
    assert_eq!(model.position_at(model.cursor()).unwrap(), Position::new(1, 1));
    model.move_cursor(Movement::Up, false);
    assert_eq!(model.position_at(model.cursor()).unwrap(), Position::new(0, 2));
    model.move_cursor(Movement::Home, true);
    assert!(model.selection_reversed());
    model.move_cursor(Movement::Right, false);
    assert_eq!(model.cursor(), 5);
    model.move_cursor(Movement::Left, true);
    assert_eq!(model.selected_text(), "😀");
    model.set_read_only(true);
    let revision = model.revision();
    assert_eq!(model.delete(true).unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert_eq!(model.undo().unwrap_err().kind(), ErrorKind::PermissionDenied);
    model.move_cursor(Movement::End, false);
    assert_eq!(model.revision(), revision);
    model.set_read_only(false);
    for (start, end) in [(4, 2), (2, 5), (5, 6), (0, 100)] {
        let range = start..end;
        assert!(model.replace(range, "bad").is_err());
    }
    assert_eq!(model.text(), "a😀\r\nb\r\nxyz");
    assert_eq!(model.revision(), revision);
}

#[test]
fn savepoint_inside_transaction_closes_the_previous_group() {
    let mut model = Model::new("");
    model.begin_transaction();
    model.replace(0..0, "a").unwrap();
    model.mark_saved();
    model.replace(1..1, "b").unwrap();
    model.end_transaction();
    model.undo().unwrap();
    assert_eq!(model.text(), "a");
    assert!(!model.is_dirty());
    model.undo().unwrap();
    assert_eq!(model.text(), "");
    assert!(model.is_dirty());
}
