//! Lexical highlighting from the portable language tables: keywords, comments, strings and numbers for code,
//! plus line-oriented rules for Markdown, markup, diffs and key/value files. Not a parser; no external engine.
use notepp_core::{edit, lang};
use std::{collections::HashSet, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Keyword,
    Type,
    Str,
    Comment,
    Number,
    Tag,
    Added,
    Removed,
    Function,
    Property,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// What a line leaves open for the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Carry {
    #[default]
    None,
    Block,
    Fence(char),
}

#[derive(Debug)]
pub(super) struct Highlighter {
    lexer: &'static str,
    line: &'static str,
    block: Option<(&'static str, &'static str)>,
    words: [HashSet<String>; 2],
    fold_case: bool,
}

const MARKUP: &[&str] = &["xml", "hypertext", "html", "php"];
const KEY_VALUE: &[&str] = &["yaml", "toml", "props", "properties", "ini"];

impl Highlighter {
    pub(super) fn new(lexer: &'static str, label: &'static str) -> Self {
        let syntax = edit::comment_syntax(label, lexer);
        let fold_case = matches!(lexer, "sql" | "mysql" | "mssql" | "batch" | "vb" | "vbscript" | "pascal" | "ada" | "vhdl" | "asm");
        let sets = lang::keyword_sets(lexer);
        let words = [0, 1].map(|index| {
            sets.get(index)
                .map(|set| set.split_whitespace().map(|word| if fold_case { word.to_lowercase() } else { word.to_owned() }).collect())
                .unwrap_or_default()
        });
        let block = (!syntax.start.is_empty() && !syntax.end.is_empty()).then_some((syntax.start, syntax.end));
        Self { lexer, line: syntax.line, block, words, fold_case }
    }

    /// True when this language has any highlighting rules at all.
    pub(super) fn active(&self) -> bool {
        self.lexer != "null"
    }

    pub(super) fn tokenize(&self, line: &str, carry: Carry) -> (Vec<Span>, Carry) {
        match self.lexer {
            "null" => (Vec::new(), Carry::None),
            "markdown" => markdown(line, carry),
            "diff" => (diff(line), Carry::None),
            lexer if MARKUP.contains(&lexer) => Self::markup(line, carry),
            _ => self.code(line, carry),
        }
    }

    fn code(&self, line: &str, mut carry: Carry) -> (Vec<Span>, Carry) {
        let mut spans = Vec::new();
        let mut index = 0;
        if let Some((_, end)) = self.block.filter(|_| carry == Carry::Block) {
            let stop = line.find(end).map_or(line.len(), |at| at + end.len());
            spans.push(Span { range: 0..stop, kind: Kind::Comment });
            index = stop;
            if stop < line.len() || line.contains(end) {
                carry = Carry::None;
            }
        }
        if carry == Carry::None && KEY_VALUE.contains(&self.lexer) {
            index = key_value(line, index, &mut spans);
        }
        while index < line.len() && carry == Carry::None {
            index = self.step(line, index, &mut spans, &mut carry);
        }
        (spans, carry)
    }

