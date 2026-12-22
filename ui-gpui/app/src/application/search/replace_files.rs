//! Replace in Files: Find in Files' walk, then each matching file is rewritten in place on the worker.
//!
//! A file is written only if it is unchanged since it was searched and its bytes decode and re-encode exactly, so no
//! file changes encoding, byte-order mark or line breaks. Files open in a tab are changed in the tab instead (undoable,
//! left unsaved). Cancelling stops between files; files already written stay written.
use super::{
    engine,
    error::SearchError,
    ops::{self, select_range},
    settings::Settings,
};
use crate::{
    application::{
        Application, Page,
        find_files::{self, Progress, Query},
        results::Stamp,
    },
    rust_editor::limits,
};
use gpui_kit::{Context, Window};
use notepp_core::{doc, files, search::Opts};
use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Request, Response};
use std::{
    collections::HashSet,
    fmt::Write as _,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug, Default)]
struct Replaced {
    files: usize,
    matches: usize,
    /// Matching files that are open in a tab; the tab is changed instead of the file.
    open: Vec<PathBuf>,
    skipped: Vec<(PathBuf, String)>,
    cancelled: bool,
}

fn eol_text(eol: doc::Eol) -> &'static str {
    match eol {
        doc::Eol::Crlf => "\r\n",
        doc::Eol::Lf => "\n",
        doc::Eol::Cr => "\r",
    }
}

