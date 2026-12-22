//! Document searches that run on the worker: Find Next/Previous, Replace, Replace All, Count, Find All and Mark All.
//!
//! The worker gets a snapshot of the text and selection. When it completes, the result is applied only if the document
//! still exists with the same revision and the panel terms are unchanged; otherwise it is reported and dropped.
use super::{
    engine::{self, Edit, Step},
    error::SearchError,
};
use crate::{
    application::{
        Application,
        results::{Entry, Origin, ResultSet},
    },
    rust_editor::{Editor, limits},
};
use gpui_kit::{Context, Entity, Window};
use notepp_core::search::Opts;
use std::{fmt::Write as _, io, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Step(bool),
    Replace,
    ReplaceAll,
    Count,
    FindAll,
    Mark,
    ClearMarks,
}

/// Identity of the document state a job started from.
#[derive(Clone, Copy, Debug)]
pub(super) struct Meta {
    pub(super) id: u64,
    pub(super) revision: u64,
    pub(super) generation: u64,
}

pub(super) enum Done {
    Step(Step),
    Replaced {
        edit: Edit,
        next: Step,
    },
    Edits(Vec<Edit>),
    Count(usize),
    Entries(Vec<Entry>, String),
    /// Marks, the listed entries, the summary, and whether this is Clear Marks.
    Marked(Vec<Range<usize>>, Vec<Entry>, String, bool),
}

pub(super) fn work(op: Op, text: &str, opts: &Opts, selection: &Range<usize>, eol: &str, cancel: &std::sync::atomic::AtomicBool) -> Result<Done, SearchError> {
    if text.get(selection.clone()).is_none() {
        return Err(SearchError::Stale("The selection"));
    }
    match op {
        Op::Step(forward) => engine::step(text, opts, selection, forward, cancel).map(Done::Step),
        Op::Replace => replace_one(text, opts, selection, eol, cancel),
        Op::ReplaceAll => {
            let edits = engine::replace_all(text, opts, selection, eol, cancel)?;
            limits::check_document(&engine::applied(text, &edits))?;
            Ok(Done::Edits(edits))
        }
        Op::Count => engine::count(text, opts, selection, cancel).map(Done::Count),
        Op::FindAll => {
            let listing = engine::find_all(text, opts, selection, cancel)?;
            let mut summary = super::plural(listing.total, "match", "matches");
            if !listing.complete {
                summary = format!("At least {} matches (limit reached)", engine::MAX_MATCHES);
            } else if listing.hits.len() < listing.total {
                let _ = write!(summary, "; showing the first {}", listing.hits.len());
            }
            Ok(Done::Entries(listing.hits.into_iter().map(|hit| Entry::new(hit, text, None)).collect(), summary))
        }
        Op::Mark => {
            let spans = engine::marks(text, opts, selection, cancel)?;
            let hits = engine::hits_from_spans(text, &spans[..spans.len().min(notepp_core::search::MAX_LIST)]);
            let entries = hits.into_iter().map(|hit| Entry::new(hit, text, None)).collect();
            let summary = super::plural(spans.len(), "match", "matches");
            Ok(Done::Marked(spans, entries, summary, false))
        }
        Op::ClearMarks => Ok(Done::Marked(Vec::new(), Vec::new(), "0 matches".into(), true)),
    }
}

/// Replace the selection if it is exactly a match, then find the next one; otherwise behave as Find Next.
fn replace_one(text: &str, opts: &Opts, selection: &Range<usize>, eol: &str, cancel: &std::sync::atomic::AtomicBool) -> Result<Done, SearchError> {
    let Some(edit) = engine::replace_one(text, opts, selection, eol)? else {
        return engine::step(text, opts, selection, true, cancel).map(Done::Step);
    };
    let after = engine::applied(text, std::slice::from_ref(&edit));
    limits::check_document(&after)?;
    let caret = edit.range.start + edit.with.len();
    let next = engine::step(&after, opts, &(caret..caret), true, cancel)?;
    Ok(Done::Replaced { edit, next })
}

impl Application {
    pub(super) fn search_editor(&self, id: u64) -> Option<Entity<Editor>> {
        match self.document_index(id).and_then(|index| self.pages.get(index)) {
            Some(crate::application::Page::Document(doc)) => Some(doc.editor.clone()),
            _ => None,
        }
    }

    pub(super) fn search_generation(&self, cx: &gpui_kit::App) -> u64 {
        self.search.view.as_ref().map_or(0, |view| view.read(cx).generation)
    }

    pub(super) fn search_say(&mut self, status: impl Into<String>, cx: &mut Context<Self>) {
        let status = status.into();
        if let Some(view) = &self.search.view {
            view.update(cx, |view, cx| view.say(status.clone(), cx));
        }
        self.report(status, cx);
    }

