//! Tools > MD5 / SHA-1 / SHA-256 / SHA-512: generate from typed text, from files (worker with Cancel) and from the selection.
use super::{Application, error::ServiceError};
use gpui_kit::{Context, Window};
use notepp_core::{
    commands::ID_HASH_BASE,
    hash::{ALGOS, Algo},
};
use notepp_ui_gpui::{
    contract::dialog::{FileFilter, FileRequest, Icon, Request, Response},
    forms::{FormEvent, Kind, Spec, ctl},
};
use std::sync::atomic::Ordering;

const INPUT: usize = 101;
const COPY: usize = 103;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Generate,
    Files,
    Selection,
}

/// The algorithm and mode of a hash command id (`base + algorithm * 10 + 0 | 1 | 2`).
pub(super) fn decode(id: usize) -> Option<(Algo, Mode)> {
    let offset = id.checked_sub(ID_HASH_BASE)?;
    let algo = *ALGOS.get(offset / 10)?;
    let mode = match offset % 10 {
        0 => Mode::Generate,
        1 => Mode::Files,
        2 => Mode::Selection,
        _ => return None,
    };
    Some((algo, mode))
}

pub(super) fn files_report(algo: Algo, count: usize, lines: &[String]) -> String {
    format!("{} of {count} file(s)\n\n{}\n", algo.name(), lines.join("\n"))
}

impl Application {
    pub(super) fn hash_command(&mut self, algo: Algo, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        match mode {
            Mode::Generate => self.hash_generate(algo, window, cx),
            Mode::Files => self.hash_files(algo, window, cx),
            Mode::Selection => self.hash_selection(algo, window, cx),
        }
    }

    fn hash_generate(&mut self, algo: Algo, window: &mut Window, cx: &mut Context<Self>) {
        let title = format!("{} digest", algo.name());
        let spec = Spec {
            title: &title,
            size: (460, 240),
            ctls: vec![
                ctl(110, Kind::Label, "Text to hash:", 12, 10, 436, 18),
                ctl(INPUT, Kind::MultiEdit(false), "", 12, 30, 436, 110),
                ctl(COPY, Kind::Check, "Copy the result to the clipboard", 12, 150, 436, 24),
            ],
            ok: "Generate",
            buttons: None,
            on_change: None,
            on_apply: None,
        };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let digest = algo.hash_bytes(values.text(INPUT).as_bytes());
                    host.close(app, window, cx);
                    if values.checked(COPY) {
                        app.copy_plain(&digest, window, cx);
                    }
                    app.tell(&format!("{} (hex)", algo.name()), &digest, Icon::Info, window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    fn hash_files(&mut self, algo: Algo, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            self.report(ServiceError::Busy("A file operation is already in progress."), cx);
            return;
        }
        let mut request = FileRequest::new("Hash files", vec![FileFilter::new("All files", &["*"])]);
        request.multiple = true;
        self.present(
            Request::Open(request),
            move |app, result, window, cx| match result {
                Ok(Response::Files(Some(files))) if !files.is_empty() => app.hash_job(algo, files, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn hash_job(&mut self, algo: Algo, files: Vec<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let count = files.len();
        self.run_job(
            &format!("{}: reading the files...", algo.name()),
            false,
            window,
            cx,
            move |cancel| Ok(notepp_core::hash::hash_files(algo, &files, &mut |_, _| !cancel.load(Ordering::Relaxed))),
            move |app, lines, window, cx| match lines {
                Some(lines) => {
                    app.show_text(&files_report(algo, count, &lines), window, cx);
                    app.report(format!("{} computed for {count} file(s).", algo.name()), cx);
                }
                None => app.report("Hashing was cancelled.", cx),
            },
        );
    }

    fn hash_selection(&mut self, algo: Algo, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.document().map(|doc| {
            let model = &doc.editor.read(cx).model;
            model.text().get(model.selection()).unwrap_or_default().to_string()
        });
        match selected {
            None => self.report(ServiceError::Missing("Select a text document first."), cx),
            Some(text) if text.is_empty() => self.report(ServiceError::Missing("Select some text first."), cx),
            Some(text) => {
                let digest = algo.hash_bytes(text.as_bytes());
                if self.copy_plain(&digest, window, cx) {
                    self.report(format!("{} copied: {digest}", algo.name()), cx);
                }
            }
        }
    }

    /// Copy ordinary text; a failure is reported and returns false.
    pub(super) fn copy_plain(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, text)) {
            Ok(()) => true,
            Err(error) => {
                self.report(format!("The clipboard could not be written: {error}"), cx);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_ids_map_to_algorithm_and_mode() {
        assert_eq!(decode(ID_HASH_BASE), Some((Algo::Md5, Mode::Generate)));
        assert_eq!(decode(ID_HASH_BASE + 11), Some((Algo::Sha1, Mode::Files)));
        assert_eq!(decode(ID_HASH_BASE + 32), Some((Algo::Sha512, Mode::Selection)));
        assert_eq!(decode(ID_HASH_BASE + 3), None);
        assert_eq!(decode(ID_HASH_BASE + 40), None);
        assert_eq!(decode(ID_HASH_BASE - 1), None);
    }

    #[test]
    fn digests_match_known_values() {
        assert_eq!(Algo::Md5.hash_bytes(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(Algo::Sha256.hash_bytes(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn files_hash_and_cancel() {
        let dir = std::env::temp_dir().join(format!("npp_services_hash_{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("a.txt");
        assert!(std::fs::write(&file, b"abc").is_ok());
        let lines = notepp_core::hash::hash_files(Algo::Md5, std::slice::from_ref(&file), &mut |_, _| true);
        assert!(lines.is_some_and(|lines| lines.iter().any(|line| line.contains("900150983cd24fb0d6963f7d28e17f72"))));
        assert!(notepp_core::hash::hash_files(Algo::Md5, &[file], &mut |_, _| false).is_none());
        assert!(std::fs::remove_dir_all(&dir).is_ok());
    }

    #[test]
    fn report_names_algorithm_and_count() {
        assert!(files_report(Algo::Sha1, 2, &["a".into(), "b".into()]).starts_with("SHA-1 of 2 file(s)"));
    }
}
