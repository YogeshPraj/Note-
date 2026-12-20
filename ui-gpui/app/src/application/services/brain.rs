//! Quick Notes (the Brain): capture, capture the selection, today, search, folder and export. Notes are plain Markdown
//! files in the profile; a note that is open in a tab is edited through the tab as one undo step.
use super::{
    Application, Page,
    dialog::{Target, now},
    error::ServiceError,
};
use gpui_kit::{Context, Window};
use notepp_core::{
    brain::{self, Date, Hit, Note, Query, Source, store::Store},
    crypto::Dek,
    error::Error as CoreError,
};
use notepp_ui_gpui::{
    contract::dialog::{FileFilter, FileRequest, Icon, Request, Response},
    forms::{FormEvent, Kind, Spec, ctl},
};
use std::path::PathBuf;

const TEXT: usize = 101;
const HITS: usize = 60;

mod nav;
use nav::Spot;

fn locked(error: &CoreError) -> bool {
    matches!(error, CoreError::Locked)
}

fn explain(error: &CoreError) -> String {
    if locked(error) {
        "Quick Notes are encrypted and locked: unlock them with the protected-document password first.".into()
    } else {
        format!("Quick Notes: {error}")
    }
}

/// Today's date, for searches such as "today" and "week".
fn today() -> Date {
    Date::of(&now())
}

/// The hits for the typed query. An empty one finds nothing in a search, and the newest entries when browsing.
pub(super) fn run_query(notes: &[Note], text: &str, browse: bool) -> Vec<Hit> {
    let query: Query = brain::parse_query(text, today());
    if query.is_empty() && !browse { Vec::new() } else { brain::search(notes, &query, HITS) }
}

impl Application {
    fn brain_store(&self) -> Store {
        Store::new(brain::root(&self.profile))
    }

    pub(super) fn brain_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.brain_note_form("Quick Note", None, window, cx);
    }

    pub(super) fn brain_capture_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report(ServiceError::Missing("Select some text first."), cx);
            return;
        };
        let (model, file) = (&doc.editor.read(cx).model, doc.path.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned()));
        let selection = model.selection();
        let text = model.text().get(selection.clone()).unwrap_or_default().to_string();
        let line = model.position_at(selection.start).map_or(1, |position| position.line.saturating_add(1));
        if text.trim().is_empty() {
            self.report(ServiceError::Missing("Select some text first."), cx);
            return;
        }
        let source = file.map(|file| Source { file, line });
        self.brain_note_form("Quick Note from selection", Some((text, source)), window, cx);
    }

    fn brain_note_form(&mut self, title: &str, seed: Option<(String, Option<Source>)>, window: &mut Window, cx: &mut Context<Self>) {
        let spec = Spec {
            title,
            size: (480, 250),
            ctls: vec![
                ctl(110, Kind::Label, "What should you remember? Words with # in front of them (#deploy) are tags.", 12, 10, 456, 34),
                ctl(TEXT, Kind::MultiEdit(false), "", 12, 48, 456, 150),
            ],
            ok: "Add",
            buttons: None,
            on_change: None,
            on_apply: None,
        };
        let (initial, source) = match seed {
            Some((text, source)) => (text, source),
            None => (String::new(), None),
        };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let text = values.text(TEXT);
                    if text.trim().is_empty() {
                        return;
                    }
                    host.close(app, window, cx);
                    app.brain_add(text, source.as_ref(), window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        )
        .map(|host| host.form.update(cx, |form, cx| form.set_text(TEXT, &initial, window, cx)));
    }

    /// Add an entry to today's note, through the open tab when there is one.
    pub(super) fn brain_add(&mut self, text: &str, source: Option<&Source>, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.brain_store();
        let when = now();
        let key = match self.brain_write_key() {
            Ok(key) => key,
            Err(error) => {
                self.report(explain(&error), cx);
                return;
            }
        };
        let note = brain::note_path(&store.root);
        let open = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_ref() == Some(&note) => Some((doc.id, doc.editor.clone())),
            _ => None,
        });
        let result = match open {
            Some((id, editor)) => self.brain_add_open((&store, key.as_ref()), id, &editor, (&when, text, source), window, cx),
            None => store.add(&when, text, source, key.as_ref()).map(|_| ()).map_err(ServiceError::from),
        };
        match result {
            Ok(()) => self.report("Added to Quick Notes", cx),
            Err(ServiceError::Core(error)) => self.report(explain(&error), cx),
            Err(error) => self.report(format!("Quick Notes: {error}"), cx),
        }
    }

    fn brain_add_open(
        &mut self,
        keyed: (&Store, Option<&Dek>),
        id: u64,
        editor: &gpui_kit::Entity<crate::rust_editor::Editor>,
        entry: (&notepp_core::edit::DateTime, &str, Option<&Source>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), ServiceError> {
        let (store, key) = keyed;
        let (old, clean, revision) = editor.read_with(cx, |editor, _| (editor.model.text(), !editor.model.is_dirty(), editor.model.revision()));
        let new = brain::with_entry(&old, entry.0, entry.1, entry.2);
        let (start, tail) = brain::tail_edit(&old, &new);
        self.replace_in(Target { id, revision: Some(revision), range: Some(start..old.len()) }, tail, window, cx)?;
        if clean {
            let path = brain::note_path(&store.root);
            store.write(&path, &new, key)?;
            editor.update(cx, |editor, _| editor.model.mark_saved());
        }
        Ok(())
    }

    pub(super) fn brain_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.brain_store();
        let when = now();
        let key = match self.brain_write_key() {
            Ok(key) => key,
            Err(error) => {
                self.report(explain(&error), cx);
                return;
            }
        };
        match store.edit(key.as_ref(), &|note| brain::with_day(note, &when)) {
            Ok((path, _)) => self.open_at(path, Spot::End, window, cx),
            Err(error) => self.report(explain(&error), cx),
        }
    }

    pub(super) fn brain_folder(&mut self, cx: &mut Context<Self>) {
        let root = brain::root(&self.profile);
        let shown = std::fs::create_dir_all(&root).and_then(|()| crate::platform::services::open_folder(&root));
        if let Err(error) = shown {
            self.report(format!("Cannot open the Quick Notes folder: {error}"), cx);
        }
    }

    pub(super) fn brain_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let when = now();
        let mut request = FileRequest::new("Export Quick Notes", vec![FileFilter::new("Zip archive", &["*.zip"])]);
        request.name = format!("quick-notes-{}.zip", Date::of(&when));
        self.present(
            Request::Save(request),
            move |app, result, window, cx| match result {
                Ok(Response::Saved(Some(chosen))) => app.brain_export_to(chosen.path, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn brain_export_to(&mut self, dest: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.brain_store();
        let shown = dest.clone();
        self.spawn_job(
            move || store.export(&dest),
            move |app, result, window, cx| match result {
                Ok(count) => app.tell("Export Quick Notes", &format!("Exported {count} file(s) to {}", shown.display()), Icon::Info, window, cx),
                Err(error) => app.report(explain(&error), cx),
            },
            window,
            cx,
        );
    }

    pub(super) fn brain_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.brain_browse(false, window, cx);
    }

    /// The Quick Notes panel: the newest entries and tags, searchable, with Open jumping to the entry's line.
    pub(super) fn brain_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.brain_browse(true, window, cx);
    }
}

