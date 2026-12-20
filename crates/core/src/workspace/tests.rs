use super::*;
use std::cell::{Cell, RefCell};

/// A stand-in for Scintilla that tracks which document the view shows.
#[derive(Default)]
struct FakeSci {
    shown: Cell<isize>,
    next: Cell<isize>,
    selected_zero: Cell<bool>,
    swaps: Cell<usize>,
    modified: Cell<bool>,
    released: std::rc::Rc<RefCell<Vec<isize>>>,
    scale: Cell<Option<isize>>,
    margins: RefCell<[isize; 3]>,
    readonly: RefCell<std::collections::BTreeMap<isize, bool>>,
}

impl sci::Send for FakeSci {
    fn send(&self, msg: u32, w: usize, l: isize) -> isize {
        match msg {
            sci::SCI_CREATEDOCUMENT => {
                self.next.set(self.next.get() + 1);
                self.next.get()
            }
            sci::SCI_SETDOCPOINTER => {
                // Selecting document 0 makes the real Scintilla create a stray document.
                if l == 0 {
                    self.selected_zero.set(true);
                }
                self.swaps.set(self.swaps.get() + 1);
                self.shown.set(l);
                0
            }
            sci::SCI_GETDOCPOINTER => self.shown.get(),
            sci::SCI_GETMODIFY => isize::from(self.modified.get()),
            sci::SCI_GETREADONLY => isize::from(*self.readonly.borrow().get(&self.shown.get()).unwrap_or(&false)),
            sci::SCI_SETREADONLY => {
                self.readonly.borrow_mut().insert(self.shown.get(), w != 0);
                0
            }
            sci::SCI_RELEASEDOCUMENT => {
                self.released.borrow_mut().push(l);
                0
            }
            sci::SCI_SETMARGINWIDTHN if w < 3 => {
                self.margins.borrow_mut()[w] = l;
                0
            }
            _ => 0,
        }
    }

    fn ui_percent(&self) -> Option<isize> {
        self.scale.get()
    }
}

#[test]
fn measuring_a_text_tab_while_a_whiteboard_is_active_leaves_the_view_alone() {
    // The session autosave measures every tab; with a whiteboard in front it used to put the
    // view back on the whiteboard's "document" (0), which crashed Scintilla when the tab closed.
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.new_tab();
    ws.new_whiteboard();
    let before = ws.sci.shown.get();
    assert_ne!(before, 0);
    ws.session_fingerprint();
    assert!(!ws.sci.selected_zero.get(), "the view was pointed at document 0");
    assert_eq!(ws.sci.shown.get(), before, "the view must keep showing the same document");
}

/// A user who declines every question and every password prompt.
struct NoUi;

