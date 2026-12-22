//! Search workflows of the GPUI application: Find/Replace, Mark, Incremental, Select-and-Find, Find in Files and results.
//!
//! Integration (parent `Application`):
//! - field `search: search::SearchState` (`Default`) replacing the old `find` field, plus `mod find_files; mod results;`
//! - dispatch: `if search::COMMANDS.contains(&id) { self.search_command(id, window, cx); return; }`
//! - enabled state: `search_enabled(id, cx)`; after any file open finishes (e.g. in `sync`): `search_after_open(window, cx)`
//!
//! Limits: documents stay within the 8 MiB / 64 KiB-line checkpoint (checked before every replace is applied); one
//! operation handles at most [`engine::MAX_MATCHES`] matches and Find in Files at most 5000 hits, 100000 files and
//! 8 MiB per file. Workers run through `run_job` (cancel = `ID_CANCEL_FILE_WORK`); a cancelled or stale completion is
//! reported and never applied.
mod chars;
pub(crate) mod engine;
pub(crate) mod error;
mod files;
mod marks;
mod ops;
mod panel;
mod replace_files;
pub(crate) mod settings;
mod state;
mod tabs;
mod view;

use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::commands as c;
use settings::Mode;

pub(crate) use state::SearchState;

/// "1 match", "2 matches": a count with the word that fits it.
pub(crate) fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {many}") }
}

/// Longest selection Select and Find will use as a search term.
const MAX_TOKEN: usize = 4096;

/// Commands handled by [`Application::search_command`].
pub(super) const COMMANDS: &[usize] = &[
    c::ID_FIND,
    c::ID_REPLACE,
    c::ID_FINDNEXT,
    c::ID_FINDPREV,
    c::ID_FIF,
    c::ID_MARK,
    c::ID_SEL_FIND_NEXT,
    c::ID_SEL_FIND_PREV,
    c::ID_VOL_NEXT,
    c::ID_VOL_PREV,
    c::ID_INCR,
    c::ID_RESULTS,
    c::ID_NEXT_RESULT,
    c::ID_PREV_RESULT,
    c::ID_FIND_CHARS,
];

impl Application {
    /// Runs a search command. True for every id in [`COMMANDS`] (failures are reported), false for any other id.
    pub(super) fn search_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match id {
            c::ID_FIND => self.open_search(Mode::Find, window, cx),
            c::ID_REPLACE => self.open_search(Mode::Replace, window, cx),
            c::ID_FIF => self.open_search(Mode::InFiles, window, cx),
            c::ID_MARK => self.open_search(Mode::Mark, window, cx),
            c::ID_INCR => self.open_search(Mode::Incremental, window, cx),
            c::ID_RESULTS => self.toggle_search(window, cx),
            c::ID_FINDNEXT | c::ID_FINDPREV => self.search_find(id == c::ID_FINDPREV, window, cx),
            c::ID_SEL_FIND_NEXT | c::ID_SEL_FIND_PREV => self.search_token(id == c::ID_SEL_FIND_NEXT, true, window, cx),
            c::ID_VOL_NEXT | c::ID_VOL_PREV => self.search_token(id == c::ID_VOL_NEXT, false, window, cx),
            c::ID_NEXT_RESULT | c::ID_PREV_RESULT => self.search_step_result(id == c::ID_NEXT_RESULT, window, cx),
            c::ID_FIND_CHARS => self.search_chars(window, cx),
            _ => return false,
        }
        true
    }

    /// Whether the command can run now: text commands need a selected document and no running job.
    pub(super) fn search_enabled(&self, id: usize, cx: &Context<Self>) -> bool {
        if !COMMANDS.contains(&id) {
            return false;
        }
        match id {
            c::ID_RESULTS => true,
            c::ID_NEXT_RESULT | c::ID_PREV_RESULT => {
                self.search.view.as_ref().is_some_and(|view| view.read(cx).results.as_ref().is_some_and(|set| !set.entries.is_empty()))
            }
            c::ID_FIF => !self.busy(),
            _ => self.document().is_some() && !self.busy(),
        }
    }

    /// Select and Find Next/Previous (`remember`) and the Volatile variants (which leave the panel's terms alone):
    /// the selection, or the word at the caret, is searched with plain-text options and wrapping.
    fn search_token(&mut self, forward: bool, remember: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.document().map(|doc| doc.editor.clone()) else {
            self.report(error::SearchError::NoDocument, cx);
            return;
        };
        let token = editor.read_with(cx, |editor, _| {
            let selection = editor.model.selection();
            let text = editor.model.text();
            let range = if selection.is_empty() { engine::word_at(&text, selection.start) } else { Some(selection) };
            range.and_then(|range| text.get(range)).filter(|token| token.len() <= MAX_TOKEN).map(str::to_owned)
        });
        let Some(token) = token else {
            self.report("Put the caret in a word, or select a short piece of text, first.", cx);
            return;
        };
        let view = self.search_view(window, cx);
        if remember {
            view.update(cx, |view, cx| view.set_token(&token, window, cx));
        }
        let opts = view.read(cx).settings(cx).token(token);
        self.search_job(ops::Op::Step(forward), opts, window, cx);
    }
}
