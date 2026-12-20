//! The workspace's window into the host: file pickers, questions and the encryption prompts,
//! as wxWidgets dialogs.

use std::path::{Path, PathBuf};

use notepp_core::crypto::Vault;
use notepp_core::workspace::{Confirm, Ui};
use wxdragon::prelude::*;

use crate::widgets::ask;
use crate::widgets::contract::{
    dialog::{FileFilter, FileRequest},
    error::Result as UiResult,
    window::Window,
};

pub struct WxUi {
    pub frame: Frame,
    /// Notices that need no answer (see `error`).
    pub toasts: crate::widgets::toast::Toaster,
    started: std::cell::Cell<bool>,
}

impl WxUi {
    pub fn new(frame: Frame) -> WxUi {
        let toasts = crate::widgets::toast::Toaster::new(&frame);
        toasts.set_bottom_inset(crate::widgets::status_bar::height());
        WxUi { frame, toasts, started: std::cell::Cell::new(false) }
    }

    pub fn started(&self) {
        self.started.set(true);
    }

    pub fn window_title(&self, title: &str) {
        if let Err(error) = crate::widgets::backend::WxWindow::new(self.frame).set_title(&mut (), title) {
            self.notice(&error.to_string(), crate::widgets::toast::Tone::Error);
        }
    }

    fn picked<T>(&self, result: UiResult<Option<T>>) -> Option<T> {
        match result {
            Ok(value) => value,
            Err(error) => {
                self.notice(&error.to_string(), crate::widgets::toast::Tone::Error);
                None
            }
        }
    }

    /// Something the user should know but need not answer: a toast once the window is up, before that a message box.
    pub fn notice(&self, text: &str, tone: crate::widgets::toast::Tone) {
        if self.started.get() {
            self.toasts.show(text, tone);
        } else {
            self.toasts.remember(text);
            let icon = if tone == crate::widgets::toast::Tone::Error { ask::Icon::Error } else { ask::Icon::Info };
            ask::tell(&self.frame, "Note++", text, icon);
        }
    }
}

fn document_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new("All files (*.*)", &["*.*"]),
        FileFilter::new("Text (*.txt)", &["*.txt"]),
        FileFilter::new("Markdown (*.md)", &["*.md"]),
        FileFilter::new("Word document (*.docx)", &["*.docx"]),
    ]
}

/// The types a picture can be saved as, in the order of the save dialog's list: its label and extensions (the first
/// one is what a name typed with no extension gets). `OpenEXR` comes last.
const PICTURE_TYPES: [(&str, &[&str]); 13] = [
    ("PNG", &["png"]),
    ("JPEG", &["jpg", "jpeg"]),
    ("WebP", &["webp"]),
    ("AVIF", &["avif"]),
    ("GIF", &["gif"]),
    ("BMP", &["bmp"]),
    ("TIFF", &["tif", "tiff"]),
    ("ICO", &["ico"]),
    ("TGA", &["tga"]),
    ("QOI", &["qoi"]),
    ("PNM", &["ppm", "pgm", "pbm", "pnm", "pam"]),
    ("HDR", &["hdr"]),
    ("OpenEXR", &["exr"]),
];

fn picture_filters() -> Vec<FileFilter> {
    PICTURE_TYPES
        .iter()
        .map(|(label, exts)| {
            let globs: Vec<String> = exts.iter().map(|e| format!("*.{e}")).collect();
            FileFilter { label: format!("{label} ({})", globs.join(";")), patterns: globs }
        })
        .collect()
}

impl Ui for WxUi {
    fn pick_open(&self) -> Vec<PathBuf> {
        let mut request = FileRequest::new("Open", document_filters());
        request.multiple = true;
        self.picked(ask::WxDialogs::new(&self.frame).open_files(&request)).unwrap_or_default()
    }

    fn pick_save(&self, suggested: &str) -> Option<PathBuf> {
        let mut request = FileRequest::new("Save As", document_filters());
        request.name = suggested.into();
        self.picked(ask::WxDialogs::new(&self.frame).save_file(&request)).map(|selection| selection.path)
    }