impl Ui for NoUi {
    fn pick_open(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn confirm_save(&self, _: &str) -> Confirm {
        Confirm::Cancel
    }
    fn ask_yes_no(&self, _: &str) -> bool {
        false
    }
    fn recycle(&self, _: &Path) -> Result<(), crate::error::Error> {
        Ok(())
    }
    fn error(&self, _: &str) {}
    fn unlock(&self, _: &mut crypto::Vault, _: &str) -> bool {
        false
    }
    fn setup_encryption(&self, _: &mut crypto::Vault) -> bool {
        false
    }
}

#[test]
fn tabs_not_opened_this_time_stay_in_the_session() {
    // An encrypted tab whose password prompt is declined, and a tab of a kind this app cannot show, must be written
    // back by the next autosave: dropping them destroyed their unsaved text.
    let env = r#"{"_notepp_encrypted":true,"version":1,"alg":"AES-256-GCM","compression":"gzip","profile":"zz-test-profile","iv":"AAAA","ct":"AAAA"}"#;
    let tab = |title: &str, text: &str, encrypted: bool| SessionTab {
        title: title.into(),
        path: None,
        text: Some(text.into()),
        caret: 0,
        top: 0,
        enc: "utf8".into(),
        eol: "lf".into(),
        pinned: false,
        favourite: false,
        color: None,
        encrypted,
        kind: "text".into(),
        lang: None,
    };
    let locked = tab("secret.txt", env, true);
    let kept = vec![serde_json::json!({ "type": "drawio", "name": "flow.drawio", "content": "<mxfile>unsaved</mxfile>" })];
    let s = Session { tabs: vec![tab("new 1", "hello", false), locked.clone()], kept: kept.clone(), ..Session::default() };
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.restore(&NoUi, &s);
    assert_eq!(ws.tabs.len(), 1, "the locked tab is not opened");
    let snap = ws.snapshot().unwrap();
    assert!(snap.tabs.contains(&locked), "the locked tab's entry, encrypted text and all, is written back");
    assert_eq!(snap.kept, kept);
}

#[test]
fn failed_restores_and_reopened_paths_do_not_discard_recovery_entries() {
    let root = std::env::temp_dir().join(format!("notepp-retained-tabs-{}-{}", std::process::id(), crate::session::ticket()));
    let path = root.join("missing");
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    let template = ws.snapshot().unwrap().tabs.remove(0);
    let tabs: Vec<_> = ["text", "whiteboard", "image"]
        .into_iter()
        .map(|kind| SessionTab {
            title: kind.into(),
            kind: kind.into(),
            path: Some(path.with_extension(kind).to_string_lossy().into_owned()),
            text: None,
            ..template.clone()
        })
        .collect();
    ws.restore(&NoUi, &Session { tabs: tabs.clone(), ..Session::default() });
    for tab in &tabs {
        assert!(ws.snapshot().unwrap().tabs.contains(tab));
    }
    ws.open_doc("reopened".into(), Some(path.with_extension("text")), "", Enc::Utf8, Eol::Lf, "null");
    assert!(ws.snapshot().unwrap().tabs.contains(&tabs[0]), "opening a path cannot supersede its retained recovery entry");
}

#[test]
fn failed_save_preserves_the_document_identity_and_dirty_state() {
    let path = std::env::temp_dir().join(format!("notepp-save-adoption-{}-{}", std::process::id(), crate::session::ticket()));
    std::fs::create_dir(&path).unwrap();
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_whiteboard();
    ws.tabs[ws.active].dirty = true;
    let tab = &ws.tabs[ws.active];
    let (id, title, content) = (tab.id, tab.title.clone(), tab.content.clone());
    assert!(!ws.write_to(&NoUi, &path));
    let tab = &ws.tabs[ws.active];
    assert_eq!((tab.id, &tab.title, &tab.content), (id, &title, &content));
    assert!(tab.path.is_none() && tab.dirty);
    assert!(path.is_dir());
    std::fs::remove_dir(path).unwrap();
}

#[test]
fn malformed_page_recovery_is_retained_instead_of_opened_as_an_empty_page() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    let template = ws.snapshot().unwrap().tabs.remove(0);
    for kind in ["whiteboard", "image"] {
        let tab = SessionTab { title: format!("damaged {kind}"), kind: kind.into(), text: Some("{truncated".into()), ..template.clone() };
        ws.restore(&NoUi, &Session { tabs: vec![tab.clone()], ..Session::default() });
        assert!(ws.snapshot().unwrap().tabs.contains(&tab));
        assert!(ws.tabs.iter().all(|t| t.kind == TabKind::Text), "a damaged page must not be initialized and overwrite its recovery content");
    }
}

