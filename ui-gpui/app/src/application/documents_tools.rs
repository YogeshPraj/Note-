//! Dispatch for Summary, Paste Special and Tab > Compare.
use super::Application;
use gpui_kit::{Context, Window};
use notepp_core::commands as c;

const SUMMARY: &[usize] = &[c::ID_SUMMARY];
const PASTE: &[usize] = &[c::ID_PS_HTML, c::ID_PS_RTF, c::ID_PS_COPY_BIN, c::ID_PS_CUT_BIN, c::ID_PS_PASTE_BIN];
const COMPARE: &[usize] = &[c::ID_TAB_CMP_FILE, c::ID_TAB_CMP_CLIP];

pub(super) fn handles(command: usize) -> bool {
    [SUMMARY, PASTE, COMPARE].iter().any(|ids| ids.contains(&command))
}

impl Application {
    /// True iff `command` is one of these; failures are reported, never silent.
    pub(super) fn tools_command(&mut self, command: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match command {
            c::ID_SUMMARY => self.show_summary(window, cx),
            c::ID_TAB_CMP_FILE => self.compare_file(window, cx),
            c::ID_TAB_CMP_CLIP => self.compare_clipboard(window, cx),
            id if PASTE.contains(&id) => self.paste_special(id, window, cx),
            _ => return false,
        }
        true
    }

    /// They all work on the active text document and wait for any running file operation.
    pub(super) fn tools_enabled(&self, command: usize, cx: &Context<Self>) -> bool {
        let editable = self.document().is_some_and(|doc| !doc.editor.read(cx).model.is_read_only());
        match command {
            c::ID_PS_HTML | c::ID_PS_RTF | c::ID_PS_CUT_BIN | c::ID_PS_PASTE_BIN => editable && !self.busy(),
            _ => self.document().is_some() && !self.busy(),
        }
    }
}
