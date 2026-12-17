//! Isolated, asynchronous plain-text IO; this checkpoint never opens protected or rich documents as text.
use super::{Editor, Model};
use gpui_kit::{AppContext as _, Context, PathPromptOptions, PromptLevel, Window};
use notepp_core::{doc, files};
use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Next {
    New,
    Open,
    Exit,
}

struct Loaded {
    model: Model,
    bytes: Vec<u8>,
    encoding: doc::Enc,
    read_only: bool,
}

impl Editor {
    pub(super) fn request_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(Next::New, window, cx);
    }
    pub(super) fn request_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(Next::Exit, window, cx);
    }
    pub(super) fn choose_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(Next::Open, window, cx);
    }

    fn confirm(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.finish_composition();
        if !self.model.is_dirty() {
            self.perform(next, window, cx);
            return;
        }
        self.busy = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            "Save changes?",
            Some("Discarding removes this checkpoint's unsaved text. There is no session recovery in this mode."),
            &["Save", "Discard", "Cancel"],
            cx,
        );
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let answer = answer.await;
            if let Err(error) = entity.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                match answer {
                    Ok(0) => {
                        editor.next = Some(next);
                        editor.save_file(false, window, cx);
                    }
                    Ok(1) => editor.perform(next, window, cx),
                    Ok(_) => cx.notify(),
                    Err(error) => editor.error(error, cx),
                }
            }) {
                eprintln!("Cannot complete extracted editor close prompt: {error}");
            }
        }));
        cx.notify();
    }

    fn perform(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Next::Exit => window.remove_window(),
            Next::New => {
                self.model = Model::new("");
                self.path = None;
                self.disk = None;
                self.encoding = doc::Enc::Utf8;
                self.first_line = 0;
                self.scroll = gpui_kit::Point::default();
                self.status = "New plain-text document.".into();
                self.changed(window, cx);
            }
            Next::Open => self.open_picker(window, cx),
        }
    }

    fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open extracted-editor text document".into()),
        });
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let result = picked.await;
            if let Err(error) = entity.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                match result {
                    Ok(Ok(Some(paths))) if paths.len() == 1 => editor.read_file(paths[0].clone(), window, cx),
                    Ok(Ok(None)) => cx.notify(),
                    other => editor.error(format!("Cannot choose text file: {other:?}"), cx),
                }
            }) {
                eprintln!("Cannot finish extracted editor open picker: {error}");
            }
        }));
        cx.notify();
    }

    pub(super) fn read_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.status = "Opening text document...".into();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let worker_cancel = cancel.clone();
        let work = cx.background_spawn(async move { load(&path, &worker_cancel).map(|loaded| (path, loaded)) });
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let result = work.await;
            if let Err(error) = entity.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                editor.cancel = None;
                if cancel.load(Ordering::Relaxed) {
                    editor.error("Opening cancelled; the previous document is unchanged.", cx);
                    return;
                }
                match result {
                    Ok((path, loaded)) => {
                        editor.model = loaded.model;
                        editor.model.set_read_only(loaded.read_only);
                        editor.path = Some(path);
                        editor.disk = Some(loaded.bytes);
                        editor.encoding = loaded.encoding;
                        editor.first_line = 0;
                        editor.scroll = gpui_kit::Point::default();
                        editor.status = "Opened text document.".into();
                        editor.changed(window, cx);
                    }
                    Err(error) => editor.error(error, cx),
                }
            }) {
                eprintln!("Cannot finish extracted editor open: {error}");
            }
        }));
        cx.notify();
    }

    pub(super) fn save_file(&mut self, save_as: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.is_read_only() {
            self.next = None;
            self.error("The document is read-only.", cx);
            return;
        }
        if !save_as && let Some(path) = self.path.clone() {
            self.write_file(path, window, cx);
            return;
        }
        self.busy = true;
        let directory = self.path.as_ref().and_then(|path| path.parent()).unwrap_or_else(|| Path::new("."));
        let picked = cx.prompt_for_new_path(directory, Some("Untitled.txt"));
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let result = picked.await;
            if let Err(error) = entity.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                match result {
                    Ok(Ok(Some(path))) => editor.write_file(path, window, cx),
                    Ok(Ok(None)) => {
                        editor.next = None;
                        cx.notify();
                    }
                    other => {
                        editor.next = None;
                        editor.error(format!("Cannot choose save path: {other:?}"), cx);
                    }
                }
            }) {
                eprintln!("Cannot finish extracted editor save picker: {error}");
            }
        }));
        cx.notify();
    }

    fn write_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.status = "Saving text document...".into();
        let text = self.model.text();
        let encoding = self.encoding;
        let expected = if self.path.as_ref() == Some(&path) { self.disk.clone() } else { None };
        let revision = self.model.revision();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let worker_cancel = cancel.clone();
        let work = cx.background_spawn(async move { save(&path, &text, encoding, expected.as_deref(), &worker_cancel).map(|bytes| (path, bytes)) });
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let result = work.await;
            if let Err(error) = entity.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                editor.cancel = None;
                if cancel.load(Ordering::Relaxed) {
                    editor.next = None;
                    match result {
                        Ok(_) => editor.error("Saving completed before cancellation; the buffer remains unsaved. Check the destination before retrying.", cx),
                        Err(error) => editor.error(format!("Saving cancelled; the buffer remains unsaved: {error}"), cx),
                    }
                    return;
                }
                match result {
                    Ok((path, bytes)) if revision == editor.model.revision() => {
                        editor.path = Some(path);
                        editor.disk = Some(bytes);
                        editor.model.mark_saved();
                        editor.status = "Saved text document.".into();
                        if let Some(next) = editor.next.take() {
                            editor.perform(next, window, cx);
                        } else {
                            cx.notify();
                        }
                    }
                    Ok(_) => {
                        editor.next = None;
                        editor.error("Text changed during saving; the current buffer remains unsaved.", cx);
                    }
                    Err(error) => {
                        editor.next = None;
                        editor.error(error, cx);
                    }
                }
            }) {
                eprintln!("Cannot finish extracted editor save: {error}");
            }
        }));
        cx.notify();
    }
}

