//! Bookmarks: a marker in its own gutter margin, toggled by click or key.

use super::sci::{self, Send, Theme, rgb};

const MARKER: usize = 1;
const MASK: usize = 1 << MARKER;

/// Left-most margin (0) holds the bookmark glyph; clicking it toggles a bookmark.
pub fn setup<S: Send>(s: &S, theme: &Theme) {
    s.send(sci::SCI_SETMARGINTYPEN, 0, sci::SC_MARGIN_SYMBOL);
    s.send(sci::SCI_SETMARGINMASKN, 0, crate::num::to_isize(MASK | 1 << super::view::MARKER_HIDDEN));
    s.send(sci::SCI_SETMARGINWIDTHN, 0, 16);
    s.send(sci::SCI_SETMARGINSENSITIVEN, 0, 1);
    s.send(sci::SCI_MARKERDEFINE, MARKER, sci::SC_MARK_BOOKMARK);
    // Hidden lines: a small boxed "+" on the line above them.
    s.send(sci::SCI_MARKERDEFINE, super::view::MARKER_HIDDEN, sci::SC_MARK_BOXPLUS);
    s.send(sci::SCI_MARKERSETFORE, super::view::MARKER_HIDDEN, rgb(0xFF, 0xFF, 0xFF));
    s.send(sci::SCI_MARKERSETBACK, super::view::MARKER_HIDDEN, rgb(0x80, 0x80, 0x80));
    let (f, b) = if theme.dark { ((0x1E, 0x1E, 0x1E), (0x56, 0x9C, 0xD6)) } else { ((0xFF, 0xFF, 0xFF), (0x1F, 0x6F, 0xE0)) };
    s.send(sci::SCI_MARKERSETFORE, MARKER, rgb(f.0, f.1, f.2));
    s.send(sci::SCI_MARKERSETBACK, MARKER, rgb(b.0, b.1, b.2));
}

pub fn current_line<S: Send>(s: &S) -> usize {
    let pos = crate::num::to_usize(s.send(sci::SCI_GETCURRENTPOS, 0, 0).max(0));
    crate::num::to_usize(s.send(sci::SCI_LINEFROMPOSITION, pos, 0).max(0))
}

pub fn is_set<S: Send>(s: &S, line: usize) -> bool {
    crate::num::to_usize(s.send(sci::SCI_MARKERGET, line, 0)) & MASK != 0
}

pub fn toggle<S: Send>(s: &S, line: usize) {
    if is_set(s, line) {
        s.send(sci::SCI_MARKERDELETE, line, crate::num::to_isize(MARKER));
    } else {
        s.send(sci::SCI_MARKERADD, line, crate::num::to_isize(MARKER));
    }
}

/// Jump to the next/previous bookmark, wrapping around. Returns false if none.
pub fn goto<S: Send>(s: &S, forward: bool) -> bool {
    let line = current_line(s);
    let total = crate::num::to_usize(sci::line_count(s).max(1));
    let found = if forward {
        let n = s.send(sci::SCI_MARKERNEXT, line + 1, crate::num::to_isize(MASK));
        if n >= 0 { n } else { s.send(sci::SCI_MARKERNEXT, 0, crate::num::to_isize(MASK)) }
    } else {
        let p = if line == 0 { -1 } else { s.send(sci::SCI_MARKERPREVIOUS, line - 1, crate::num::to_isize(MASK)) };
        if p >= 0 { p } else { s.send(sci::SCI_MARKERPREVIOUS, total - 1, crate::num::to_isize(MASK)) }
    };
    if found < 0 {
        return false;
    }
    s.send(sci::SCI_ENSUREVISIBLE, crate::num::to_usize(found), 0);
    s.send(sci::SCI_GOTOLINE, crate::num::to_usize(found), 0);
    s.send(sci::SCI_SCROLLCARET, 0, 0);
    true
}

pub fn clear_all<S: Send>(s: &S) {
    s.send(sci::SCI_MARKERDELETEALL, MARKER, 0);
}

