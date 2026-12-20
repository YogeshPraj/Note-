//! Per-document editor state that is not text: language, zoom, visible symbols and the begin/end-select anchor.
use super::{
    draw::Symbols,
    syntax::{Carry, Highlighter, Span},
};
use notepp_core::lang;

/// Soft-wrap related view switches.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Flow {
    pub wrap: bool,
    /// Draw the wrap marker at the end of continued rows.
    pub marks: bool,
    pub guides: bool,
}

#[derive(Debug)]
pub(super) struct State {
    pub label: &'static str,
    pub lexer: &'static str,
    /// A language chosen explicitly or from the file name is never replaced by content detection.
    pub locked: bool,
    pub zoom: i32,
    pub symbols: Symbols,
    pub anchor: Option<usize>,
    pub highlighter: Highlighter,
    pub cache: std::cell::RefCell<Carries>,
    pub marks: (u64, Vec<std::ops::Range<usize>>),
    /// Collapsed folds `(header, last hidden line)` and Hide Lines ranges, valid for `fold_lines` lines.
    pub folds: Vec<(usize, usize)>,
    pub hidden: Vec<(usize, usize)>,
    pub fold_lines: usize,
    pub flow: Flow,
    pub margins: bool,
    pub path_root: Option<std::path::PathBuf>,
    pub column_mode: bool,
    pub column_anchor: Option<usize>,
    pub column_pending: Option<usize>,
    pub completion: Option<super::complete::Popup>,
    pub call_tip: Option<super::complete::Tip>,
    /// Popup position relative to the editor surface, measured while painting.
    pub popup_anchor: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// Caret offset and visual column kept across consecutive Up/Down moves in wrapped text.
    pub sticky: Option<(usize, usize)>,
    pub minimap: super::minimap::Minimap,
    /// Where the minimap was last painted, for click-to-scroll.
    pub minimap_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
}

pub(super) const ZOOM_RANGE: std::ops::RangeInclusive<i32> = -10..=20;
/// Highlighting is skipped below this line index so a huge document never costs a full tokenize per frame.
const HIGHLIGHT_LINES: usize = 50_000;

#[derive(Debug, Default)]
pub(super) struct Carries {
    revision: u64,
    carries: Vec<Carry>,
}

impl State {
    /// Colour spans of `line`, using cached multi-line state up to that line for the current revision.
    pub(super) fn spans(&self, lines: &[String], revision: u64, line: usize) -> Vec<Span> {
        if !self.highlighter.active() || line >= HIGHLIGHT_LINES {
            return Vec::new();
        }
        let Ok(mut cache) = self.cache.try_borrow_mut() else { return Vec::new() };
        if cache.revision != revision || cache.carries.is_empty() {
            *cache = Carries { revision, carries: vec![Carry::None] };
        }
        while cache.carries.len() <= line {
            let at = cache.carries.len() - 1;
            let next = lines.get(at).map_or(Carry::None, |text| self.highlighter.tokenize(text, cache.carries[at]).1);
            cache.carries.push(next);
        }
        lines.get(line).map_or_else(Vec::new, |text| self.highlighter.tokenize(text, cache.carries[line]).0)
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            label: "Normal text",
            lexer: "null",
            locked: false,
            zoom: 0,
            symbols: Symbols::default(),
            anchor: None,
            highlighter: Highlighter::new("null", "Normal text"),
            cache: std::cell::RefCell::default(),
            marks: (0, Vec::new()),
            folds: Vec::new(),
            hidden: Vec::new(),
            fold_lines: 1,
            flow: Flow::default(),
            margins: true,
            path_root: None,
            column_mode: false,
            column_anchor: None,
            column_pending: None,
            completion: None,
            call_tip: None,
            popup_anchor: None,
            sticky: None,
            minimap: super::minimap::Minimap::default(),
            minimap_bounds: None,
        }
    }
}

impl State {
    pub(super) fn set_language(&mut self, label: &'static str, lock: bool) {
        let lexer = lang::lexer_of_label(label);
        self.label = label;
        self.lexer = lexer;
        self.locked = lock;
        self.highlighter = Highlighter::new(lexer, label);
        self.cache = std::cell::RefCell::default();
    }
}
