//! Recovery writes and their user-visible state, owned by this window rather than a global failure flag.

use super::*;
use notepp_core::error::{Error, Result};
use std::time::{Duration, Instant};

type Key = ((usize, usize, usize, u64), u64);

#[derive(Default)]
pub(super) struct State {
    writer: session::writer::Writer,
    writing: Option<Key>,
    pub(super) problem: Option<String>,
    last_notice: Option<Instant>,
    capture: Option<Capture>,
    timer: Option<crate::widgets::clock::Clock>,
}

#[derive(Debug)]
struct Capture {
    key: Key,
    cursor: notepp_core::workspace::SessionCapture,
    started: Instant,
    longest: Duration,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recovery").field("writer", &self.writer).field("capture", &self.capture).field("problem", &self.problem).finish_non_exhaustive()
    }
}

pub(super) fn wire(shared: &Shared, frame: Frame) {
    let weak = Rc::downgrade(shared);
    let timer = crate::widgets::clock::Clock::new(frame, Duration::from_millis(16), move || {
        if let Some(shared) = weak.upgrade()
            && let Ok(mut app) = shared.try_borrow_mut()
            && !app.lifecycle.closing
        {
            app.capture_recovery_tick();
        }
    });
    match timer {
        Ok(timer) => shared.borrow_mut().recovery.timer = Some(timer),
        Err(error) => shared.borrow_mut().recovery_error(error),
    }
}

pub(super) fn restore(ws: &mut Workspace<WxSci>, ui: &WxUi) {
    if session::standalone() {
        return;
    }
    let path = session::session_path();
    let saved = match Session::load(&path) {
        Ok(s) => s,
        Err(e) => {
            let preservation = match Session::preserve_failed(&path) {
                Ok(copy) => format!("The original has been preserved at {}.", copy.display()),
                Err(copy) => format!("The original cannot be archived ({copy}). Recovery writes will refuse to replace an unreadable file."),
            };
            ui.error(&format!("Cannot restore {}\n\n{e}\n\n{preservation}", path.display()));
            let backup = Session::backup_path(&path);
            match Session::load(&backup) {
                Ok(Some(s)) if ui.ask_yes_no(&format!("A previous recovery generation is available at {}.\n\nRestore it now?", backup.display())) => Some(s),
                Ok(_) => None,
                Err(e) => {
                    ui.error(&format!("Cannot read the previous recovery generation {}\n\n{e}", backup.display()));
                    None
                }
            }
        }
    };
    if let Some(saved) = saved {
        if !saved.kept.is_empty() {
            ui.error(&format!("{} session entries could not be opened. Their original data is retained in the recovery file.", saved.kept.len()));
        }
        ws.restore(ui, &saved);
    }
}