    /// Start `op` on the selected document with `opts`. Failures are reported; nothing is silently skipped.
    pub(super) fn search_job(&mut self, op: Op, opts: Opts, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report(SearchError::NoDocument, cx);
            return;
        };
        let (id, editor) = (doc.id, doc.editor.clone());
        let (meta, text, selection, eol, read_only) = editor.read_with(cx, |editor, cx| {
            let model = &editor.model;
            (
                Meta { id, revision: model.revision(), generation: self.search_generation(cx) },
                model.text(),
                model.selection(),
                model.eol().to_owned(),
                model.is_read_only(),
            )
        });
        if read_only && matches!(op, Op::Replace | Op::ReplaceAll) {
            self.report(SearchError::ReadOnly, cx);
            return;
        }
        self.run_job(
            "Searching...",
            false,
            window,
            cx,
            move |cancel| work(op, &text, &opts, &selection, &eol, cancel).map_err(io::Error::from),
            move |app, done, window, cx| app.search_done(meta, done, window, cx),
        );
    }

    pub(super) fn search_fresh(&self, meta: Meta, cx: &gpui_kit::App) -> Result<Entity<Editor>, SearchError> {
        let editor = self.search_editor(meta.id).ok_or(SearchError::Stale("The document"))?;
        if editor.read(cx).model.revision() != meta.revision {
            return Err(SearchError::Stale("The document"));
        }
        if self.search_generation(cx) != meta.generation {
            return Err(SearchError::Stale("The search terms"));
        }
        Ok(editor)
    }

    fn search_done(&mut self, meta: Meta, done: Done, window: &mut Window, cx: &mut Context<Self>) {
        let editor = match self.search_fresh(meta, cx) {
            Ok(editor) => editor,
            Err(error) => {
                self.report(error, cx);
                return;
            }
        };
        match self.search_apply(meta, &editor, done, window, cx) {
            Ok(message) => self.search_say(message, cx),
            Err(error) => self.report(error, cx),
        }
    }

    fn search_apply(&mut self, meta: Meta, editor: &Entity<Editor>, done: Done, window: &mut Window, cx: &mut Context<Self>) -> Result<String, SearchError> {
        match done {
            Done::Step(Step::Found { range, wrapped }) => {
                select_range(editor, range, window, cx)?;
                Ok(if wrapped { "Reached the end; continued from the other end.".into() } else { "Found.".into() })
            }
            Done::Step(Step::NotFound) => Ok("No match found.".into()),
            Done::Replaced { edit, next } => {
                let caret = edit.range.start + edit.with.len();
                apply_edits(editor, std::slice::from_ref(&edit), window, cx)?;
                match next {
                    Step::Found { range, .. } => select_range(editor, range, window, cx)?,
                    Step::NotFound => select_range(editor, caret..caret, window, cx)?,
                }
                Ok("Replaced 1 match.".into())
            }
            Done::Edits(edits) if edits.is_empty() => Ok("No matches to replace.".into()),
            Done::Edits(edits) => {
                apply_edits(editor, &edits, window, cx)?;
                Ok(format!("Replaced {}; Undo reverts them in one step.", super::plural(edits.len(), "match", "matches")))
            }
            Done::Count(count) => Ok(format!("{}.", super::plural(count, "match", "matches"))),
            Done::Entries(entries, summary) => {
                let revision = editor.read(cx).model.revision();
                self.search_show(ResultSet::new(Origin::Document { id: meta.id, revision }, entries, summary.clone()), cx);
                Ok(summary)
            }
            Done::Marked(spans, entries, summary, clear) => {
                self.search_mark(editor, spans, clear, cx);
                if clear {
                    return Ok("Marks cleared.".into());
                }
                self.search_apply(meta, editor, Done::Entries(entries, summary.clone()), window, cx)?;
                Ok(format!("{summary} marked."))
            }
        }
    }
}

pub(super) fn select_range(editor: &Entity<Editor>, range: Range<usize>, window: &mut Window, cx: &mut Context<Application>) -> Result<(), SearchError> {
    editor
        .update(cx, |editor, cx| {
            editor.prepare_external_edit(window, cx)?;
            editor.model.select(range)?;
            editor.changed(window, cx);
            Ok::<(), io::Error>(())
        })
        .map_err(SearchError::from)
}

/// Apply ascending edits as one atomic batch. Everything was validated against the revision the worker saw (selection and
/// edit boundaries, 8 MiB / 64 KiB budget of the whole result, CRLF integrity) and the revision is re-checked by the
/// caller, so the batch is not expected to fail; `Model::replace_all` also rejects bad ranges before changing anything.
/// There is deliberately no undo-based rollback: undoing would rewrite history the user did not ask to change.
pub(super) fn apply_edits(editor: &Entity<Editor>, edits: &[Edit], window: &mut Window, cx: &mut Context<Application>) -> Result<(), SearchError> {
    editor.update(cx, |editor, cx| {
        if editor.model.is_read_only() {
            return Err(SearchError::ReadOnly);
        }
        editor.prepare_external_edit(window, cx)?;
        let batch = edits.iter().map(|edit| (edit.range.clone(), edit.with.clone())).collect();
        let result = editor.model.replace_all(batch);
        editor.changed(window, cx);
        result.map_err(SearchError::Document)
    })
}
