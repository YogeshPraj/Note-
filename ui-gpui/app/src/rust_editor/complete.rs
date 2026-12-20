//! Auto-completion commands (words, functions, paths, call tip) and the Function List outline.
use super::{Editor, limits};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Styled as _, Window, component::ActiveTheme as _, div, px,
};
use notepp_core::{commands as c, complete, functions};
use std::{io, ops::Range};

pub(super) const COMMANDS: &[usize] = &[c::ID_AC_FUNC, c::ID_AC_WORD, c::ID_AC_HINT, c::ID_AC_PATH];
const VISIBLE: usize = 12;

/// The open pick-list: `span` is replaced by the chosen candidate. Valid only for `revision` with the caret at its end.
#[derive(Clone, Debug, Default)]
pub(crate) struct Popup {
    span: Range<usize>,
    candidates: Vec<String>,
    selected: usize,
    revision: u64,
}

/// A call signature shown under the caret until the text or caret changes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tip {
    text: String,
    revision: u64,
    caret: usize,
}

/// Selection after Up or Down in a list of `len` entries; it wraps around.
fn step(selected: usize, len: usize, up: bool) -> usize {
    if len == 0 {
        0
    } else if up {
        (selected + len - 1) % len
    } else {
        (selected + 1) % len
    }
}

/// Longest prefix shared by every candidate (case-sensitive, on char boundaries).
fn common_prefix(candidates: &[String]) -> String {
    let Some(first) = candidates.first() else { return String::new() };
    let mut end = first.len();
    for other in &candidates[1..] {
        end = first.char_indices().zip(other.chars()).take_while(|((_, a), b)| a == b).last().map_or(0, |((at, ch), _)| at + ch.len_utf8()).min(end);
    }
    first[..end].to_owned()
}

/// Name in front of the innermost unclosed `(` on the line, for the call tip.
fn call_name(before: &str) -> Option<&str> {
    let open = before.rfind('(')?;
    let (_, name) = complete::word_before(before, open);
    (!name.is_empty()).then_some(name)
}

impl Editor {
    /// Outline of definitions for the Function List panel: `(0-based line, name)`.
    pub(crate) fn function_list(&self) -> Vec<(usize, String)> {
        functions::extract(&self.model.text(), self.state.lexer).into_iter().map(|entry| (entry.line, entry.name)).collect()
    }

    pub(super) fn complete_command(&mut self, id: usize) -> io::Result<()> {
        let caret = self.model.cursor();
        let line = self.model.caret_position().line;
        let start = self.model.line_start(line)?;
        let text = self.model.text();
        let before = text.get(start..caret).ok_or_else(|| io::Error::other("The caret is not on a character boundary."))?.to_owned();
        if id == c::ID_AC_HINT {
            let signature = call_name(&before).and_then(|name| complete::signature_for(&text, name));
            let text = signature.ok_or_else(|| io::Error::other("No signature found for the call at the caret."))?;
            self.state.completion = None;
            self.state.call_tip = Some(Tip { text, revision: self.model.revision(), caret });
            return Ok(());
        }
        if let Some(popup) = self.live_popup().cloned() {
            self.state.completion = Some(Popup { selected: step(popup.selected, popup.candidates.len(), false), ..popup });
            return Ok(());
        }
        self.state.call_tip = None;
        let (span, candidates) = if id == c::ID_AC_PATH {
            let fragment = complete::path_fragment(&before);
            let (typed, found) = complete::path_candidates(fragment, self.state.path_root.as_deref());
            (caret - typed..caret, found)
        } else {
            let (at, prefix) = complete::word_before(&before, before.len());
            let found =
                if id == c::ID_AC_FUNC { complete::function_names(&text, prefix, start + at) } else { complete::words_with_prefix(&text, prefix, start + at) };
            (start + at..caret, found)
        };
        self.apply_candidates(span, candidates)
    }

    fn apply_candidates(&mut self, span: Range<usize>, candidates: Vec<String>) -> io::Result<()> {
        let typed = self.model.text_in(span.clone())?;
        let shared = common_prefix(&candidates);
        match candidates.as_slice() {
            [] => Err(io::Error::other("No completions found.")),
            [only] => self.complete_with(span, only),
            _ if shared.chars().count() > typed.chars().count() => {
                let end = span.start + shared.len();
                self.complete_with(span.clone(), &shared)?;
                self.open_popup(span.start..end, candidates);
                Ok(())
            }
            _ => {
                self.open_popup(span, candidates);
                Ok(())
            }
        }
    }

    fn open_popup(&mut self, span: Range<usize>, candidates: Vec<String>) {
        self.state.completion = Some(Popup { span, candidates, selected: 0, revision: self.model.revision() });
    }