    /// The name is shown without its extension, which is the type preselected in the list; the folder is the file's own.
    fn pick_save_image(&self, suggested: &str) -> Option<PathBuf> {
        let suggested = Path::new(suggested);
        let dir = suggested.parent().filter(|d| !d.as_os_str().is_empty()).map(|d| d.to_string_lossy().into_owned());
        let stem = suggested.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let ext = suggested.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        let shown = PICTURE_TYPES.iter().position(|t| t.1.contains(&ext.as_str())).unwrap_or(0);
        let mut request = FileRequest::new("Save Picture As", picture_filters());
        request.directory = dir.map(PathBuf::from);
        request.name = stem;
        request.filter = shown;
        let selection = self.picked(ask::WxDialogs::new(&self.frame).save_file(&request))?;
        let (mut p, chosen) = (selection.path, selection.filter);
        // A name typed with no extension takes the one of the type chosen in the list.
        if p.extension().is_none() {
            p.set_extension(PICTURE_TYPES.get(chosen).map_or("exr", |t| t.1[0]));
        }
        Some(p)
    }

    fn confirm_save(&self, name: &str) -> Confirm {
        match ask::yes_no_cancel(&self.frame, "Note++", &format!("Save changes to \"{name}\"?")) {
            ask::Reply::Yes => Confirm::Save,
            ask::Reply::No => Confirm::Discard,
            ask::Reply::Cancel => Confirm::Cancel,
        }
    }

    fn ask_yes_no(&self, msg: &str) -> bool {
        ask::yes_no(&self.frame, "Note++", msg, false)
    }

    fn recycle(&self, path: &Path) -> Result<(), notepp_core::error::Error> {
        crate::platform::current().recycle(path).map_err(|e| notepp_core::error::Error::Io(e.to_string()))
    }

    fn error(&self, msg: &str) {
        self.notice(msg, crate::widgets::toast::Tone::Error);
    }

    fn unlock(&self, vault: &mut Vault, what: &str) -> bool {
        crate::encdialogs::unlock_vault(&self.frame, vault, what)
    }

    fn setup_encryption(&self, vault: &mut Vault) -> bool {
        crate::encdialogs::setup(&self.frame, vault)
    }

    fn write_file(&self, job: notepp_core::save_job::SaveJob) -> notepp_core::error::Result<()> {
        let (job, warning) = crate::widgets::progress::run(&self.frame, "Saving", "Checking the document encoding...", move |_| {
            let warning = job.encoding_warning();
            (job, warning)
        })
        .ok_or(notepp_core::error::Error::Cancelled)?;
        if let Some(warning) = warning
            && !self.ask_yes_no(&warning)
        {
            return Err(notepp_core::error::Error::Cancelled);
        }
        crate::widgets::progress::run_to_completion(&self.frame, "Saving", "Converting and saving the document...", move |p| job.run(&|| p.cancelled()))
    }

    /// Metadata and reads always run on a worker: a small file can still live on slow storage.
    fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (owned, title) = (path.to_path_buf(), format!("Opening {name}"));
        crate::widgets::progress::run(&self.frame, &title, "Reading the file...", move |p| {
            let size = std::fs::metadata(&owned)?.len();
            read_in_chunks(&owned, size, p)
        })
        .unwrap_or_else(|| Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")))
    }
}

/// Read `path` (`size` bytes) a chunk at a time, reporting progress and stopping when cancelled.
fn read_in_chunks(path: &Path, size: u64, p: &crate::widgets::progress::Progress) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    const CHUNK: usize = 4 * 1024 * 1024;
    let mut file = std::fs::File::open(path)?;
    let mut bytes = Vec::with_capacity(crate::platform::wx::to_usize(size));
    let mut chunk = vec![0u8; CHUNK];
    loop {
        if p.cancelled() {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = file.read(&mut chunk)?;
        if n == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk[..n]);
        p.set(
            crate::platform::wx::to_u32(crate::platform::wx::to_u64(bytes.len()).saturating_mul(100).checked_div(size).unwrap_or(100)),
            "Reading the file...",
        );
    }
}
