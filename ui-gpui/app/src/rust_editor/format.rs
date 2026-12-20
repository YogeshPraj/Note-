//! Comment toggling and Markdown formatting over the authoritative model.
use super::{Editor, ops};
use notepp_core::{
    commands as c,
    edit::{self, CommentMode, Scope},
    mdformat, tables,
};
use std::io;

pub(super) const COMMENT_COMMANDS: &[usize] = &[c::ID_COMMENT, c::ID_CMT_LINE, c::ID_UNCMT_LINE, c::ID_CMT_BLOCK, c::ID_UNCMT_BLOCK];

pub(super) const MARKDOWN_COMMANDS: &[usize] = &[
    c::ID_MD_BOLD,
    c::ID_MD_ITALIC,
    c::ID_MD_STRIKE,
    c::ID_MD_CODE,
    c::ID_MD_H1,
    c::ID_MD_H2,
    c::ID_MD_H3,
    c::ID_MD_H4,
    c::ID_MD_H5,
    c::ID_MD_H6,
    c::ID_MD_QUOTE,
    c::ID_MD_BULLET,
    c::ID_MD_NUMBERED,
    c::ID_MD_TASK,
    c::ID_MD_LINK,
    c::ID_MD_IMAGE,
    c::ID_MD_TABLE,
    c::ID_MD_CODEBLOCK,
    c::ID_MD_RULE,
];

impl Editor {
    pub(super) fn comment_command(&mut self, id: usize) -> io::Result<()> {
        let syntax = edit::comment_syntax(self.state.label, self.state.lexer);
        let column_zero = self.state.label == "Fortran (fixed form)";
        let mode = match id {
            c::ID_CMT_LINE => CommentMode::Comment,
            c::ID_UNCMT_LINE => CommentMode::Uncomment,
            _ => CommentMode::Toggle,
        };
        let eol = self.model.eol().to_owned();
        let single = |editor: &mut Self, mode| {
            let single = |text: &str| edit::comment_single(text, &eol, syntax, mode, column_zero).unwrap_or_else(|| text.to_owned());
            if edit::comment_single("x", &eol, syntax, mode, column_zero).is_none() {
                return Err(io::Error::other("This language has no comment syntax."));
            }
            editor.apply_lines(Scope::CurrentLine, false, &single)
        };
        match id {
            c::ID_CMT_BLOCK if !syntax.start.is_empty() && !syntax.end.is_empty() => self.stream_comment(syntax.start, syntax.end),
            c::ID_CMT_BLOCK => single(self, CommentMode::Comment),
            c::ID_UNCMT_BLOCK if !syntax.start.is_empty() && !syntax.end.is_empty() => self.stream_uncomment(syntax.start, syntax.end),
            c::ID_UNCMT_BLOCK => single(self, CommentMode::Uncomment),
            _ => single(self, mode),
        }
    }

    fn stream_comment(&mut self, start: &str, end: &str) -> io::Result<()> {
        let mut range = self.model.selection();
        if range.is_empty() {
            let line = self.model.caret_position().line;
            let text = &self.model.lines()[line];
            let lead = text.len() - text.trim_start().len();
            range = self.model.line_start(line)? + lead..self.model.line_end(line)?;
            if range.is_empty() {
                return Err(io::Error::other("Nothing to change."));
            }
        }
        let text = edit::stream_comment(&self.model.text_in(range.clone())?, start, end);
        self.replace_selecting(range, &text)
    }

    fn stream_uncomment(&mut self, start: &str, end: &str) -> io::Result<()> {
        let range = self.model.selection();
        let text = self.model.text();
        let Some((from, to, inner)) = edit::undo_stream_comment(&text, (range.start, range.end), start, end) else {
            return Err(io::Error::other("No block comment found at the selection."));
        };
        self.replace_selecting(from..to, &inner)
    }

    pub(super) fn markdown_command(&mut self, id: usize) -> io::Result<()> {
        if self.state.lexer != "markdown" {
            return Err(io::Error::other("Choose the Markdown language to use Markdown formatting."));
        }
        let Some(format) = tables::md_fmt(id) else { return Err(io::Error::other("Unknown Markdown command.")) };
        let range = self.model.selection();
        let result = mdformat::apply(format, &self.model.text(), (range.start, range.end), self.model.eol());
        super::limits::check_replacement(&self.model, &(result.start..result.end), &result.text)?;
        self.model.replace_exact(result.start..result.end, &result.text)?;
        self.model.select(result.sel.0..result.sel.1).or_else(|_| self.model.select(result.start..result.start))
    }

    pub(super) fn is_line_command(id: usize) -> bool {
        ops::LINE_COMMANDS.contains(&id)
    }
}