#[test]
fn declining_lossy_encoding_does_not_replace_the_destination() {
    let path = std::env::temp_dir().join(format!("notepp-lossy-save-{}-{}.txt", std::process::id(), crate::session::ticket()));
    std::fs::write(&path, "original").unwrap();
    let job = crate::save_job::SaveJob {
        path: path.clone(),
        content: crate::save_job::Content::Text { text: zeroize::Zeroizing::new("\u{65e5}".into()), encoding: Enc::Ansi, key: None },
    };
    assert!(matches!(NoUi.write_file(job), Err(crate::error::Error::Cancelled)));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn protected_recovery_stays_protected_if_the_disk_file_was_replaced_with_plaintext() {
    let path = std::env::temp_dir().join(format!("notepp-protected-recovery-{}-{}.txt", std::process::id(), crate::session::ticket()));
    std::fs::write(&path, "disk content").unwrap();
    let (profile, key, _) = crypto::create_profile("recovery-test").unwrap();
    let envelope = crypto::encrypt_text("unsaved protected content", &key, "txt").unwrap();
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    let template = ws.snapshot().unwrap().tabs.remove(0);
    let tab = SessionTab { path: Some(path.to_string_lossy().into_owned()), text: Some(envelope), encrypted: true, ..template };
    ws.vault.profile = Some(profile);
    ws.vault.dek = Some(key);
    ws.restore(&NoUi, &Session { tabs: vec![tab], ..Session::default() });
    assert!(ws.tabs.iter().find(|t| t.path.as_deref() == Some(&path)).unwrap().encrypted);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_closed_tree_stays_closed_in_the_session() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.new_tab();
    assert!(!ws.snapshot().unwrap().tree_hidden, "the tree shows unless the user closed it");
    ws.tree_hidden = true;
    let saved = ws.snapshot().unwrap();
    let mut next = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    next.restore(&NoUi, &saved);
    assert!(next.tree_hidden);
}

#[test]
fn with_a_probe_the_editor_never_swaps_documents() {
    // Swapping a document into the editor costs it its multiple selections and horizontal scroll, so the session
    // autosave and the tab tool tips read hidden tabs through the probe view instead.
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.new_tab();
    ws.new_tab();
    ws.attach_probe(FakeSci { shown: Cell::new(7), ..FakeSci::default() });
    let (shown, swaps) = (ws.sci.shown.get(), ws.sci.swaps.get());
    ws.session_fingerprint();
    ws.snapshot().unwrap();
    ws.tab_preview(0, 3, 10);
    assert_eq!(ws.sci.swaps.get(), swaps, "the editor's document was swapped");
    assert_eq!(ws.sci.shown.get(), shown);
    let probe = ws.probe.as_ref().map(|(p, idle)| (p.shown.get(), *idle));
    assert_eq!(probe, Some((7, 7)), "the probe must rest on its own document again");
}

#[test]
fn moving_a_tab_keeps_it_in_its_group() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    for _ in 0..3 {
        ws.new_tab();
    }
    ws.toggle_pin(0);
    ws.activate(1);
    assert!(!ws.move_tab(-1), "an unpinned tab moved into the pinned group");
    assert!(ws.move_tab(1));
    ws.activate(0);
    assert!(!ws.move_tab(1), "a pinned tab moved among the unpinned ones");
    assert!(ws.tabs[0].pinned && !ws.tabs[1].pinned && !ws.tabs[2].pinned);
}

#[test]
fn thousands_separators() {
    assert_eq!((commafy(0), commafy(999), commafy(1000), commafy(22_187_160)), ("0".into(), "999".into(), "1,000".into(), "22,187,160".into()));
}

#[test]
fn sort_order_by_each_field() {
    let key = |name: &str, path: &str, kind: &str, len, modified| SortKeys { name: name.into(), path: path.into(), kind: kind.into(), len, modified };
    let keys = vec![
        key("b.txt", "C:\\z\\b.txt", "Rust", 30, 5),
        key("A.txt", "C:\\y\\A.txt", "Normal Text", 10, 9),
        key("c.txt", "", "Normal Text", 20, 0),
        key("d.txt", "C:\\a\\d.txt", "Normal Text", 20, 7),
    ];
    assert_eq!(sort_order(&keys, SortField::Name, false), vec![1, 0, 2, 3]);
    assert_eq!(sort_order(&keys, SortField::Name, true), vec![3, 2, 0, 1]);
    assert_eq!(sort_order(&keys, SortField::Path, false), vec![2, 3, 1, 0]);
    assert_eq!(sort_order(&keys, SortField::Type, false), vec![2, 3, 1, 0]);
    // Equal lengths fall back to the path.
    assert_eq!(sort_order(&keys, SortField::Length, false), vec![1, 2, 3, 0]);
    assert_eq!(sort_order(&keys, SortField::Modified, true), vec![1, 3, 0, 2]);
}

