//! Command routing for the editor-owned original command ids, their enabled/checked state and the language and view helpers.
use super::{
    Editor, column, complete,
    draw::Symbols,
    fold, format, marks, minimap, ops,
    state::{State, ZOOM_RANGE},
    styles,
};
use notepp_core::{commands as c, lang};
use std::{io, path::Path};

const EOL_COMMANDS: &[usize] = &[c::ID_EOL_CRLF, c::ID_EOL_LF, c::ID_EOL_CR];
const SYMBOLS: &[usize] = &[c::ID_SYM_WS, c::ID_SYM_EOL, c::ID_SYM_CTRL, c::ID_SYM_NONPRINT, c::ID_SYM_ALL];
const VIEW: &[usize] = &[c::ID_ZOOMIN, c::ID_ZOOMOUT, c::ID_ZOOMRESET];
const LAYOUT: &[usize] = &[c::ID_WRAP, c::ID_SYM_INDENT, c::ID_SYM_WRAP];
const BASIC: &[usize] = &[
    c::ID_UNDO,
    c::ID_REDO,
    c::ID_SELALL,
    c::ID_COPY,
    c::ID_CUT,
    c::ID_PASTE,
    c::ID_READONLY,
    c::ID_L_DUP,
    c::ID_L_DEL,
    c::ID_L_CUT,
    c::ID_L_COPY,
    c::ID_L_UP,
    c::ID_L_DOWN,
    c::ID_L_TRANSPOSE,
    c::ID_L_INS_ABOVE,
    c::ID_L_INS_BELOW,
    c::ID_INDENT_INC,
    c::ID_INDENT_DEC,
    c::ID_DELETE,
    c::ID_B64_ENC,
    c::ID_B64_DEC,
    c::ID_URL_ENC,
    c::ID_URL_DEC,
    c::ID_JSON_PRETTY,
    c::ID_JSON_MIN,
    c::ID_XML_PRETTY,
    c::ID_XML_MIN,
];

/// Whether the editor itself implements `id`; other ids go to the application.
pub(crate) fn handles(id: usize) -> bool {
    families().iter().any(|family| family.contains(&id)) || is_language(id) || fold::handles(id) || styles::handles(id)
}

fn families() -> [&'static [usize]; 14] {
    [
        LAYOUT,
        minimap::COMMANDS,
        BASIC,
        ops::LINE_COMMANDS,
        ops::CASE_COMMANDS,
        format::COMMENT_COMMANDS,
        format::MARKDOWN_COMMANDS,
        marks::MARK_COMMANDS,
        EOL_COMMANDS,
        SYMBOLS,
        VIEW,
        fold::COMMANDS,
        column::COMMANDS,
        complete::COMMANDS,
    ]
}

/// Every supported command id, for building enabled-state tables.
pub(crate) fn command_ids() -> Vec<usize> {
    let all = families().iter().flat_map(|family| family.iter().copied()).collect::<Vec<_>>();
    all.into_iter().chain(fold::level_ids()).chain(styles::ids()).chain((0..lang::LANGUAGES.len()).map(|index| c::ID_LANG_BASE + index)).collect()
}

/// The `ID_LANG_BASE + index` family of the Language menu.
pub(crate) fn is_language(id: usize) -> bool {
    id >= c::ID_LANG_BASE && id < c::ID_LANG_BASE + lang::LANGUAGES.len()
}

