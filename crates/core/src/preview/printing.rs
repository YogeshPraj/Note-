//! Plain-text print pages, shared by native shells.

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn css_string(text: &str) -> String {
    let mut output = String::new();
    for character in text.chars() {
        if matches!(character, '\\' | '\'' | '<' | '\r' | '\n' | '\0') {
            use std::fmt::Write as _;
            let _ = write!(output, "\\{:x} ", u32::from(character));
        } else {
            output.push(character);
        }
    }
    output
}

/// Render source as escaped, wrapping text with the configured font and a native print dialog.
pub fn document(title: &str, font: &str, text: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title>\
         <style>@page{{margin:15mm}}body{{margin:0}}pre{{font-family:'{}',monospace;font-size:10pt;\
         white-space:pre-wrap;word-break:break-all;tab-size:4}}</style></head>\
         <body onload=\"window.print()\"><pre>{}</pre></body></html>",
        escaped(title),
        css_string(font),
        escaped(text),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_text_and_font_names_cannot_escape_their_html_or_css_context() {
        let html = document("</title><script>bad()</script>", "';</style><script>bad()</script>\\\n", "世界 & </pre><script>bad()</script>");
        assert!(!html.contains("<script>"));
        assert_eq!(html.matches("</style>").count(), 1);
        assert_eq!(html.matches("</pre>").count(), 1);
        assert!(html.contains("世界 &amp; &lt;/pre&gt;"));
        assert!(html.contains("\\27 ;\\3c /style>"));
        assert!(html.contains("\\5c \\a "));
    }
}