/// All bookmarked lines (0-based), in order.
pub fn lines<S: Send>(s: &S) -> Vec<usize> {
    let mut out = Vec::new();
    let mut line = 0usize;
    loop {
        let Some(n) = next_line(s, line) else {
            return out;
        };
        out.push(n);
        line = n + 1;
    }
}

/// The first bookmarked line at or after `from`, for incremental native collection.
pub fn next_line<S: Send>(s: &S, from: usize) -> Option<usize> {
    let line = s.send(sci::SCI_MARKERNEXT, from, crate::num::to_isize(MASK));
    (line >= 0).then(|| crate::num::to_usize(line))
}

/// Flip every line: bookmarked ones lose it, the others gain it.
pub fn invert<S: Send>(s: &S) {
    for l in 0..crate::num::to_usize(sci::line_count(s).max(0)) {
        toggle(s, l);
    }
}

/// The text of the bookmarked lines, one per line, joined with `eol`.
pub fn marked_text<S: Send>(s: &S, eol: &str) -> String {
    let text = sci::get_text(s);
    lines(s)
        .into_iter()
        .filter_map(|l| {
            let a = crate::num::to_usize(s.send(sci::SCI_POSITIONFROMLINE, l, 0));
            let b = crate::num::to_usize(s.send(sci::SCI_GETLINEENDPOSITION, l, 0));
            text.get(a..b)
        })
        .collect::<Vec<_>>()
        .join(eol)
}

fn delete_line<S: Send>(s: &S, l: usize) {
    // Lines after this one may already be gone, so the count is read fresh.
    let total = crate::num::to_usize(sci::line_count(s).max(0));
    let len = crate::num::to_usize(sci::length(s).max(0));
    let start = crate::num::to_usize(s.send(sci::SCI_POSITIONFROMLINE, l, 0));
    if l + 1 < total {
        let next = crate::num::to_usize(s.send(sci::SCI_POSITIONFROMLINE, l + 1, 0));
        s.send(sci::SCI_DELETERANGE, start, crate::num::to_isize(next - start));
    } else if l > 0 {
        // The last line has no break of its own: take the previous one's.
        let prev_end = crate::num::to_usize(s.send(sci::SCI_GETLINEENDPOSITION, l - 1, 0));
        s.send(sci::SCI_DELETERANGE, prev_end, crate::num::to_isize(len - prev_end));
    } else {
        s.send(sci::SCI_DELETERANGE, 0, crate::num::to_isize(len));
    }
}

/// Delete the bookmarked lines (or, with `marked` false, all the others).
/// Returns how many lines went.
pub fn delete_lines<S: Send>(s: &S, marked: bool) -> usize {
    let total = crate::num::to_usize(sci::line_count(s).max(0));
    let doomed: Vec<usize> = if marked { lines(s) } else { (0..total).filter(|l| !is_set(s, *l)).collect() };
    s.send(sci::SCI_BEGINUNDOACTION, 0, 0);
    for l in doomed.iter().rev() {
        delete_line(s, *l);
    }
    s.send(sci::SCI_ENDUNDOACTION, 0, 0);
    doomed.len()
}

/// Replace the content of every bookmarked line with `with`.
pub fn replace_lines<S: Send>(s: &S, with: &str) -> usize {
    let marked = lines(s);
    s.send(sci::SCI_BEGINUNDOACTION, 0, 0);
    for l in marked.iter().rev() {
        let a = crate::num::to_usize(s.send(sci::SCI_POSITIONFROMLINE, *l, 0));
        let b = crate::num::to_usize(s.send(sci::SCI_GETLINEENDPOSITION, *l, 0));
        s.send(sci::SCI_SETTARGETSTART, a, 0);
        s.send(sci::SCI_SETTARGETEND, b, 0);
        s.send(sci::SCI_REPLACETARGET, with.len(), with.as_ptr() as isize);
    }
    s.send(sci::SCI_ENDUNDOACTION, 0, 0);
    marked.len()
}