impl Editor {
    pub(super) fn dispatch(&mut self, id: usize, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> Option<io::Result<()>> {
        if !handles(id) {
            return None;
        }
        self.state.anchor = self.state.anchor.filter(|_| id == c::ID_BEGIN_END_SEL);
        self.state.column_pending = self.state.column_pending.filter(|_| id == c::ID_BEGIN_END_COL);
        Some(match id {
            _ if fold::handles(id) => self.fold_command(id, cx),
            _ if styles::handles(id) => self.style_command(id, window),
            c::ID_WRAP => {
                self.state.flow.wrap = !self.state.flow.wrap;
                Ok(())
            }
            c::ID_SYM_INDENT => {
                self.state.flow.guides = !self.state.flow.guides;
                Ok(())
            }
            c::ID_SYM_WRAP => {
                self.state.flow.marks = !self.state.flow.marks;
                Ok(())
            }
            c::ID_MINIMAP => {
                self.toggle_minimap();
                Ok(())
            }
            _ if column::COMMANDS.contains(&id) => self.column_command(id),
            _ if complete::COMMANDS.contains(&id) => self.complete_command(id),
            _ if is_language(id) => self.choose_language(id - c::ID_LANG_BASE),
            _ if EOL_COMMANDS.contains(&id) => self.model.convert_eol(eol_for(id)),
            _ if SYMBOLS.contains(&id) || VIEW.contains(&id) => {
                self.view_command(id);
                Ok(())
            }
            _ if format::COMMENT_COMMANDS.contains(&id) => self.comment_command(id),
            _ if format::MARKDOWN_COMMANDS.contains(&id) => self.markdown_command(id),
            _ if marks::MARK_COMMANDS.contains(&id) => self.mark_command(id, window, cx),
            _ if Self::is_line_command(id) || ops::CASE_COMMANDS.contains(&id) || LINE_EDITS.contains(&id) => self.line_command(id, window),
            _ => return self.transform(id),
        })
    }

    fn choose_language(&mut self, index: usize) -> io::Result<()> {
        let (label, _) = lang::LANGUAGES.get(index).ok_or_else(|| io::Error::other("Unknown language."))?;
        self.set_language(label);
        Ok(())
    }

    fn view_command(&mut self, id: usize) {
        let state: &mut State = &mut self.state;
        match id {
            c::ID_ZOOMIN => state.zoom = (state.zoom + 1).min(*ZOOM_RANGE.end()),
            c::ID_ZOOMOUT => state.zoom = (state.zoom - 1).max(*ZOOM_RANGE.start()),
            c::ID_ZOOMRESET => state.zoom = 0,
            c::ID_SYM_WS => state.symbols.whitespace = !state.symbols.whitespace,
            c::ID_SYM_EOL => state.symbols.eol = !state.symbols.eol,
            c::ID_SYM_CTRL => state.symbols.control = !state.symbols.control,
            _ => {
                let all = state.symbols.whitespace && state.symbols.eol && state.symbols.control;
                state.symbols = Symbols { whitespace: !all, eol: !all, control: !all };
            }
        }
    }

    /// Choose the language and lock it against content detection.
    pub(crate) fn set_language(&mut self, label: &str) {
        if let Some((label, _)) = lang::LANGUAGES.iter().find(|(name, _)| *name == label) {
            self.state.set_language(label, true);
        }
    }

    /// Pick the language from a saved file name; the choice is locked.
    pub(crate) fn set_path_language(&mut self, path: Option<&Path>) {
        self.state.path_root = path.and_then(Path::parent).map(Path::to_path_buf);
        let lexer = path.and_then(|path| path.extension()).and_then(|ext| ext.to_str()).map_or("null", notepp_core::lexer::lexer_for_extension);
        self.state.set_language(lang::label_for(lexer, path), path.is_some());
    }

    /// Detect the language of pasted text in an unlocked plain-text document.
    pub(super) fn detect_language_of(&mut self, pasted: &str) {
        if !self.state.locked
            && self.state.lexer == "null"
            && pasted.len() >= 12
            && let Some(label) = notepp_core::detect::detect_language(pasted)
        {
            self.state.set_language(label, false);
        }
    }

    pub(crate) fn language_label(&self) -> &'static str {
        self.state.label
    }

    /// The text's size as a share of the configured one, for the status bar. A zoom step is one pixel; a point is 4/3 of one.
    pub(crate) fn zoom(&self) -> i32 {
        self.state.zoom
    }

    pub(crate) fn set_zoom(&mut self, zoom: i32, cx: &mut gpui_kit::Context<Self>) {
        self.state.zoom = zoom.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
        cx.notify();
    }

    pub(crate) fn zoom_percent(&self) -> i32 {
        let size = self.settings.font_size.max(1) * 4;
        (size + self.state.zoom * 3) * 100 / size
    }

    pub(crate) fn overtype(&self) -> bool {
        self.model.is_overtype()
    }

    /// Show or hide the line-number, fold and bookmark margin of this view (distraction-free mode).
    pub(crate) fn set_margins_visible(&mut self, visible: bool, cx: &mut gpui_kit::Context<Self>) {
        self.state.margins = visible;
        cx.notify();
    }