impl App {
    fn recovery_error(&mut self, error: impl std::fmt::Display) {
        let message = format!("Crash recovery is unavailable: {error}");
        let changed = self.recovery.problem.as_ref() != Some(&message);
        trace(0, &message);
        if changed || self.recovery.last_notice.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            self.ui.error(&message);
            self.recovery.last_notice = Some(Instant::now());
        }
        self.recovery.problem = Some(message);
    }

    fn recovered(&mut self) {
        if self.recovery.problem.take().is_some() {
            self.ui.notice("Crash recovery is available again.", crate::widgets::toast::Tone::Info);
        }
    }

    pub(super) fn poll_session_write(&mut self) {
        if let Some(result) = self.recovery.writer.poll() {
            let key = self.recovery.writing.take();
            match result {
                Ok(()) => {
                    if let Some(key) = key {
                        self.session_key = key;
                    }
                    self.recovered();
                }
                Err(e) => self.recovery_error(e),
            }
        }
    }

    /// The final write is still completed on a worker, without discarding a committed success on Cancel.
    pub fn save_session(&mut self) -> bool {
        if session::standalone() {
            return false;
        }
        self.keep_dock_share();
        self.keep_float_rects();
        self.keep_main_rect();
        self.recovery.capture = None;
        if let Some(timer) = &self.recovery.timer {
            timer.stop();
        }
        let mut writer = std::mem::take(&mut self.recovery.writer);
        self.recovery.writing = None;
        let cancelled = crate::widgets::progress::run_to_completion(&self.frame, "Saving recovery", "Finishing the previous recovery write...", move |p| {
            if let Err(error) = writer.wait() {
                trace(0, &format!("Previous recovery write: {error}"));
            }
            p.cancelled()
        });
        if cancelled {
            return false;
        }
        let snapshot = match self.capture_final_session() {
            Ok(snapshot) => snapshot,
            Err(e) => {
                self.recovery_error(e);
                return false;
            }
        };
        let result: Result<()> = crate::widgets::progress::run_to_completion(&self.frame, "Saving recovery", "Preserving the session...", move |p| {
            if p.cancelled() {
                return Err(Error::Cancelled);
            }
            snapshot.finish()?.save_in_order(&session::session_path(), session::ticket()).map_err(|e| Error::Io(e.to_string()))
        });
        match result {
            Ok(()) => {
                self.recovered();
                true
            }
            Err(e) => {
                self.recovery_error(e);
                false
            }
        }
    }

    pub(super) fn autosave_session(&mut self) {
        trace(0, "Recovery autosave tick");
        self.poll_session_write();
        if session::standalone() || self.recovery.writer.busy() || self.recovery.capture.is_some() {
            return;
        }
        let key = (self.ws.session_fingerprint(), EDITS.load(std::sync::atomic::Ordering::Relaxed));
        if key == self.session_key && self.recovery.problem.is_none() {
            return;
        }
        self.keep_dock_share();
        self.keep_float_rects();
        self.keep_main_rect();
        self.recovery.capture = Some(Capture { key, cursor: self.ws.begin_session_capture(), started: Instant::now(), longest: Duration::ZERO });
        trace(0, "Recovery capture started");
        let started =
            self.recovery.timer.as_ref().ok_or_else(|| std::io::Error::other("Recovery clock is unavailable")).and_then(crate::widgets::clock::Clock::start);
        if let Err(error) = started {
            self.recovery.capture = None;
            self.recovery_error(error);
        }
    }

    fn capture_recovery_tick(&mut self) {
        use notepp_core::workspace::CaptureStatus;
        self.poll_session_write();
        if let Some(mut capture) = self.recovery.capture.take() {
            let start = Instant::now();
            let result = self.ws.capture_session_step(&mut capture.cursor);
            capture.longest = capture.longest.max(start.elapsed());
            match result {
                Ok(CaptureStatus::Pending) => self.recovery.capture = Some(capture),
                Ok(CaptureStatus::Stale) => trace(0, "Recovery capture discarded after tab ownership changed; next tick will retry"),
                Ok(CaptureStatus::Ready) => {
                    trace(
                        0,
                        &format!(
                            "Recovery capture: {} bytes, max {:.3} ms/buffer, {} ms elapsed",
                            capture.cursor.bytes(),
                            capture.longest.as_secs_f64() * 1000.0,
                            capture.started.elapsed().as_millis()
                        ),
                    );
                    let result = capture.cursor.finish().and_then(|snapshot| self.recovery.writer.start(snapshot, session::session_path(), session::ticket()));
                    match result {
                        Ok(()) => self.recovery.writing = Some(capture.key),
                        Err(error) => self.recovery_error(error),
                    }
                }
                Err(error) => self.recovery_error(error),
            }
        }
        if self.recovery.capture.is_none()
            && !self.recovery.writer.busy()
            && let Some(timer) = &self.recovery.timer
        {
            timer.stop();
        }
    }

    fn capture_final_session(&mut self) -> Result<session::capture::Snapshot> {
        use notepp_core::workspace::CaptureStatus;
        let mut capture = self.ws.begin_session_capture();
        let start = Instant::now();
        let mut progress = None;
        loop {
            match self.ws.capture_session_step(&mut capture)? {
                CaptureStatus::Ready => return capture.finish(),
                CaptureStatus::Stale => {
                    return Err(Error::Recovery { tab: "session".into(), reason: "Tabs changed while capturing recovery; retry the save".into() });
                }
                CaptureStatus::Pending => {}
            }
            if start.elapsed() >= Duration::from_millis(8) && progress.is_none() {
                progress = Some(ProgressDialog::builder(&self.frame, "Saving recovery", "Capturing open documents...", 100).can_abort().build());
            }
            if let Some(progress) = &progress
                && !progress.update(crate::platform::wx::to_i32(capture.percent().min(99)), None)
            {
                return Err(Error::Cancelled);
            }
        }
    }

    pub(super) fn recovery_shutdown(&mut self) {
        self.recovery.capture = None;
        if let Some(timer) = self.recovery.timer.take() {
            timer.stop();
        }
    }
}
