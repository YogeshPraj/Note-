//! Commands owned by the native shell: capture, a second instance, reveal and terminal, regional date and time.

use gpui_kit::{Context, Window};
use notepp_core::commands::{
    ID_CAPTURE_REGION, ID_CAPTURE_SCREEN, ID_GOTO, ID_INS_DATE_CUSTOM, ID_INS_DATE_LONG, ID_INS_DATE_SHORT, ID_MOVE_NEW_INSTANCE, ID_OPEN_FOLDER_CMD,
    ID_OPEN_FOLDER_EXPLORER, ID_OPEN_NEW_INSTANCE, ID_TAB_REVEAL,
};

use super::opening;
use crate::application::{Application, Page};
use crate::platform::native::{open_terminal, regional_date_time, reveal};

const OWN: [usize; 11] = [
    ID_CAPTURE_SCREEN,
    ID_CAPTURE_REGION,
    ID_MOVE_NEW_INSTANCE,
    ID_OPEN_NEW_INSTANCE,
    ID_OPEN_FOLDER_EXPLORER,
    ID_OPEN_FOLDER_CMD,
    ID_TAB_REVEAL,
    ID_INS_DATE_SHORT,
    ID_INS_DATE_LONG,
    ID_INS_DATE_CUSTOM,
    ID_GOTO,
];

/// The commands [`Application::native_command`] runs: the ones above, the path, viewer, browser and selection commands,
/// every browser and every search engine.
pub(crate) const COMMANDS: [usize; OWN.len() + opening::IDS.len()] = join();

const fn join() -> [usize; OWN.len() + opening::IDS.len()] {
    let mut all = [0; OWN.len() + opening::IDS.len()];
    let mut at = 0;
    while at < OWN.len() {
        all[at] = OWN[at];
        at += 1;
    }
    let mut n = 0;
    while n < opening::IDS.len() {
        all[at + n] = opening::IDS[n];
        n += 1;
    }
    all
}

impl Application {
    /// Whether `id` can run now: the file commands need a saved file; capture needs the shell.
    pub(crate) fn native_enabled(&self, id: usize, cx: &Context<Self>) -> bool {
        if let Some(enabled) = self.opening_enabled(id, cx) {
            return enabled;
        }
        match id {
            ID_CAPTURE_SCREEN | ID_CAPTURE_REGION => self.native.as_ref().is_some_and(|hosted| hosted.shell.is_some()),
            ID_GOTO => self.document().is_some(),
            ID_INS_DATE_SHORT | ID_INS_DATE_LONG | ID_INS_DATE_CUSTOM => self.document().is_some_and(|doc| !doc.editor.read(cx).model.is_read_only()),
            _ => self.native_active_path(cx).is_some(),
        }
    }

    pub(crate) fn native_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if opening::IDS.contains(&id) {
            return self.opening_command(id, window, cx);
        }
        let outcome = match id {
            ID_CAPTURE_SCREEN | ID_CAPTURE_REGION => self.native_capture(id),
            ID_GOTO => return self.native_goto(window, cx),
            ID_INS_DATE_CUSTOM => return self.native_date_custom(window, cx),
            ID_INS_DATE_SHORT | ID_INS_DATE_LONG => return self.native_date(id == ID_INS_DATE_LONG, window, cx),
            ID_MOVE_NEW_INSTANCE | ID_OPEN_NEW_INSTANCE => return self.native_new_instance(id == ID_MOVE_NEW_INSTANCE, window, cx),
            _ => self.native_folder(id, cx),
        };
        if let Err(message) = outcome {
            self.report(message, cx);
        }
    }

    fn native_capture(&mut self, id: usize) -> Result<(), String> {
        let shell = self.native.as_mut().and_then(|hosted| hosted.shell.as_mut()).ok_or("Capture is unavailable: the native services did not start.")?;
        shell.run_capture(id).map_err(|e| format!("Capture: {e}"))
    }

    fn native_folder(&self, id: usize, cx: &Context<Self>) -> Result<(), String> {
        let path = self.native_active_path(cx).ok_or("Save the file first: it has no place on disk.")?;
        if id == ID_OPEN_FOLDER_CMD {
            open_terminal(path.parent()).map_err(|e| format!("Cannot open a terminal: {e}"))
        } else {
            reveal(&path).map_err(|e| format!("Cannot show the file in Explorer: {e}"))
        }
    }

    fn native_date(&mut self, long: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = match regional_date_time(long) {
            Ok(text) => text,
            Err(error) => return self.report(format!("Cannot read the system date and time: {error}"), cx),
        };
        let Some(Page::Document(doc)) = self.pages.get(self.active) else { return };
        let editor = doc.editor.clone();
        if let Err(error) = editor.update(cx, |editor, cx| editor.insert_text(&text, window, cx)) {
            self.report(format!("Cannot insert the date: {error}"), cx);
        }
    }
}