    /// `(line, column)` of the caret, both 1-based, with the selected character count.
    pub(crate) fn status_position(&self) -> (usize, usize, usize) {
        let caret = self.model.caret_position();
        (caret.line + 1, caret.column + 1, self.model.selected_text().chars().count())
    }

    pub(crate) fn selection_active(&self) -> bool {
        !self.model.selection().is_empty()
    }

    /// Check mark for toggle-style commands; `None` for commands without one.
    pub(crate) fn command_checked(&self, id: usize) -> Option<bool> {
        match id {
            c::ID_READONLY => Some(self.model.is_read_only()),
            c::ID_EOL_CRLF => Some(self.model.eol() == "\r\n"),
            c::ID_EOL_LF => Some(self.model.eol() == "\n"),
            c::ID_EOL_CR => Some(self.model.eol() == "\r"),
            c::ID_SYM_WS => Some(self.state.symbols.whitespace),
            c::ID_COLUMN_MODE => Some(self.state.column_mode),
            c::ID_WRAP => Some(self.state.flow.wrap),
            c::ID_SYM_INDENT => Some(self.state.flow.guides),
            c::ID_SYM_WRAP => Some(self.state.flow.marks),
            c::ID_MINIMAP => Some(self.state.minimap == minimap::Minimap::Shown),
            c::ID_SYM_EOL => Some(self.state.symbols.eol),
            c::ID_SYM_CTRL => Some(self.state.symbols.control),
            c::ID_SYM_NONPRINT | c::ID_SYM_ALL => Some(self.state.symbols.whitespace && self.state.symbols.eol && self.state.symbols.control),
            _ if is_language(id) => Some(lang::LANGUAGES.get(id - c::ID_LANG_BASE).is_some_and(|(label, _)| *label == self.state.label)),
            _ => None,
        }
    }

    /// Whether a supported command can currently act; unsupported ids are reported disabled.
    pub(crate) fn command_enabled(&self, id: usize) -> bool {
        let writable = !self.model.is_read_only();
        let selected = self.selection_active();
        match id {
            _ if !handles(id) => false,
            c::ID_UNDO => self.model.can_undo() && writable,
            c::ID_REDO => self.model.can_redo() && writable,
            c::ID_COPY => selected,
            _ if matches!(id, c::ID_CUT | c::ID_L_JOIN | c::ID_L_SPLIT) || ops::CASE_COMMANDS.contains(&id) => selected && writable,
            _ if format::MARKDOWN_COMMANDS.contains(&id) => self.state.lexer == "markdown" && writable,
            c::ID_BM_NEXT | c::ID_BM_PREV | c::ID_BM_CLEAR | c::ID_BM_COPY => !self.model.bookmarks().is_empty(),
            c::ID_BM_CUT | c::ID_BM_DELETE | c::ID_BM_DELETE_UNMARKED | c::ID_BM_PASTE => !self.model.bookmarks().is_empty() && writable,
            _ if matches!(
                id,
                c::ID_L_COPY | c::ID_SELALL | c::ID_READONLY | c::ID_BM_TOGGLE | c::ID_BM_INVERT | c::ID_BRACE_GOTO | c::ID_BRACE_SEL | c::ID_BEGIN_END_SEL
            ) || SYMBOLS.contains(&id)
                || VIEW.contains(&id)
                || LAYOUT.contains(&id)
                || minimap::COMMANDS.contains(&id)
                || is_language(id)
                || fold::handles(id)
                || column::COMMANDS.contains(&id) =>
            {
                true
            }
            _ => writable,
        }
    }
}

const LINE_EDITS: &[usize] = &[
    c::ID_L_DUP,
    c::ID_L_DEL,
    c::ID_L_CUT,
    c::ID_L_COPY,
    c::ID_L_UP,
    c::ID_L_DOWN,
    c::ID_L_TRANSPOSE,
    c::ID_L_INS_ABOVE,
    c::ID_L_INS_BELOW,
    c::ID_INDENT_INC,
    c::ID_INDENT_DEC,
    c::ID_DELETE,
];

fn eol_for(id: usize) -> &'static str {
    match id {
        c::ID_EOL_CRLF => "\r\n",
        c::ID_EOL_CR => "\r",
        _ => "\n",
    }
}