    fn complete_with(&mut self, span: Range<usize>, text: &str) -> io::Result<()> {
        limits::check_replacement(&self.model, &span, text)?;
        self.model.replace_exact(span.clone(), text)?;
        let end = span.start + text.len();
        self.state.completion = None;
        self.model.select(end..end)
    }

    fn live_popup(&self) -> Option<&Popup> {
        self.state.completion.as_ref().filter(|popup| popup.revision == self.model.revision() && popup.span.end == self.model.cursor())
    }

    fn live_tip(&self) -> Option<&Tip> {
        self.state.call_tip.as_ref().filter(|tip| tip.revision == self.model.revision() && tip.caret == self.model.cursor())
    }

    /// Whether a pick-list or call tip is currently showing.
    pub(crate) fn completion_visible(&self) -> bool {
        self.live_popup().is_some() || self.live_tip().is_some()
    }

    /// Replace the typed prefix with the candidate at `index` of the open pick-list.
    fn accept_completion(&mut self, index: usize) -> io::Result<()> {
        let popup = self.live_popup().cloned().ok_or_else(|| io::Error::other("The completion list is closed."))?;
        let choice = popup.candidates.get(index).ok_or_else(|| io::Error::other("No such completion."))?;
        self.complete_with(popup.span, choice)
    }

    /// Keyboard handling while a pick-list or call tip shows; true when the key was consumed.
    pub(super) fn popup_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if key == "escape" && self.completion_visible() {
            (self.state.completion, self.state.call_tip) = (None, None);
            cx.notify();
            return true;
        }
        let Some(popup) = self.live_popup().cloned() else { return false };
        match key {
            "up" | "down" => {
                self.state.completion = Some(Popup { selected: step(popup.selected, popup.candidates.len(), key == "up"), ..popup });
                cx.notify();
            }
            "enter" | "tab" => self.pick_completion(popup.selected, window, cx),
            _ => return false,
        }
        true
    }

    fn pick_completion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.accept_completion(index) {
            Self::error(error, cx);
        }
        self.changed(window, cx);
    }

    /// Record where the popup belongs, relative to the editor surface; repaint once when it moved.
    pub(super) fn sync_popup_anchor(&mut self, cx: &mut Context<Self>) {
        let anchor = if self.completion_visible() { self.popup_position() } else { None };
        if anchor != self.state.popup_anchor {
            self.state.popup_anchor = anchor;
            cx.notify();
        }
    }

    fn popup_position(&self) -> Option<gpui_kit::Point<gpui_kit::Pixels>> {
        let origin = self.layout.bounds?.origin;
        let caret = self.range_bounds(self.model.cursor()..self.model.cursor())?;
        Some(gpui_kit::point(caret.left() - origin.x, caret.bottom() - origin.y))
    }

    /// The pick-list or call-tip box for `render`, absolutely positioned under the caret.
    pub(super) fn completion_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let anchor = self.state.popup_anchor?;
        let theme = cx.theme();
        let (background, foreground, border, active) = (theme.background, theme.foreground, theme.border, theme.list_active);
        let frame = div().absolute().left(anchor.x).top(anchor.y).min_w(px(160.)).border_1().border_color(border).bg(background).text_color(foreground);
        if let Some(popup) = self.live_popup() {
            let first = popup.selected.saturating_sub(VISIBLE - 1);
            let rows = popup.candidates.iter().enumerate().skip(first).take(VISIBLE).map(|(index, text)| {
                div()
                    .px_2()
                    .bg(if index == popup.selected { active } else { background })
                    .on_mouse_down(MouseButton::Left, cx.listener(move |editor, _, window, cx| editor.pick_completion(index, window, cx)))
                    .child(text.clone())
            });
            return Some(frame.flex().flex_col().children(rows).into_any_element());
        }
        self.live_tip().map(|tip| frame.px_2().child(tip.text.clone()).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_prefix_respects_char_boundaries() {
        let words = ["héllo_a".to_owned(), "héllo_b".to_owned(), "hélium".to_owned()];
        assert_eq!(common_prefix(&words), "hél");
        assert_eq!(common_prefix(&[]), "");
    }

    #[test]
    fn call_name_finds_the_open_call() {
        assert_eq!(call_name("let x = add(1, "), Some("add"));
        assert_eq!(call_name("no call"), None);
    }

    #[test]
    fn list_selection_wraps_in_both_directions() {
        assert_eq!(step(0, 3, true), 2);
        assert_eq!(step(2, 3, false), 0);
        assert_eq!(step(0, 0, false), 0);
    }
}
