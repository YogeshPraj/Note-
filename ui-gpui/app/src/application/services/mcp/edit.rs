//! Agent tools that change something. Every change is one checked, undoable edit of the tab, and a read-only tab is refused.
use super::{
    Application, agent,
    tabs::{Tab, usize_of},
};
use crate::application::services::dialog::Target;
use gpui_kit::{Context, Window};
use notepp_core::{
    commands::{ID_CLOSE, ID_REDO, ID_UNDO},
    doc::Eol,
    error::Error as CoreError,
    mcp::{access::Level, args::Args, commands, text},
    search::{self, Opts},
};
use serde_json::{Value, json};
use std::ops::Range;

fn eol_of(eol: &str) -> Eol {
    match eol {
        "\r\n" => Eol::Crlf,
        "\r" => Eol::Cr,
        _ => Eol::Lf,
    }
}

/// The smallest span of `old` that becomes the matching part of `new`, so a big edit keeps the caret and undo small.
fn changed_span<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
    let mut prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !(old.is_char_boundary(prefix) && new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let room = old.len().min(new.len()) - prefix;
    let mut suffix = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
    while suffix > 0 && !(old.is_char_boundary(old.len() - suffix) && new.is_char_boundary(new.len() - suffix)) {
        suffix -= 1;
    }
    (prefix..old.len() - suffix, &new[prefix..new.len() - suffix])
}

/// Where line `line` (from 1) starts; the end of the text past the last line.
fn line_offset(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let bytes = text.as_bytes();
    let mut seen = 1;
    for (i, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' || (*byte == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            seen += 1;
            if seen == line {
                return i + 1;
            }
        }
    }
    text.len()
}

impl Application {
    pub(super) fn mcp_change(&mut self, tool: &str, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let tab = self.mcp_tab(args)?;
        if tab.editor.read(cx).model.is_read_only() {
            return Err(agent(format!("\"{}\" is read-only.", tab.title)));
        }
        let all = tab.editor.read(cx).model.text();
        let eol = eol_of(tab.editor.read(cx).model.eol());
        match tool {
            "edit_text" => self.mcp_edit_text(&tab, (&all, eol), args, window, cx),
            "insert_text" => {
                let body = text::with_eol(args.text("text")?, eol);
                let at = args.number("line")?.filter(|line| *line > 0).map_or(all.len(), |line| line_offset(&all, usize_of(line)));
                self.mcp_apply(&tab, at..at, &body, window, cx)?;
                Ok(json!({ "tab": tab.id, "inserted": body.len() }))
            }
            "write_document" => {
                let body = text::with_eol(args.text("text")?, eol);
                self.mcp_apply(&tab, 0..all.len(), &body, window, cx)?;
                Ok(json!({ "tab": tab.id, "written": body.len() }))
            }
            "replace_all" => self.mcp_replace_all(&tab, (&all, eol), args, window, cx),
            _ => self.mcp_select(&tab, &all, args, window, cx),
        }
    }

    fn mcp_apply(&mut self, tab: &Tab, range: Range<usize>, body: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), CoreError> {
        let target = Target { id: tab.id, revision: None, range: Some(range) };
        self.replace_in(target, body, window, cx).map_err(|error| agent(error.to_string()))
    }

    /// Give a new, empty tab its text.
    pub(super) fn mcp_write_all(&mut self, tab: &Tab, body: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), CoreError> {
        let eol = eol_of(tab.editor.read(cx).model.eol());
        self.mcp_apply(tab, 0..0, &text::with_eol(body, eol), window, cx)
    }

    fn mcp_edit_text(&mut self, tab: &Tab, doc: (&str, Eol), args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let (all, eol) = doc;
        let every = args.flag("all")?;
        let (old, count) = text::exact_match(all, args.text("old_text")?, eol, every)?;
        let new = text::with_eol(args.text("new_text")?, eol);
        let result = if every { all.replace(&old, &new) } else { all.replacen(&old, &new, 1) };
        let (range, body) = changed_span(all, &result);
        self.mcp_apply(tab, range, body, window, cx)?;
        Ok(json!({ "tab": tab.id, "replaced": count }))
    }

