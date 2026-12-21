//! Note++'s own syntax highlighting (`syntax.rs`: the language registry's keyword sets and comment syntax) for the code
//! editor surface, through its highlighter seam. The surface asks for styled ranges; colours come from its theme by the
//! usual names (keyword, string, comment...), so highlighting follows light and dark like the rest of the editor. It
//! also tells the surface what folds (`fold.rs`).
// shortcut: every edit tokenizes the whole document again (block comments and fences carry across lines), until large
// files make typing slow; then re-tokenize from the edited line until the carried state matches the old one.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope};
use gpui_kit::{Context, HighlightStyle, SharedString, Window};

use super::fold::{Hidden, candidates};
use super::syntax::{Carry, Highlighter, Kind};

pub(super) fn style_name(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Keyword => &["keyword"],
        Kind::Type => &["type"],
        Kind::Str => &["string"],
        Kind::Comment => &["comment"],
        Kind::Number => &["number"],
        Kind::Tag => &["tag", "keyword"],
        Kind::Added => &["diff.plus", "string"],
        Kind::Removed => &["diff.minus", "keyword"],
        Kind::Function => &["function"],
        Kind::Property => &["property"],
    }
}

/// The styled ranges of a whole document, in order.
struct Tokens {
    language: SharedString,
    tokenizer: Highlighter,
    spans: Vec<(Range<usize>, Kind)>,
    /// What folds: the language's lexer, the tab width (indentation blocks) and the Hide Lines ranges.
    lexer: &'static str,
    tab: usize,
    hidden: Hidden,
}

impl Tokens {
    fn scan(&mut self, text: &Rope) {
        self.spans.clear();
        if !self.tokenizer.active() {
            return;
        }
        let (mut start, mut carry) = (0, Carry::None);
        // The rope's own line iterator drops the breaks; offsets must count them.
        let whole = text.to_string();
        for full in whole.split_inclusive('\n') {
            let body = full.trim_end_matches(['\r', '\n']);
            let (spans, next) = self.tokenizer.tokenize(body, carry);
            self.spans.extend(spans.into_iter().map(|span| (start + span.range.start..start + span.range.end, span.kind)));
            carry = next;
            start += full.len();
        }
    }
}

impl InputHighlighter for Tokens {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(&mut self, _edit: Option<InputEdit>, text: &Rope, _folding: bool, _window: &mut Window, _cx: &mut Context<EditorState>) {
        self.scan(text);
    }

    fn styles(&self, range: &Range<usize>, resolver: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut runs = Vec::new();
        let mut at = range.start;
        let first = self.spans.partition_point(|(span, _)| span.end <= range.start);
        for (span, kind) in self.spans[first..].iter().take_while(|(span, _)| span.start < range.end) {
            let (start, end) = (span.start.max(range.start), span.end.min(range.end));
            if start < at || start >= end {
                continue;
            }
            if start > at {
                runs.push((at..start, HighlightStyle::default()));
            }
            let style = style_name(*kind).iter().find_map(|name| resolver.style(name)).unwrap_or_default();
            runs.push((start..end, style));
            at = end;
        }
        if at < range.end {
            runs.push((at..range.end, HighlightStyle::default()));
        }
        runs
    }

    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        let lines: Vec<String> = text.to_string().split('\n').map(|line| line.trim_end_matches('\r').to_owned()).collect();
        candidates(&lines, self.lexer, self.tab, &self.hidden)
    }
}

/// The surface's highlighter for the language `lexer` / `label` (from the language registry).
pub(super) fn factory(lexer: &'static str, label: &'static str, tab: usize, hidden: Hidden) -> InputHighlighterFactory {
    Rc::new(move |name: &str| {
        let tokenizer = Highlighter::new(lexer, label);
        let tokens = Tokens { language: SharedString::from(name.to_owned()), tokenizer, spans: Vec::new(), lexer, tab, hidden: hidden.clone() };
        Some(Box::new(tokens) as Box<dyn InputHighlighter>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named;
    impl HighlightStyleResolver for Named {
        fn style(&self, name: &str) -> Option<HighlightStyle> {
            (name == "keyword" || name == "comment").then(|| HighlightStyle { font_weight: Some(gpui_kit::FontWeight::BOLD), ..HighlightStyle::default() })
        }
    }

    #[test]
    fn runs_cover_the_range_in_order_and_carry_across_lines() {
        let mut tokens = Tokens {
            language: "rust".into(),
            tokenizer: Highlighter::new("rust", "Rust"),
            spans: Vec::new(),
            lexer: "rust",
            tab: 4,
            hidden: Hidden::default(),
        };
        let text = Rope::from("fn x() {}\r\n/* a\nb */ let y;\n");
        tokens.scan(&text);
        let runs = tokens.styles(&(0..text.len()), &Named);
        assert_eq!(runs.first().map(|r| r.0.clone()), Some(0..2), "`fn` is a keyword: {runs:?}");
        assert!(runs.windows(2).all(|w| w[0].0.end == w[1].0.start), "no gaps or overlaps");
        assert_eq!(runs.last().map(|r| r.0.end), Some(text.len()));
        let comment_end = "fn x() {}\r\n/* a\nb */".len();
        assert!(runs.iter().any(|(r, s)| r.end == comment_end && s.font_weight.is_some()), "the block comment spans two lines: {runs:?}");
    }
}
