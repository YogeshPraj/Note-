use super::*;
use crate::{
    commands as c,
    mcp::access::Level,
    registry::{self, CommandState},
};

#[test]
fn library_is_a_singleton_native_page_and_never_selects_document_zero() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    let shown = ws.sci.shown.get();
    let library = ws.open_library();
    let id = ws.tabs[library].id;
    assert!(ws.is_library() && ws.main_is_library() && ws.is_page());
    assert_eq!((ws.tabs[library].doc, ws.tabs[library].path.as_ref()), (0, None));
    ws.new_tab();
    assert_eq!(ws.open_library(), library);
    assert_eq!(ws.tabs[ws.active].id, id);
    assert_eq!(ws.tabs.len(), 3);
    assert_ne!(shown, 0);
    assert!(!ws.sci.selected_zero.get());
    ws.close(&NoUi, library);
    assert!(!ws.is_library());
    assert!(!ws.sci.selected_zero.get());
}

#[test]
fn library_cannot_dock_float_or_dispatch_document_edits() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.attach_second(FakeSci::default());
    let library = ws.open_library();
    assert!(!ws.can_dock(library) && !ws.can_float(library));
    assert!(!ws.dock_tab(library, DockSide::Right));
    assert!(!ws.float_tab(library, None));
    let state = CommandState { library: ws.is_library(), whiteboard: ws.is_page(), ..CommandState::default() };
    for id in [
        c::ID_SAVE,
        c::ID_SAVEAS,
        c::ID_SAVE_COPY,
        c::ID_PRINT,
        c::ID_PRINT_NOW,
        c::ID_ENCRYPT,
        c::ID_PASTE,
        c::ID_CUT,
        c::ID_UNDO,
        c::ID_CLEAR_RO,
        c::ID_COLUMN_MODE,
    ] {
        assert!(!registry::is_enabled(id, state), "document command {id} reached the Library");
    }
    assert!(registry::is_enabled(c::ID_LIBRARY_FOLDER, state));
    ws.activate(0);
    let state = CommandState { library: ws.is_library(), whiteboard: ws.is_page(), ..CommandState::default() };
    assert!(!registry::is_enabled(c::ID_LIBRARY_FOLDER, state));
    assert!(registry::is_enabled(c::ID_SAVE, state));
}

#[test]
fn library_is_omitted_from_recovery_without_shifting_the_active_document() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.tabs[0].path = Some(PathBuf::from("first.md"));
    ws.open_library();
    ws.new_tab();
    ws.tabs[2].path = Some(PathBuf::from("second.md"));
    let title = ws.tabs[2].title.clone();
    let snapshot = ws.snapshot().unwrap();
    assert_eq!(snapshot.tabs.len(), 2);
    assert_eq!(snapshot.active, 1);
    assert_eq!(snapshot.tabs[snapshot.active].title, title);
    assert!(snapshot.tabs.iter().all(|tab| tab.kind == "text"));
    ws.activate(1);
    assert_eq!(ws.snapshot().unwrap().tabs.len(), 2);
    assert!(!ws.sci.selected_zero.get());
}

#[test]
fn library_save_paths_refuse_before_a_picker_or_write() {
    struct SaveUi(Cell<usize>);
    impl Ui for SaveUi {
        fn pick_open(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn pick_save(&self, _: &str) -> Option<PathBuf> {
            panic!("Library must not open a Save dialog")
        }
        fn confirm_save(&self, _: &str) -> Confirm {
            Confirm::Cancel
        }
        fn ask_yes_no(&self, _: &str) -> bool {
            false
        }
        fn recycle(&self, _: &Path) -> Result<(), crate::error::Error> {
            panic!("Library must not recycle a file")
        }
        fn error(&self, _: &str) {
            self.0.set(self.0.get() + 1);
        }
        fn unlock(&self, _: &mut crypto::Vault, _: &str) -> bool {
            false
        }
        fn setup_encryption(&self, _: &mut crypto::Vault) -> bool {
            false
        }
    }
    let ui = SaveUi(Cell::new(0));
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.open_library();
    assert!(!ws.save(&ui));
    assert!(!ws.save_as(&ui));
    assert!(ws.save_copy_as(&ui).is_none());
    assert!(!ws.save_as_to(&ui, PathBuf::from("library-must-not-be-written.md")));
    assert!(!ws.write_to(&ui, Path::new("library-must-not-be-written.md")));
    assert_eq!(ui.0.get(), 5);
    assert_eq!(ws.tabs[ws.active].path, None);
}

#[test]
fn agents_cannot_treat_library_as_a_text_buffer_or_web_scene() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.open_library();
    let args = serde_json::json!({});
    assert_eq!(ws.agent_board(Level::Full, "save_document", &args).unwrap(), None);
    for tool in ["read_document", "write_document", "save_document"] {
        let error = ws.agent_call(Level::Full, tool, &args).unwrap_err();
        assert!(error.to_string().contains("library"), "{tool}: {error}");
    }
}
