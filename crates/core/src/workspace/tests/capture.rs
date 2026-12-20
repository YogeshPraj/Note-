use super::*;

#[test]
fn an_empty_workspace_produces_a_complete_empty_capture() {
    let mut ws = Workspace::new(FakeSci::default());
    let mut capture = ws.begin_session_capture();
    assert_eq!(ws.capture_session_step(&mut capture).unwrap(), CaptureStatus::Ready);
    assert!(capture.finish().unwrap().finish().unwrap().tabs.is_empty());
}

#[test]
fn one_turn_copies_one_buffer_and_a_partial_capture_cannot_be_written() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_image("a".repeat(4 * 1024 * 1024));
    ws.new_image("b".repeat(4 * 1024 * 1024));
    let mut capture = ws.begin_session_capture();
    assert_eq!(ws.capture_session_step(&mut capture).unwrap(), CaptureStatus::Pending);
    assert_eq!(capture.bytes(), 4 * 1024 * 1024, "the other document must wait for another UI turn");
    assert!(capture.finish().is_err());
}

#[test]
fn sustained_content_edits_do_not_restart_capture_but_tab_ownership_changes_do() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_image("first".into());
    ws.new_image("second".into());
    let mut capture = ws.begin_session_capture();
    let mut turns = 0;
    loop {
        turns += 1;
        ws.tabs[ws.active].content = format!("revision {turns}");
        match ws.capture_session_step(&mut capture).unwrap() {
            CaptureStatus::Pending => {}
            CaptureStatus::Ready => break,
            CaptureStatus::Stale => panic!("a text/content edit must not starve recovery"),
        }
    }
    assert_eq!(turns, 2);
    let session = capture.finish().unwrap().finish().unwrap();
    assert_eq!(session.tabs.last().unwrap().text.as_deref(), Some("revision 2"));
    let mut capture = ws.begin_session_capture();
    ws.new_tab();
    assert_eq!(ws.capture_session_step(&mut capture).unwrap(), CaptureStatus::Stale);
    assert!(capture.finish().is_err());
}