    fn step(&self, line: &str, index: usize, spans: &mut Vec<Span>, carry: &mut Carry) -> usize {
        let rest = &line[index..];
        let Some(first) = rest.chars().next() else { return line.len() };
        if !self.line.is_empty() && rest.starts_with(self.line) {
            spans.push(Span { range: index..line.len(), kind: Kind::Comment });
            return line.len();
        }
        if let Some((start, end)) = self.block.filter(|(start, _)| rest.starts_with(start)) {
            let stop = rest[start.len()..].find(end).map_or(line.len(), |at| index + start.len() + at + end.len());
            *carry = if stop == line.len() && !rest[start.len()..].contains(end) { Carry::Block } else { Carry::None };
            spans.push(Span { range: index..stop, kind: Kind::Comment });
            return stop;
        }
        if matches!(first, '"' | '\'' | '`') && !(self.lexer == "rust" && first == '\'' && !is_char_literal(rest)) {
            let stop = string_end(line, index, first);
            let key = self.lexer == "json" && line[stop..].trim_start().starts_with(':');
            spans.push(Span { range: index..stop, kind: if key { Kind::Property } else { Kind::Str } });
            return stop;
        }
        if first.is_ascii_digit() && !previous_is_word(line, index) {
            let stop = index + rest.find(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_')).unwrap_or(rest.len());
            spans.push(Span { range: index..stop, kind: Kind::Number });
            return stop;
        }
        if first.is_alphabetic() || first == '_' || first == '$' {
            let stop = index + rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(rest.len());
            // A name directly followed by "(" is a call or definition, unless it is already a keyword or type.
            let kind = self.word_kind(&line[index..stop]).or_else(|| line[stop..].starts_with('(').then_some(Kind::Function));
            if let Some(kind) = kind {
                spans.push(Span { range: index..stop, kind });
            }
            return stop;
        }
        index + first.len_utf8()
    }

    fn word_kind(&self, word: &str) -> Option<Kind> {
        let folded;
        let word = if self.fold_case {
            folded = word.to_lowercase();
            folded.as_str()
        } else {
            word
        };
        if self.words[0].contains(word) {
            Some(Kind::Keyword)
        } else if self.words[1].contains(word) {
            Some(Kind::Type)
        } else {
            None
        }
    }

    fn markup(line: &str, carry: Carry) -> (Vec<Span>, Carry) {
        let (mut spans, mut index, mut carry) = (Vec::new(), 0, carry);
        while index < line.len() {
            if carry == Carry::Block || line[index..].starts_with("<!--") {
                let from = if carry == Carry::Block { index } else { index + 4 };
                let stop = line[from..].find("-->").map_or(line.len(), |at| from + at + 3);
                carry = if line[from..].contains("-->") { Carry::None } else { Carry::Block };
                spans.push(Span { range: index..stop, kind: Kind::Comment });
                index = stop;
            } else if line[index..].starts_with('<') {
                let stop = line[index..].find('>').map_or(line.len(), |at| index + at + 1);
                markup_tag(line, index, stop, &mut spans);
                index = stop;
            } else {
                index += line[index..].chars().next().map_or(1, char::len_utf8);
            }
        }
        (spans, carry)
    }
}

fn markup_tag(line: &str, start: usize, stop: usize, spans: &mut Vec<Span>) {
    let mut at = start;
    while at < stop {
        let rest = &line[at..stop];
        let Some(quote) = rest.find(['"', '\'']) else { break };
        attribute(line, at, at + quote, spans);
        let from = at + quote;
        let end = string_end(&line[..stop], from, rest[quote..].chars().next().unwrap_or('"'));
        spans.push(Span { range: from..end, kind: Kind::Str });
        at = end;
    }
    if at < stop {
        spans.push(Span { range: at..stop, kind: Kind::Tag });
    }
}

/// The tag text before an attribute value: the name in front of its `=` is a property, the rest is tag.
fn attribute(line: &str, from: usize, to: usize, spans: &mut Vec<Span>) {
    let head = line[from..to].strip_suffix('=').unwrap_or("");
    let name =
        head.rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))).map_or(0, |at| at + head[at..].chars().next().map_or(1, char::len_utf8));
    let mut push = |range: Range<usize>, kind| {
        if !range.is_empty() {
            spans.push(Span { range, kind });
        }
    };
    if name < head.len() {
        push(from..from + name, Kind::Tag);
        push(from + name..from + head.len(), Kind::Property);
        push(from + head.len()..to, Kind::Tag);
    } else {
        push(from..to, Kind::Tag);
    }
}

fn key_value(line: &str, from: usize, spans: &mut Vec<Span>) -> usize {
    let body = line[from..].trim_start();
    let lead = line.len() - body.len();
    if body.starts_with('[') && body.trim_end().ends_with(']') {
        spans.push(Span { range: lead..line.len(), kind: Kind::Tag });
        return line.len();
    }
    let body = body.strip_prefix("- ").unwrap_or(body);
    let lead = line.len() - body.len();
    match body.find(['=', ':']) {
        Some(at) if at > 0 && !body.starts_with(['#', ';']) && !body[..at].contains(['"', '\'', ' ']) => {
            spans.push(Span { range: lead..lead + at, kind: Kind::Property });
            lead + at + 1
        }
        _ => from,
    }
}

fn is_char_literal(rest: &str) -> bool {
    let mut chars = rest.chars().skip(1);
    match chars.next() {
        Some('\\') => rest.chars().skip(2).take(10).any(|c| c == '\''),
        Some(_) => chars.next() == Some('\''),
        None => false,
    }
}

fn previous_is_word(line: &str, index: usize) -> bool {
    line[..index].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// End of a quoted string starting at `start`, honouring backslash escapes; an unterminated one runs to the line end.
fn string_end(line: &str, start: usize, quote: char) -> usize {
    let mut escaped = false;
    for (offset, c) in line[start + quote.len_utf8()..].char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return start + quote.len_utf8() + offset + c.len_utf8();
        }
    }
    line.len()
}

fn markdown(line: &str, carry: Carry) -> (Vec<Span>, Carry) {
    let whole = |kind| vec![Span { range: 0..line.len(), kind }];
    let fenced = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
    match (carry, fenced) {
        (Carry::Fence(_), true) => (whole(Kind::Str), Carry::None),
        (Carry::Fence(mark), false) => (whole(Kind::Str), Carry::Fence(mark)),
        (_, true) => (whole(Kind::Str), Carry::Fence('`')),
        _ if line.starts_with('#') => (whole(Kind::Keyword), Carry::None),
        _ if line.trim_start().starts_with('>') => (whole(Kind::Comment), Carry::None),
        _ => (inline_code(line), Carry::None),
    }
}