/// Replace every match in one file; the number replaced, or why the file was left alone.
fn replace_file(path: &Path, stamp: Option<Stamp>, opts: &Opts, cancel: &AtomicBool) -> Result<usize, String> {
    if Stamp::of(path).ok() != stamp {
        return Err("changed since it was searched".into());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let (text, enc, eol) = doc::decode(&bytes);
    if doc::encode(&text, enc) != bytes {
        return Err("cannot be saved byte for byte in its encoding".into());
    }
    let edits = engine::replace_all(&text, opts, &(0..0), eol_text(eol), cancel).map_err(|error| error.to_string())?;
    if edits.is_empty() {
        return Ok(0);
    }
    let after = engine::applied(&text, &edits);
    limits::check_document(&after).map_err(|error| error.to_string())?;
    files::atomic_write_cancellable(path, &doc::encode(&after, enc), &|| cancel.load(Ordering::Relaxed)).map_err(|error| error.to_string())?;
    Ok(edits.len())
}

fn replace_all_files(query: &Query, open: &HashSet<PathBuf>, cancel: &AtomicBool, progress: &Progress) -> Result<Replaced, SearchError> {
    let outcome = find_files::run_with(query, cancel, progress)?;
    if outcome.truncated {
        return Err(SearchError::Document(io::Error::other(
            "Too many matches or files to replace safely; nothing was replaced. Narrow the folder or filters.",
        )));
    }
    let mut seen = HashSet::new();
    let targets: Vec<(PathBuf, Option<Stamp>)> =
        outcome.entries.into_iter().filter_map(|entry| entry.path.map(|path| (path, entry.stamp))).filter(|(path, _)| seen.insert(path.clone())).collect();
    let mut done = Replaced::default();
    for (path, stamp) in targets {
        if cancel.load(Ordering::Relaxed) {
            done.cancelled = true;
            break;
        }
        if open.contains(&path) {
            done.open.push(path);
            continue;
        }
        match replace_file(&path, stamp, &query.opts, cancel) {
            Ok(0) => {}
            Ok(count) => {
                done.files += 1;
                done.matches += count;
            }
            Err(reason) => done.skipped.push((path, reason)),
        }
    }
    Ok(done)
}

impl Application {
    /// Ask first: files that are not open cannot be undone once written.
    pub(super) fn search_replace_files(&mut self, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        let opts = &settings.opts;
        let text = format!(
            "Replace every \"{}\" with \"{}\" in the files matching {} under {}?\n\nFiles open in a tab are changed in the tab and can be undone there. Other files are saved at once and cannot be undone.",
            opts.find,
            opts.replace,
            settings.filters,
            settings.root().display()
        );
        let message = Message { title: "Replace in Files".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        let settings = settings.clone();
        self.present(
            Request::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(notepp_ui_gpui::contract::dialog::Reply::Yes)) => app.start_replace_files(&settings, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn start_replace_files(&mut self, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            self.report(SearchError::Document(io::Error::other("Another operation is running; try again when it finishes.")), cx);
            return;
        }
        let opts = Opts { in_selection: false, ..settings.opts.clone() };
        let query =
            Query { root: settings.root(), filters: settings.filters.clone(), recursive: settings.recursive, hidden: settings.hidden, opts: opts.clone() };
        let open: HashSet<PathBuf> = self.pages.iter().filter_map(|page| if let Page::Document(doc) = page { doc.path.clone() } else { None }).collect();
        let progress = Arc::new(Progress::default());
        Self::watch_search(progress.clone(), window, cx);
        let finished = progress.clone();
        self.run_job_result(
            "Replacing in files...",
            window,
            cx,
            move |cancel| {
                let done = replace_all_files(&query, &open, cancel, &progress).map_err(io::Error::from);
                progress.done.store(true, Ordering::SeqCst);
                done
            },
            move |app, result, _, window, cx| {
                finished.reported.store(true, Ordering::SeqCst);
                match result {
                    Ok(done) => {
                        let message = app.replace_open_tabs(done, &opts, window, cx);
                        app.search_say(message, cx);
                    }
                    Err(error) => app.search_say(error.to_string(), cx),
                }
            },
        );
    }

    /// Matching files open in a tab: replace in the tab, as one undoable step each.
    fn replace_open_tabs(&mut self, mut done: Replaced, opts: &Opts, window: &mut Window, cx: &mut Context<Self>) -> String {
        let mut tabs = 0;
        for path in std::mem::take(&mut done.open) {
            let Some(editor) = self.pages.iter().find_map(|page| match page {
                Page::Document(doc) if doc.path.as_deref() == Some(path.as_path()) => Some(doc.editor.clone()),
                _ => None,
            }) else {
                done.skipped.push((path, "was closed during the search".into()));
                continue;
            };
            let (text, eol, read_only, selection) =
                editor.read_with(cx, |editor, _| (editor.model.text(), editor.model.eol().to_owned(), editor.model.is_read_only(), editor.model.selection()));
            if read_only {
                done.skipped.push((path, "is read-only".into()));
                continue;
            }
            let applied = engine::replace_all(&text, opts, &(0..0), &eol, &AtomicBool::new(false))
                .and_then(|edits| limits::check_document(&engine::applied(&text, &edits)).map(|()| edits).map_err(SearchError::from))
                .and_then(|edits| if edits.is_empty() { Ok(0) } else { ops::apply_edits(&editor, &edits, window, cx).map(|()| edits.len()) });
            match applied {
                Ok(0) => {}
                Ok(count) => {
                    tabs += 1;
                    done.matches += count;
                    let caret = selection.start.min(editor.read(cx).model.len());
                    if let Err(error) = select_range(&editor, caret..caret, window, cx) {
                        done.skipped.push((path, error.to_string()));
                    }
                }
                Err(error) => done.skipped.push((path, error.to_string())),
            }
        }
        summary(&done, tabs)
    }
}

fn summary(done: &Replaced, tabs: usize) -> String {
    let mut text = format!("Replaced {} in {}", super::plural(done.matches, "match", "matches"), super::plural(done.files, "file", "files"));
    if tabs > 0 {
        let _ = write!(text, " and {} (not saved; Undo in each tab reverts it)", super::plural(tabs, "open tab", "open tabs"));
    }
    if let Some((path, reason)) = done.skipped.first() {
        let _ = write!(text, "; {} skipped (first: {} {reason})", done.skipped.len(), path.display());
    }
    if done.cancelled {
        text.push_str("; cancelled, files written before that stay changed");
    }
    text.push('.');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(find: &str, replace: &str) -> Opts {
        Opts { find: find.into(), replace: replace.into(), wrap: true, ..Opts::default() }
    }

    #[test]
    fn a_file_keeps_its_encoding_and_line_breaks() {
        let dir = std::env::temp_dir().join(format!("notepp-replace-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bom.txt");
        std::fs::write(&path, b"\xEF\xBB\xBFone two\r\none\r\n").unwrap();
        let stamp = Stamp::of(&path).ok();
        assert_eq!(replace_file(&path, stamp, &opts("one", "1"), &AtomicBool::new(false)), Ok(2));
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBF1 two\r\n1\r\n");
        assert!(replace_file(&path, stamp, &opts("two", "2"), &AtomicBool::new(false)).is_err(), "a file changed since the search is left alone");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
