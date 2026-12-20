//! Pure single-text search engine over the core regex compiler: find, replace plans, hits and marks.
//!
//! Offsets are UTF-8 byte offsets of the authoritative text model. Every scan is bounded by [`MAX_MATCHES`], observes a
//! cancellation flag and reports failures as [`SearchError`]; nothing returns an empty success for a bad pattern.
use super::error::SearchError;
use notepp_core::{
    error::Error as CoreError,
    search::{self, Hit, Opts},
};
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

/// Largest number of matches one operation works with; more is an error, never a silent truncation.
pub(crate) const MAX_MATCHES: usize = 100_000;
/// Longest preview of a result line, in bytes examined (the shown text is at most 240 characters).
const LINE_WINDOW: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Scan {
    pub spans: Vec<Range<usize>>,
    /// False when the scan stopped at the cap.
    pub complete: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Found { range: Range<usize>, wrapped: bool },
    NotFound,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub range: Range<usize>,
    pub with: String,
}

#[derive(Debug)]
pub(crate) struct Listing {
    pub hits: Vec<Hit>,
    /// Matches in scope, at least this many when `complete` is false.
    pub total: usize,
    pub complete: bool,
}

fn pattern_error(error: impl std::fmt::Display) -> SearchError {
    SearchError::Pattern(CoreError::Pattern(error.to_string()))
}

fn require_pattern(opts: &Opts) -> Result<(), SearchError> {
    if opts.find.is_empty() { Err(SearchError::Pattern(CoreError::EmptyPattern)) } else { Ok(()) }
}

fn next_boundary(text: &str, pos: usize) -> usize {
    let mut next = pos.saturating_add(1);
    while next < text.len() && !text.is_char_boundary(next) {
        next += 1;
    }
    next
}

/// The range an "in selection" operation is limited to. As in the original, an empty selection means the whole document.
pub(crate) fn scope(selection: &Range<usize>, opts: &Opts) -> Option<Range<usize>> {
    (opts.in_selection && !selection.is_empty()).then(|| selection.clone())
}

fn inside(scope: Option<&Range<usize>>, span: &Range<usize>) -> bool {
    scope.is_none_or(|range| span.start >= range.start && span.end <= range.end)
}

/// Every non-overlapping match in order; an empty match advances by one character.
pub(crate) fn scan(text: &str, opts: &Opts, cap: usize, cancel: &AtomicBool) -> Result<Scan, SearchError> {
    require_pattern(opts)?;
    let re = search::compile(opts)?;
    let mut spans = Vec::new();
    let mut pos = 0;
    while pos <= text.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(SearchError::Cancelled);
        }
        match re.find_from_pos(text, pos) {
            Ok(Some(found)) => {
                if spans.len() >= cap {
                    return Ok(Scan { spans, complete: false });
                }
                pos = if found.end() > found.start() { found.end() } else { next_boundary(text, found.end()) };
                spans.push(found.start()..found.end());
            }
            Ok(None) => break,
            Err(error) => return Err(pattern_error(error)),
        }
    }
    Ok(Scan { spans, complete: true })
}

fn complete(scan: Scan) -> Result<Vec<Range<usize>>, SearchError> {
    if scan.complete { Ok(scan.spans) } else { Err(SearchError::TooManyMatches(MAX_MATCHES)) }
}