    fn mcp_replace_all(&mut self, tab: &Tab, doc: (&str, Eol), args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let (all, eol) = doc;
        let options = Opts {
            find: args.text("find")?.to_string(),
            replace: text::with_eol(args.text("replace")?, eol),
            match_case: args.flag("match_case")?,
            whole_word: args.flag("whole_word")?,
            regex: args.flag("regex")?,
            ..Opts::default()
        };
        if options.find.is_empty() {
            return Err(agent("\"find\" must not be empty."));
        }
        let found = search::replacements(all, &options)?;
        if found.is_empty() {
            return Ok(json!({ "tab": tab.id, "replaced": 0 }));
        }
        let (mut result, mut done) = (String::with_capacity(all.len()), 0);
        for (start, end, replacement) in &found {
            result.push_str(&all[done..*start]);
            result.push_str(replacement);
            done = *end;
        }
        result.push_str(&all[done..]);
        let (range, body) = changed_span(all, &result);
        self.mcp_apply(tab, range, body, window, cx)?;
        Ok(json!({ "tab": tab.id, "replaced": found.len() }))
    }

    fn mcp_select(&mut self, tab: &Tab, all: &str, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let first = args.number("start_line")?.ok_or_else(|| agent("\"start_line\" is required."))?.max(1);
        let last = args.number("end_line")?.unwrap_or(0).max(first);
        let range = line_offset(all, usize_of(first))..line_offset(all, usize_of(last).saturating_add(1));
        self.select(tab.index, window, cx);
        tab.editor
            .update(cx, |editor, cx| {
                let selected = editor.model.select(range);
                cx.notify();
                selected
            })
            .map_err(|error| agent(error.to_string()))?;
        Ok(json!({ "tab": tab.id, "first_line": first, "last_line": last }))
    }

    pub(super) fn mcp_command(&mut self, args: Args<'_>, level: Level, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let name = args.text("command")?;
        let (spec, needed) = commands::find(name).ok_or_else(|| agent(format!("Agents cannot run \"{name}\". Call list_commands.")))?;
        if needed > level {
            return Err(agent(format!("{} needs the level {}. Ask the user to choose it under Settings > AI Agents.", spec.palette, needed.label())));
        }
        let changes = commands::changes_text(spec.id);
        let mut grouped = None;
        if changes || args.number("tab")?.is_some() {
            let tab = self.mcp_tab(args)?;
            if changes && tab.editor.read(cx).model.is_read_only() {
                return Err(agent(format!("\"{}\" is read-only.", tab.title)));
            }
            if spec.id == ID_CLOSE && tab.editor.read(cx).model.is_dirty() {
                return Err(agent(format!("\"{}\" has unsaved changes. Save it first, or ask the user.", tab.title)));
            }
            self.select(tab.index, window, cx);
            grouped = (changes && !matches!(spec.id, ID_UNDO | ID_REDO)).then_some(tab.editor);
        }
        if !self.enabled(spec.id, cx) {
            return Err(agent(format!("\"{}\" cannot run right now.", spec.palette)));
        }
        // Whatever the command changes in the tab is one undo step, as when the user runs it.
        if let Some(editor) = &grouped {
            editor.update(cx, |editor, _| editor.model.begin_transaction());
        }
        self.command(spec.id, window, cx);
        if let Some(editor) = &grouped {
            editor.update(cx, |editor, _| editor.model.end_transaction());
        }
        Ok(json!({ "command": spec.palette, "ran": true }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_trimmed_to_what_differs() {
        assert_eq!(changed_span("hello world", "hello brave world"), (6..6, "brave "));
        assert_eq!(changed_span("aXb", "aYb"), (1..2, "Y"));
        assert_eq!(changed_span("same", "same"), (4..4, ""));
    }

    #[test]
    fn a_change_never_splits_a_character() {
        let (range, body) = changed_span("aé", "aè");
        assert_eq!((range, body), (1..3, "è"));
    }

    #[test]
    fn lines_start_after_any_line_ending() {
        let text = "one\r\ntwo\nthree\rfour";
        assert_eq!(line_offset(text, 1), 0);
        assert_eq!(line_offset(text, 2), 5);
        assert_eq!(line_offset(text, 3), 9);
        assert_eq!(line_offset(text, 4), 15);
        assert_eq!(line_offset(text, 9), text.len());
    }

    #[test]
    fn the_line_ending_is_the_documents() {
        assert_eq!(eol_of("\r\n"), Eol::Crlf);
        assert_eq!(eol_of("\n"), Eol::Lf);
    }
}