use super::limits::{MAX_FILE_BYTES, check_document};

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, "Document transfer cancelled.")) } else { Ok(()) }
}

fn load(path: &Path, cancel: &AtomicBool) -> io::Result<Loaded> {
    check_cancel(cancel)?;
    if notepp_core::image::is_image_path(path) || notepp_core::docx::is_docx_path(path) {
        return Err(io::Error::other("Images and rich documents are not connected in this development checkpoint."));
    }
    let file = fs::File::open(path)?;
    let read_only = file.metadata()?.permissions().readonly();
    let mut bytes = Vec::new();
    let mut reader = file.take(MAX_FILE_BYTES + 1);
    let mut chunk = [0; 8192];
    loop {
        check_cancel(cancel)?;
        let count = reader.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    if u64::try_from(bytes.len()).map_err(io::Error::other)? > MAX_FILE_BYTES {
        return Err(io::Error::other("This development checkpoint opens text files up to 8 MiB."));
    }
    if protected_candidate(&bytes) {
        return Err(io::Error::other("Protected documents are not connected in this development checkpoint."));
    }
    let (text, encoding, _) = doc::decode(&bytes);
    check_document(&text)?;
    if text.contains('\0') || doc::encode(&text, encoding) != bytes {
        return Err(io::Error::other("The file cannot round-trip safely as text. Explicit encoding selection is not connected yet."));
    }
    let model = Model::new(&text);
    check_cancel(cancel)?;
    if model.text() != text {
        return Err(io::Error::other("The extracted model cannot preserve this document's line endings."));
    }
    Ok(Loaded { model, bytes, encoding, read_only })
}

fn save(path: &Path, text: &str, encoding: doc::Enc, expected: Option<&[u8]>, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    check_cancel(cancel)?;
    if notepp_core::image::is_image_path(path)
        || notepp_core::docx::is_docx_path(path)
        || path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    {
        return Err(io::Error::other("PDF, DOCX and image export are not connected in this development checkpoint."));
    }
    let bytes = doc::encode(text, encoding);
    if u64::try_from(bytes.len()).map_err(io::Error::other)? > MAX_FILE_BYTES {
        return Err(io::Error::other("This development checkpoint saves files up to 8 MiB."));
    }
    check_document(text)?;
    if doc::decode_with(&bytes, encoding).0 != text {
        return Err(io::Error::other("The chosen encoding cannot represent the current text without loss."));
    }
    match fs::read(path) {
        Ok(current) if expected == Some(current.as_slice()) => {}
        Ok(_) => return Err(io::Error::other("The destination exists or changed on disk. Save to an unused path to avoid overwriting it.")),
        Err(error) if error.kind() == io::ErrorKind::NotFound && expected.is_none() => {}
        Err(error) => return Err(error),
    }
    check_cancel(cancel)?;
    files::atomic_write(path, &bytes)?;
    Ok(bytes)
}

fn protected_candidate(bytes: &[u8]) -> bool {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    body.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{')
        && body.windows(b"\"_notepp_encrypted\"".len()).any(|part| part == b"\"_notepp_encrypted\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_and_mixed_endings_round_trip_and_external_edits_block_save() {
        let root = std::env::temp_dir().join(format!("notepp-rust-editor-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("roundtrip.txt");
        let original = doc::encode("é\r\n🙂\nlast\r", doc::Enc::Utf16Le);
        fs::write(&path, &original).unwrap();
        let cancel = AtomicBool::new(false);
        let loaded = load(&path, &cancel).unwrap();
        assert_eq!(loaded.model.text(), "é\r\n🙂\nlast\r");
        assert_eq!(save(&path, &loaded.model.text(), loaded.encoding, Some(&original), &cancel).unwrap(), original);
        fs::write(&path, "external").unwrap();
        assert!(save(&path, "changed", loaded.encoding, Some(&original), &cancel).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"external");
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn unrepresentable_save_does_not_create_file() {
        let path = std::env::temp_dir().join(format!("notepp-rust-editor-lossy-{}.txt", std::process::id()));
        assert!(save(&path, "🙂", doc::Enc::Ansi, None, &AtomicBool::new(false)).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn rendered_extensions_do_not_receive_plain_text() {
        for extension in ["PDF", "docx", "png"] {
            let path = std::env::temp_dir().join(format!("notepp-rust-editor-rendered-{}.{extension}", std::process::id()));
            assert!(save(&path, "text", doc::Enc::Utf8, None, &AtomicBool::new(false)).is_err());
            assert!(!path.exists());
        }
    }

    #[test]
    fn file_limit_accepts_exactly_eight_mib_and_rejects_the_next_byte() {
        use std::io::Write as _;
        let path = std::env::temp_dir().join(format!("notepp-rust-editor-size-{}.txt", std::process::id()));
        let text = ("a".repeat(65535) + "\n").repeat(128);
        assert_eq!(u64::try_from(text.len()).unwrap(), MAX_FILE_BYTES);
        fs::write(&path, &text).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(load(&path, &cancel).unwrap().model.text(), text);
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"a").unwrap();
        assert!(load(&path, &cancel).is_err_and(|error| error.to_string().contains("8 MiB")));
        let oversized = text + "a";
        assert!(save(&path, &oversized, doc::Enc::Utf8, None, &cancel).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cancelled_transfers_do_not_read_or_create_destinations() {
        let path = std::env::temp_dir().join(format!("notepp-rust-editor-cancelled-{}.txt", std::process::id()));
        let cancel = AtomicBool::new(true);
        assert!(load(&path, &cancel).is_err_and(|error| error.kind() == io::ErrorKind::Interrupted));
        assert!(save(&path, "text", doc::Enc::Utf8, None, &cancel).is_err_and(|error| error.kind() == io::ErrorKind::Interrupted));
        assert!(!path.exists());
    }
}