fn inline_code(line: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let marker = line.trim_start().chars().take_while(|c| matches!(c, '-' | '*' | '+')).count();
    let ordered = line.trim_start().split_once(". ").filter(|(number, _)| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
    if let Some((number, _)) = ordered {
        let lead = line.len() - line.trim_start().len();
        spans.push(Span { range: lead..lead + number.len() + 1, kind: Kind::Number });
    } else if marker == 1 && line.trim_start()[1..].starts_with(' ') {
        let lead = line.len() - line.trim_start().len();
        spans.push(Span { range: lead..lead + 1, kind: Kind::Number });
    }
    let mut open = None;
    for (index, c) in line.char_indices().filter(|(_, c)| *c == '`') {
        match open.take() {
            Some(start) => spans.push(Span { range: start..index + c.len_utf8(), kind: Kind::Str }),
            None => open = Some(index),
        }
    }
    spans.sort_by_key(|span| span.range.start);
    spans
}

fn diff(line: &str) -> Vec<Span> {
    let kind = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") || line.starts_with("index ") {
        Kind::Keyword
    } else if line.starts_with("@@") {
        Kind::Tag
    } else if line.starts_with('+') {
        Kind::Added
    } else if line.starts_with('-') {
        Kind::Removed
    } else {
        return Vec::new();
    };
    vec![Span { range: 0..line.len(), kind }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lexer: &'static str, label: &'static str, line: &str) -> Vec<(String, Kind)> {
        Highlighter::new(lexer, label).tokenize(line, Carry::None).0.into_iter().map(|span| (line[span.range].to_owned(), span.kind)).collect()
    }

    #[test]
    fn rust_tokens_distinguish_lifetimes_chars_comments_and_numbers() {
        let tokens = kinds("rust", "Rust", "fn f<'a>(x: &'a str) { let c = 'z'; 42 } // done");
        assert!(tokens.contains(&("fn".into(), Kind::Keyword)));
        assert!(tokens.contains(&("'z'".into(), Kind::Str)));
        assert!(tokens.contains(&("42".into(), Kind::Number)));
        assert!(tokens.contains(&("// done".into(), Kind::Comment)));
        assert!(!tokens.iter().any(|(text, kind)| text.starts_with("'a") && *kind == Kind::Str));
    }

    #[test]
    fn block_comments_carry_across_lines() {
        let highlighter = Highlighter::new("cpp", "C");
        let (spans, carry) = highlighter.tokenize("int a; /* open", Carry::None);
        assert_eq!(carry, Carry::Block);
        assert_eq!(spans.last().map(|span| span.kind), Some(Kind::Comment));
        let (spans, carry) = highlighter.tokenize("still */ int b;", carry);
        assert_eq!((spans[0].range.clone(), carry), (0..8, Carry::None));
    }

    #[test]
    fn json_keys_markdown_fences_and_diffs() {
        let tokens = kinds("json", "JSON", "{\"a\": \"b\", \"n\": 1}");
        assert_eq!(tokens[..3], [("\"a\"".into(), Kind::Property), ("\"b\"".into(), Kind::Str), ("\"n\"".into(), Kind::Property)]);
        let (_, carry) = markdown("```rust", Carry::None);
        assert_eq!(markdown("# not a heading", carry).0[0].kind, Kind::Str);
        assert_eq!(kinds("diff", "Diff", "+added"), vec![("+added".into(), Kind::Added)]);
    }

    #[test]
    fn calls_and_attributes_are_functions_and_properties() {
        let tokens = kinds("rust", "Rust", "let n = parse(x); if (a) {}");
        assert!(tokens.contains(&("parse".into(), Kind::Function)));
        assert!(!tokens.iter().any(|(text, kind)| text == "if" && *kind == Kind::Function));
        let tag = kinds("xml", "XML", "<a href=\"u\" data-x='1'>");
        assert!(tag.contains(&("href".into(), Kind::Property)) && tag.contains(&("data-x".into(), Kind::Property)));
        assert!(tag.contains(&("<a ".into(), Kind::Tag)));
        assert_eq!(kinds("props", "Properties", "name=value")[0], ("name".into(), Kind::Property));
    }

    #[test]
    fn plain_text_has_no_spans() {
        assert!(!Highlighter::new("null", "Normal text").active());
        assert_eq!(kinds("null", "Normal text", "fn 1 \"x\""), Vec::new());
    }
}
