//! Edit > Paste Special: HTML/RTF source as text and NUL-safe binary text through the private "Note++ Binary Text" clipboard format.
//! Clipboard access runs off the UI thread; text is checked as UTF-8 and size-capped before one undoable edit, and a cut deletes only after
//! the clipboard was published and the selection is unchanged.
use super::Application;
use crate::platform::clipboard::{self, Format, Item};
use gpui_kit::{Context, Window};
use notepp_core::{commands as c, tables::BINARY_FORMAT, textools};
use std::io;

/// The document size limit also bounds what a clipboard read may return.
const CAP: usize = 8 * 1024 * 1024;

/// Decode a clipboard payload; malformed text is an error so nothing is inserted. The adapter already trimmed the HTML/RTF terminator;
/// binary text is length-framed, so every NUL in it is content.
fn payload_text(command: usize, bytes: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(bytes).map_err(|error| format!("The clipboard content is not valid UTF-8 text ({error}); nothing was inserted."))?;
    Ok(if command == c::ID_PS_HTML { textools::html_fragment(bytes) } else { text.to_owned() })
}

fn publish_binary(owner: isize, text: &str) -> io::Result<()> {
    let binary = Item { format: Format::Binary, bytes: text.as_bytes().to_vec() };
    clipboard::publish(owner, &[binary, Item::text(&textools::binary_as_text(text.as_bytes()))?])
}

impl Application {
    /// The editor of document id, wherever its tab is.
    fn editor_of(&self, id: u64) -> Option<gpui_kit::Entity<crate::rust_editor::Editor>> {
        self.document_index(id).and_then(|index| match self.pages.get(index) {
            Some(super::Page::Document(doc)) => Some(doc.editor.clone()),
            _ => None,
        })
    }

    pub(super) fn paste_special(&mut self, command: usize, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            c::ID_PS_COPY_BIN | c::ID_PS_CUT_BIN => self.copy_binary(command == c::ID_PS_CUT_BIN, window, cx),
            _ => self.read_special(command, window, cx),
        }
    }

    fn read_special(&mut self, command: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            return self.report("Paste Special needs a text document.", cx);
        };
        let (id, editor) = (doc.id, doc.editor.clone());
        if editor.read(cx).model.is_read_only() {
            return self.report("The document is read-only.", cx);
        }
        let (format, what) = match command {
            c::ID_PS_HTML => ("HTML Format", "HTML"),
            c::ID_PS_RTF => ("Rich Text Format", "RTF"),
            _ => (BINARY_FORMAT, "binary"),
        };
        let owner = match clipboard::owner(window) {
            Ok(owner) => owner,
            Err(error) => return self.report(format!("Cannot read the clipboard: {error}"), cx),
        };
        self.run_job(
            "Reading the clipboard...",
            false,
            window,
            cx,
            move |_| clipboard::read_format(owner, format, CAP),
            move |app, bytes, window, cx| match bytes {
                None => app.report(format!("No {what} content on the clipboard."), cx),
                Some(bytes) => app.insert_special(id, command, &bytes, window, cx),
            },
        );
    }

    fn insert_special(&mut self, id: u64, command: usize, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor_of(id) else {
            return self.report("The document was closed; nothing was pasted.", cx);
        };
        let text = match payload_text(command, bytes) {
            Ok(text) => text,
            Err(message) => return self.report(message, cx),
        };
        match editor.update(cx, |editor, cx| editor.insert_text(&text, window, cx)) {
            Ok(()) => self.recovery.changed = true,
            Err(error) => self.report(format!("Cannot paste: {error}"), cx),
        }
    }

    fn copy_binary(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            return self.report("Binary copy needs a text document.", cx);
        };
        let (id, editor) = (doc.id, doc.editor.clone());
        let (text, revision, read_only) = {
            let model = &editor.read(cx).model;
            (model.selected_text(), model.revision(), model.is_read_only())
        };
        if text.is_empty() || text.len() > CAP || (cut && read_only) {
            let why = if text.is_empty() {
                "Select some text first."
            } else if text.len() > CAP {
                "The selection is larger than 8 MiB."
            } else {
                "The document is read-only."
            };
            return self.report(why, cx);
        }
        let owner = match clipboard::owner(window) {
            Ok(owner) => owner,
            Err(error) => return self.report(format!("Cannot use the clipboard: {error}"), cx),
        };
        let length = text.len();
        self.run_job(
            "Copying to the clipboard...",
            true,
            window,
            cx,
            move |_| publish_binary(owner, &text),
            move |app, (), window, cx| app.binary_published(id, revision, cut, length, window, cx),
        );
    }

    fn binary_published(&mut self, id: u64, revision: u64, cut: bool, length: usize, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor_of(id);
        let unchanged = editor.as_ref().is_some_and(|editor| editor.read(cx).model.revision() == revision);
        match (cut, editor) {
            (true, Some(editor)) if unchanged => match editor.update(cx, |editor, cx| editor.insert_text("", window, cx)) {
                Ok(()) => self.report(format!("{length} byte(s) cut to the clipboard."), cx),
                Err(error) => self.report(format!("Copied to the clipboard, but the text was not cut: {error}"), cx),
            },
            (true, _) => self.report("Copied to the clipboard; the text changed meanwhile, so nothing was cut.", cx),
            (false, _) => self.report(format!("{length} byte(s) on the clipboard."), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_utf8_is_refused_and_binary_keeps_every_nul() {
        assert!(payload_text(c::ID_PS_RTF, &[0x66, 0xff]).is_err());
        assert_eq!(payload_text(c::ID_PS_RTF, b"{\\rtf1 a}").ok().as_deref(), Some("{\\rtf1 a}"));
        assert_eq!(payload_text(c::ID_PS_PASTE_BIN, b"a\0b\0\0").ok().as_deref(), Some("a\0b\0\0"));
        assert_eq!(payload_text(c::ID_PS_PASTE_BIN, b"\0").ok().as_deref(), Some("\0"));
    }
}