/// Find Next / Previous from the selection, wrapping when `opts.wrap` is set.
pub(crate) fn step(text: &str, opts: &Opts, selection: &Range<usize>, forward: bool, cancel: &AtomicBool) -> Result<Step, SearchError> {
    require_pattern(opts)?;
    // A zero-length match that is already the (empty) selection must not be found again.
    let stuck = |span: &Range<usize>| selection.is_empty() && span.is_empty() && span.start == selection.start;
    if !forward {
        let spans = complete(scan(text, opts, MAX_MATCHES, cancel)?)?;
        let before = |limit: usize| spans.iter().rev().find(|span| span.end <= limit && !stuck(span)).cloned();
        return Ok(match (before(selection.start), opts.wrap) {
            (Some(range), _) => Step::Found { range, wrapped: false },
            (None, true) => before(text.len()).map_or(Step::NotFound, |range| Step::Found { range, wrapped: true }),
            (None, false) => Step::NotFound,
        });
    }
    let re = search::compile(opts)?;
    let at = |from: usize| {
        if from > text.len() {
            return Ok(None);
        }
        match re.find_from_pos(text, from) {
            Ok(found) => Ok(found.map(|found| found.start()..found.end())),
            Err(error) => Err(pattern_error(error)),
        }
    };
    let skip_stuck = |from: usize| -> Result<Option<Range<usize>>, SearchError> {
        match at(from)? {
            Some(span) if stuck(&span) => at(next_boundary(text, span.end)),
            other => Ok(other),
        }
    };
    if let Some(range) = skip_stuck(selection.end)? {
        return Ok(Step::Found { range, wrapped: false });
    }
    if opts.wrap
        && let Some(range) = skip_stuck(0)?
    {
        return Ok(Step::Found { range, wrapped: true });
    }
    Ok(Step::NotFound)
}

/// The selection when it is exactly one match, for "replace the current match".
pub(crate) fn current_match(text: &str, opts: &Opts, selection: &Range<usize>) -> Result<bool, SearchError> {
    require_pattern(opts)?;
    let re = search::compile(opts)?;
    match re.find_from_pos(text, selection.start) {
        Ok(found) => Ok(found.is_some_and(|found| found.start() == selection.start && found.end() == selection.end)),
        Err(error) => Err(pattern_error(error)),
    }
}

/// Line-annotated hits for ascending spans, as the original Find All list shows them.
pub(crate) fn hits_from_spans(text: &str, spans: &[Range<usize>]) -> Vec<Hit> {
    // A classic Mac document breaks its lines with a lone CR and has no LF at all.
    let brk = if !text.contains('\n') && text.contains('\r') { '\r' } else { '\n' };
    let (mut line, mut line_start, mut scanned) = (1usize, 0usize, 0usize);
    let mut hits = Vec::with_capacity(spans.len().min(search::MAX_LIST));
    for span in spans {
        line += text[scanned..span.start].matches(brk).count();
        if let Some(newline) = text[scanned..span.start].rfind(brk) {
            line_start = scanned + newline + 1;
        }
        scanned = span.start;
        hits.push(Hit { path: None, line, start: span.start, end: span.end, text: line_preview(text, line_start) });
    }
    hits
}

pub(crate) fn line_preview(text: &str, line_start: usize) -> String {
    let mut end = text.len().min(line_start.saturating_add(LINE_WINDOW));
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let window = &text[line_start..end];
    let line = window.split(['\r', '\n']).next().unwrap_or_default();
    line.trim().chars().take(240).collect()
}

/// Find All in the document or its selection.
pub(crate) fn find_all(text: &str, opts: &Opts, selection: &Range<usize>, cancel: &AtomicBool) -> Result<Listing, SearchError> {
    let limit = scope(selection, opts);
    let scanned = scan(text, opts, MAX_MATCHES, cancel)?;
    let spans: Vec<_> = scanned.spans.into_iter().filter(|span| inside(limit.as_ref(), span)).collect();
    let listed = &spans[..spans.len().min(search::MAX_LIST)];
    Ok(Listing { hits: hits_from_spans(text, listed), total: spans.len(), complete: scanned.complete })
}

/// Matches for Count: an exact number, or an error when the limit would make it wrong.
pub(crate) fn count(text: &str, opts: &Opts, selection: &Range<usize>, cancel: &AtomicBool) -> Result<usize, SearchError> {
    let limit = scope(selection, opts);
    Ok(complete(scan(text, opts, MAX_MATCHES, cancel)?)?.iter().filter(|span| inside(limit.as_ref(), span)).count())
}

