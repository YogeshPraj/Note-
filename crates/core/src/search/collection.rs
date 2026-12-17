use std::path::Path;

use fancy_regex::Regex;

use super::{Hit, Span, next_boundary};
use crate::error::Error;

/// Visit non-overlapping UTF-8 byte ranges without retaining every match.
/// Returning false from `visit` stops the scan; the return value reports completion.
///
/// # Errors
/// Returns the regex engine's error, including excessive backtracking.
pub fn visit_matches(text: &str, regex: &Regex, mut visit: impl FnMut(Span) -> bool) -> Result<bool, Error> {
    let mut position = 0;
    while position <= text.len() {
        let Some(found) = regex.find_from_pos(text, position).map_err(|error| Error::Pattern(error.to_string()))? else {
            return Ok(true);
        };
        if !visit((found.start(), found.end())) {
            return Ok(false);
        }
        position = if found.end() > found.start() { found.end() } else { next_boundary(text, found.end()) };
    }
    Ok(true)
}

/// Annotate ordered, non-overlapping match ranges without searching the source again.
///
/// # Errors
/// Returns [`Error::InvalidRequest`] for reversed, overlapping, out-of-bounds or non-UTF-8-boundary ranges.
pub fn annotate_hits(text: &str, ranges: &[Span], path: Option<&Path>) -> Result<Vec<Hit>, Error> {
    let mut previous = 0;
    for &(start, end) in ranges {
        if start < previous || start > end || text.get(start..end).is_none() {
            return Err(Error::InvalidRequest("Invalid search match range.".into()));
        }
        previous = end;
    }
    Ok(annotated(text, ranges.iter().copied(), path))
}

pub(super) fn annotated(text: &str, ranges: impl IntoIterator<Item = Span>, path: Option<&Path>) -> Vec<Hit> {
    let mut out = Vec::new();
    let brk = if !text.contains('\n') && text.contains('\r') { '\r' } else { '\n' };
    let (mut line, mut line_start, mut scanned) = (1usize, 0usize, 0usize);
    for (a, b) in ranges {
        line += text[scanned..a].matches(brk).count();
        if let Some(nl) = text[scanned..a].rfind(brk) {
            line_start = scanned + nl + 1;
        }
        scanned = a;
        let line_end = text[a..].find(['\r', '\n']).map_or(text.len(), |i| a + i);
        out.push(Hit { path: path.map(Path::to_path_buf), line, start: a, end: b, text: text[line_start..line_end].trim().chars().take(240).collect() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Opts, compile};

    #[test]
    fn streaming_unicode_empty_matches_can_be_stopped_and_annotated() {
        let text = "é\r世界";
        let regex = compile(&Opts { find: "(?=.)".into(), regex: true, dot_all: true, ..Default::default() }).unwrap();
        let mut spans = Vec::new();
        assert!(
            visit_matches(text, &regex, |span| {
                spans.push(span);
                true
            })
            .unwrap()
        );
        assert_eq!(spans, [(0, 0), (2, 2), (3, 3), (6, 6)]);
        let hits = annotate_hits(text, &spans, None).unwrap();
        assert_eq!(hits[2].line, 2);
        assert_eq!(hits[2].text, "世界");
        let mut visits = 0;
        assert!(
            !visit_matches(text, &regex, |_| {
                visits += 1;
                visits < 2
            })
            .unwrap()
        );
        assert_eq!(visits, 2);
        assert!(annotate_hits(text, &[(1, 2)], None).is_err());
        assert!(annotate_hits(text, &[(3, 6), (0, 2)], None).is_err());
    }
}
