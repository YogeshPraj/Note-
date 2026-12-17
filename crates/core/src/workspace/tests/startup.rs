use super::*;

#[test]
fn startup_restore_replaces_only_the_pristine_initial_tab() {
    let mut source = Workspace::new(FakeSci::default());
    source.new_image(crate::image::to_content(&[1, 2, 3]));
    let session = source.snapshot().unwrap();
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    assert!(ws.restore_startup(&NoUi, &session));
    assert_eq!(ws.tabs.len(), 1);
    assert!(ws.is_image());
    let id = ws.tabs[0].id;
    assert!(!ws.restore_startup(&NoUi, &session));
    assert_eq!(ws.tabs[0].id, id);

    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.tabs[0].forced_dirty = true;
    assert!(!ws.restore_startup(&NoUi, &session));
    assert!(ws.is_dirty(0));
    assert_eq!(ws.tabs.len(), 1);
}