mod browse;
#[cfg(test)]
mod tests {
    use super::*;

    fn note(name: &str, text: &str) -> Note {
        Note { path: PathBuf::from(name), name: name.into(), text: text.into() }
    }

    #[test]
    fn an_empty_query_finds_nothing_and_words_find_notes() {
        let notes = [note("a.md", "# 2026-01-02\n\n- 10:00 deploy the #release\n")];
        assert!(matches!(run_query(&notes, "  ", false).as_slice(), []));
        assert_eq!(run_query(&notes, "  ", true).len(), 1);
        assert_eq!(run_query(&notes, "deploy", false).len(), 1);
        assert!(matches!(run_query(&notes, "nothing-here", true).as_slice(), []));
    }

    #[test]
    fn a_locked_store_is_explained_not_hidden() {
        assert!(explain(&CoreError::Locked).contains("locked"));
    }

    #[test]
    fn an_encrypted_brain_file_opens_through_the_document_storage_and_stays_locked_without_the_key() {
        use crate::storage::{Opened, load_any};
        use notepp_core::{crypto, edit::DateTime};
        use std::sync::atomic::AtomicBool;
        let root = std::env::temp_dir().join(format!("notepp_services_brain_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let key: Dek = crypto::create_profile("a test password").expect("profile").1;
        let store = Store::new(root.clone());
        let when = DateTime { year: 2026, month: 11, day: 12, weekday: 4, hour: 9, minute: 0, second: 0 };
        let (path, _) = store.add(&when, "a secret thought", None, Some(&key)).expect("add");
        let cancel = AtomicBool::new(false);
        let raw = std::fs::read_to_string(&path).expect("read");
        assert!(!raw.contains("secret"));
        assert!(matches!(load_any(&path, None, &cancel), Ok(Opened::Locked { .. })));
        let opened = load_any(&path, Some(&key), &cancel).expect("open");
        assert!(matches!(&opened, Opened::Protected(loaded) if loaded.text.contains("a secret thought")), "{opened:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