#[test]
fn close_targets_cover_every_menu_option() {
    let dirty = [false, true, false, false, true];
    assert_eq!(close_targets(CloseOp::All, 2, &dirty), vec![0, 1, 2, 3, 4]);
    assert_eq!(close_targets(CloseOp::AllButActive, 2, &dirty), vec![0, 1, 3, 4]);
    assert_eq!(close_targets(CloseOp::ToTheLeft, 2, &dirty), vec![0, 1]);
    assert_eq!(close_targets(CloseOp::ToTheRight, 2, &dirty), vec![3, 4]);
    assert_eq!(close_targets(CloseOp::Unchanged, 2, &dirty), vec![0, 2, 3]);
}

#[test]
fn close_targets_edges() {
    assert!(close_targets(CloseOp::ToTheLeft, 0, &[false, false]).is_empty());
    assert!(close_targets(CloseOp::ToTheRight, 1, &[false, false]).is_empty());
    assert!(close_targets(CloseOp::AllButActive, 0, &[false]).is_empty());
    assert!(close_targets(CloseOp::All, 0, &[]).is_empty());
}

#[test]
fn recent_list_is_deduped_newest_first_and_capped() {
    let mut l = Vec::new();
    for n in 0..12 {
        push_recent(&mut l, Path::new(&format!("C:\\f{n}.txt")), 10);
    }
    assert_eq!(l.len(), 10);
    assert_eq!(l[0], PathBuf::from("C:\\f11.txt"));
    push_recent(&mut l, Path::new("C:\\f5.txt"), 10);
    assert_eq!(l[0], PathBuf::from("C:\\f5.txt"));
    assert_eq!(l.iter().filter(|p| p.as_path() == Path::new("C:\\f5.txt")).count(), 1);
    assert_eq!(l.len(), 10);
}

#[test]
fn margins_follow_the_display_scale() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    let at_100 = ws.margin_widths(&ws.sci);
    ws.set_ui_percent(150);
    let at_150 = ws.margin_widths(&ws.sci);
    assert_eq!(at_100.map(|w| w * 3 / 2), at_150);
    ws.set_ui_percent(50);
    assert_eq!(ws.margin_widths(&ws.sci), at_100, "a scale under 100% is not a display scale");
}

mod agent;
mod agent_pages;
mod brain;
mod capture;
mod dock;
mod float_views;
mod floats;
mod image;
mod library;
mod lifecycle;
mod word;

#[test]
fn a_saved_file_can_be_marked_a_favourite_and_unmarked() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.new_tab();
    ws.tabs[0].path = Some(PathBuf::from("C:\\work\\a.txt"));
    assert!(!ws.active_is_favourite());
    assert!(ws.toggle_favourite() && ws.active_is_favourite());
    assert_eq!(ws.favourites, [PathBuf::from("C:\\work\\a.txt")]);
    let file = std::env::temp_dir().join(format!("notepp_fav_{}.json", std::process::id()));
    ws.snapshot().unwrap().save(&file).unwrap();
    let back = Session::load(&file).unwrap().unwrap();
    let _ = std::fs::remove_file(&file);
    assert_eq!(back.favourites, ["C:\\work\\a.txt"], "favourites survive a restart");
    assert!(ws.toggle_favourite() && ws.favourites.is_empty());
}

#[test]
fn an_unsaved_tab_is_a_favourite_until_it_is_closed_or_saved_under_a_name() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), ..FakeSci::default() });
    ws.new_tab();
    ws.new_tab();
    ws.activate(1);
    let title = ws.tabs[1].title.clone();
    assert!(ws.toggle_favourite() && ws.active_is_favourite());
    assert_eq!(ws.favourite_list(), [(title, "Not saved yet".to_string())]);
    // Saved under a name: listed by the file name from then on, and it stays after the tab is closed.
    ws.adopt_path(PathBuf::from("C:\\work\\notes.txt"));
    assert!(!ws.tabs[1].favourite);
    assert_eq!(ws.favourite_list(), [("notes.txt".to_string(), "C:\\work\\notes.txt".to_string())]);
    // Another unsaved favourite that is closed: gone from the list.
    ws.activate(0);
    assert!(ws.toggle_favourite());
    assert_eq!(ws.favourite_list().len(), 2);
    ws.remove_tab(0, false);
    assert_eq!(ws.favourite_list().len(), 1);
}
