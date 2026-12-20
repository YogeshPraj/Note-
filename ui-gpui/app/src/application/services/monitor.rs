//! File monitoring (the document follows its file as it grows) and Log Follow (a read-only tab following a log file).
use super::{Application, Page};
use gpui_kit::{Context, Window};
use notepp_core::logfollow::{self, Follower};
use std::{collections::HashMap, path::PathBuf, time::Duration};

const POLL: Duration = Duration::from_millis(1000);

/// Where the selection goes after the content is replaced: at the new end if it was at the old end, otherwise kept (clamped
/// to the new text and to a character boundary).
fn restored(old: std::ops::Range<usize>, old_len: usize, text: &str) -> std::ops::Range<usize> {
    if old.end >= old_len {
        return text.len()..text.len();
    }
    let fit = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    fit(old.start)..fit(old.end)
}

/// Followed files, keyed by the document tab that shows them.
#[derive(Debug, Default)]
pub(crate) struct Monitors {
    lengths: HashMap<u64, (PathBuf, u64)>,
    followers: HashMap<u64, Follower>,
    ticking: bool,
}

impl Monitors {
    fn idle(&self) -> bool {
        self.lengths.is_empty() && self.followers.is_empty()
    }
}

impl Application {
    pub(super) fn monitor_toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else { return };
        let (id, path, editor) = (doc.id, doc.path.clone(), doc.editor.clone());
        if self.services.monitors.lengths.remove(&id).is_some() {
            editor.update(cx, |editor, _| editor.model.set_read_only(false));
            self.report("Monitoring stopped", cx);
            return;
        }
        let Some(path) = path else {
            self.report("Save the file first", cx);
            return;
        };
        let Ok(length) = std::fs::metadata(&path).map(|meta| meta.len()) else {
            self.report("Cannot monitor: the file is not readable.", cx);
            return;
        };
        self.services.monitors.lengths.insert(id, (path, length));
        editor.update(cx, |editor, _| editor.model.set_read_only(true));
        self.report("Monitoring: new lines are shown as the file grows", cx);
        self.monitor_start(window, cx);
    }

    pub(super) fn log_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.document().and_then(|doc| doc.path.clone()) else {
            self.report("Save the file to follow it.", cx);
            return;
        };
        if !logfollow::is_log_file(&path) {
            self.report("Log Follow works on .log, .out and .err files", cx);
            return;
        }
        let (follower, first) = match Follower::open(&path, logfollow::TAIL_BYTES) {
            Ok(opened) => opened,
            Err(error) => {
                self.report(format!("Cannot follow the log: {error}"), cx);
                return;
            }
        };
        let text = first.lines.join("\n");
        self.new_document(&text, None, window, cx);
        let Some(doc) = self.document() else { return };
        let (id, editor) = (doc.id, doc.editor.clone());
        editor.update(cx, |editor, _| editor.model.set_read_only(true));
        self.services.monitors.followers.insert(id, follower);
        self.report("Following the log: new lines are added as they are written", cx);
        self.monitor_start(window, cx);
    }

    fn monitor_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.services.monitors.ticking {
            return;
        }
        self.services.monitors.ticking = true;
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let running = cx.update(|window, cx| entity.update(cx, |app, cx| app.monitor_tick(window, cx))).and_then(std::convert::identity);
                if running.unwrap_or(false) {
                    continue;
                }
                break;
            }
        })
        .detach();
    }

    /// One poll. Returns whether anything is still followed; closed tabs drop out.
    fn monitor_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open: Vec<u64> = self.pages.iter().filter_map(|page| if let Page::Document(doc) = page { Some(doc.id) } else { None }).collect();
        self.services.monitors.lengths.retain(|id, _| open.contains(id));
        self.services.monitors.followers.retain(|id, _| open.contains(id));
        let ids: Vec<u64> = self.services.monitors.lengths.keys().copied().collect();
        for id in ids {
            self.monitor_reload(id, window, cx);
        }
        let ids: Vec<u64> = self.services.monitors.followers.keys().copied().collect();
        for id in ids {
            self.follow_poll(id, window, cx);
        }
        let idle = self.services.monitors.idle();
        self.services.monitors.ticking = !idle;
        !idle
    }

    fn monitor_reload(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, known)) = self.services.monitors.lengths.get(&id).cloned() else { return };
        let Ok(length) = std::fs::metadata(&path).map(|meta| meta.len()) else { return };
        let Some(index) = self.document_index(id) else { return };
        let Page::Document(doc) = &self.pages[index] else { return };
        let (editor, encoding) = (doc.editor.clone(), doc.encoding);
        if length == known || editor.read(cx).model.is_dirty() {
            return;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => return self.monitor_end(id, &editor, &format!("Monitoring stopped: the file cannot be read ({error})."), cx),
        };
        let text = notepp_core::doc::decode_with(&bytes, encoding).0;
        if crate::rust_editor::limits::check_document(&text).is_err() {
            return self.monitor_end(id, &editor, "Monitoring stopped: the file is too large to follow.", cx);
        }
        Self::monitor_replace(&editor, &text, window, cx);
        self.services.monitors.lengths.insert(id, (path, length));
    }

    fn monitor_end(&mut self, id: u64, editor: &gpui_kit::Entity<crate::rust_editor::Editor>, why: &str, cx: &mut Context<Self>) {
        self.services.monitors.lengths.remove(&id);
        editor.update(cx, |editor, _| editor.model.set_read_only(false));
        self.report(why, cx);
    }

    /// Replace a read-only document's content with what is on disk; it stays clean. The caret stays where it was unless it
    /// was at the end, when it follows the end.
    fn monitor_replace(editor: &gpui_kit::Entity<crate::rust_editor::Editor>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        editor.update(cx, |editor, cx| {
            editor.model.set_read_only(false);
            let (old, old_len) = (editor.model.selection(), editor.model.len());
            if editor.model.replace(0..old_len, text).is_ok() {
                editor.model.mark_saved();
                let range = restored(old, old_len, &editor.model.text());
                editor.model.select(range).ok();
                editor.changed(window, cx);
            }
            editor.model.set_read_only(true);
        });
    }

    fn follow_poll(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(update) = self.services.monitors.followers.get_mut(&id).map(Follower::poll) else { return };
        let update = match update {
            Ok(update) => update,
            Err(error) => {
                self.services.monitors.followers.remove(&id);
                self.report(format!("Log follow stopped: {error}"), cx);
                return;
            }
        };
        if update.lines.is_empty() && !update.reset {
            return;
        }
        let Some(index) = self.document_index(id) else { return };
        let Page::Document(doc) = &self.pages[index] else { return };
        let editor = doc.editor.clone();
        let appended = update.lines.join("\n");
        editor.update(cx, |editor, cx| {
            editor.model.set_read_only(false);
            let len = editor.model.len();
            let (range, text) = if update.reset { (0..len, appended) } else { (len..len, format!("\n{appended}")) };
            let within = crate::rust_editor::limits::check_document(&format!("{}{text}", editor.model.text())).is_ok();
            if within && editor.model.replace(range, &text).is_ok() {
                editor.model.mark_saved();
                editor.changed(window, cx);
            }
            editor.model.set_read_only(true);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_follows_the_end_only_from_the_end() {
        assert_eq!(restored(5..5, 5, "hello world"), 11..11);
        assert_eq!(restored(2..3, 5, "hello world"), 2..3);
        assert_eq!(restored(2..4, 5, "h\u{e9}llo"), 1..4);
        assert_eq!(restored(1..2, 9, "h"), 1..1);
    }

    #[test]
    fn nothing_is_followed_by_default() {
        let monitors = Monitors::default();
        assert!(monitors.idle());
    }

    #[test]
    fn a_follower_reports_appended_lines_only() {
        let dir = std::env::temp_dir().join(format!("notepp-follow-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("a.log");
        assert!(std::fs::write(&file, "one\ntwo\n").is_ok());
        let opened = Follower::open(&file, logfollow::TAIL_BYTES);
        assert!(opened.is_ok());
        if let Ok((mut follower, first)) = opened {
            assert_eq!(first.lines, ["one", "two"]);
            assert!(std::fs::write(&file, "one\ntwo\nthree\n").is_ok());
            assert_eq!(follower.poll().map(|update| update.lines).unwrap_or_default(), ["three"]);
        }
        assert!(std::fs::remove_dir_all(&dir).is_ok());
    }
}