/// Non-empty ranges Mark All highlights.
pub(crate) fn marks(text: &str, opts: &Opts, selection: &Range<usize>, cancel: &AtomicBool) -> Result<Vec<Range<usize>>, SearchError> {
    let limit = scope(selection, opts);
    let spans = complete(scan(text, opts, MAX_MATCHES, cancel)?)?;
    Ok(spans.into_iter().filter(|span| !span.is_empty() && inside(limit.as_ref(), span)).collect())
}

/// Line breaks inside the replacement follow the document's convention, as typed newlines do.
fn normalize_eol(text: &str, eol: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', eol)
}

/// A function from a match start to its replacement text; the compiled pattern stays inside it.
fn replacer<'a>(text: &'a str, opts: &'a Opts, eol: &'a str) -> Result<impl Fn(usize) -> Result<String, SearchError> + 'a, SearchError> {
    let re = search::compile(opts)?;
    Ok(move |at: usize| {
        let with = if opts.regex {
            match re.captures_from_pos(text, at) {
                Ok(Some(captures)) => search::expand(&opts.replace, &captures),
                Ok(None) => opts.replace.clone(),
                Err(error) => return Err(pattern_error(error)),
            }
        } else if opts.extended {
            search::unescape_ext(&opts.replace)
        } else {
            opts.replace.clone()
        };
        Ok(normalize_eol(&with, eol))
    })
}

fn splits_crlf(text: &str, range: &Range<usize>) -> bool {
    [range.start, range.end].into_iter().any(|at| at > 0 && text.as_bytes().get(at - 1) == Some(&b'\r') && text.as_bytes().get(at) == Some(&b'\n'))
}

/// The replacement for the selection when it is exactly one match; `None` when it is not.
pub(crate) fn replace_one(text: &str, opts: &Opts, selection: &Range<usize>, eol: &str) -> Result<Option<Edit>, SearchError> {
    if !current_match(text, opts, selection)? {
        return Ok(None);
    }
    if splits_crlf(text, selection) {
        return Err(SearchError::SplitsLineEnding);
    }
    let replace = replacer(text, opts, eol)?;
    Ok(Some(Edit { range: selection.clone(), with: replace(selection.start)? }))
}

/// Every replacement in scope, ascending; nothing is applied if any match cannot be replaced safely.
pub(crate) fn replace_all(text: &str, opts: &Opts, selection: &Range<usize>, eol: &str, cancel: &AtomicBool) -> Result<Vec<Edit>, SearchError> {
    let limit = scope(selection, opts);
    let spans = complete(scan(text, opts, MAX_MATCHES, cancel)?)?;
    let replace = replacer(text, opts, eol)?;
    let mut edits = Vec::new();
    for span in spans.into_iter().filter(|span| inside(limit.as_ref(), span)) {
        if cancel.load(Ordering::Relaxed) {
            return Err(SearchError::Cancelled);
        }
        if splits_crlf(text, &span) {
            return Err(SearchError::SplitsLineEnding);
        }
        edits.push(Edit { with: replace(span.start)?, range: span });
    }
    Ok(edits)
}

/// The text after applying ascending, non-overlapping edits; used to check size limits before anything is changed.
pub(crate) fn applied(text: &str, edits: &[Edit]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut last = 0;
    for edit in edits {
        result.push_str(&text[last..edit.range.start]);
        result.push_str(&edit.with);
        last = edit.range.end;
    }
    result.push_str(&text[last..]);
    result
}

/// The word around `caret`, as Select and Find Next uses when nothing is selected.
pub(crate) fn word_at(text: &str, caret: usize) -> Option<Range<usize>> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let head = text.get(..caret)?;
    let start = caret - head.chars().rev().take_while(|c| is_word(*c)).map(char::len_utf8).sum::<usize>();
    let end = caret + text[caret..].chars().take_while(|c| is_word(*c)).map(char::len_utf8).sum::<usize>();
    (end > start).then_some(start..end)
}

#[cfg(test)]
mod tests;
