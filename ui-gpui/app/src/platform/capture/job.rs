//! The capture worker: step aside, copy the display, optionally choose a region, come back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::Duration;

use notepp_core::commands::{ID_CAPTURE_REGION, ID_CAPTURE_SCREEN};

use super::Shot;
use crate::platform::native::{Activation, NativeError, NativeWindow, ScreenRect, grab_screen, select_region};

/// How long the window gets to leave the screen before it is copied.
const LEAVE: Duration = Duration::from_millis(350);
/// A capture is under way (a second key press must not start another).
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureMode {
    Screen,
    Region,
}

/// A capture the user asked for. It cannot be built from anything but a capture command.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CaptureRequest {
    mode: CaptureMode,
    owner: NativeWindow,
}

impl CaptureRequest {
    /// `None` unless `command` is Capture Screen or Capture Region (the menu, toolbar or system-wide key).
    pub fn from_command(command: usize, owner: NativeWindow) -> Option<Self> {
        let mode = match command {
            ID_CAPTURE_SCREEN => CaptureMode::Screen,
            ID_CAPTURE_REGION => CaptureMode::Region,
            _ => return None,
        };
        Some(Self { mode, owner })
    }

    #[cfg(test)]
    pub fn mode(&self) -> CaptureMode {
        self.mode
    }
}

#[derive(Debug)]
pub(crate) enum CaptureOutcome {
    /// The picture, ready to open in a picture tab.
    Captured(Shot),
    /// The user dismissed the region choice; nothing is opened.
    Cancelled,
    Failed(NativeError),
}

/// A running capture.
#[derive(Debug)]
pub(crate) struct CaptureJob {
    result: Receiver<CaptureOutcome>,
}

impl CaptureJob {
    /// The outcome once it is ready.
    pub fn poll(&self) -> Option<CaptureOutcome> {
        match self.result.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(CaptureOutcome::Failed(NativeError::Stopped)),
        }
    }
}

struct Busy;

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// Start a capture. Call on the interface thread (the window's state is read here).
///
/// # Errors
/// Another capture is running, the window or display is unavailable, or the worker could not start.
pub(crate) fn start(request: CaptureRequest) -> Result<CaptureJob, NativeError> {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err(NativeError::Busy);
    }
    let busy = Busy;
    let area = request.owner.display_bounds()?;
    // On macOS the window can only be hidden from the main thread, and this runs on a worker: there it stays in the picture.
    let was_visible = request.owner.is_visible() && !cfg!(target_os = "macos");
    let activation = if request.owner.is_foreground() { Activation::User } else { Activation::Background };
    let (tx, result) = mpsc::channel();
    std::thread::Builder::new().name("capture".into()).spawn(move || {
        let _busy = busy;
        let outcome = work(request, area, was_visible);
        // The window returns before the outcome is announced, so the picture opens in a visible application.
        let restored = if was_visible { request.owner.restore(activation) } else { Ok(()) };
        match (restored, outcome) {
            // A picture that was taken is never thrown away because the window could not be shown again.
            (Err(error), outcome) if !matches!(outcome, CaptureOutcome::Captured(_)) => report(&tx, CaptureOutcome::Failed(error)),
            (_, outcome) => report(&tx, outcome),
        }
    })?;
    Ok(CaptureJob { result })
}

fn report(tx: &Sender<CaptureOutcome>, outcome: CaptureOutcome) {
    // The application stopped polling (it is closing); the picture is simply dropped.
    drop(tx.send(outcome));
}

fn work(request: CaptureRequest, area: ScreenRect, was_visible: bool) -> CaptureOutcome {
    if was_visible {
        if let Err(error) = request.owner.hide() {
            return CaptureOutcome::Failed(error);
        }
        std::thread::sleep(LEAVE);
    }
    let shot = match grab_screen(area) {
        Ok(shot) => shot,
        Err(error) => return CaptureOutcome::Failed(error),
    };
    if request.mode == CaptureMode::Screen {
        return CaptureOutcome::Captured(shot);
    }
    match select_region(&shot) {
        Ok(Some(sel)) => match (u32::try_from(sel.x), u32::try_from(sel.y), u32::try_from(sel.width), u32::try_from(sel.height)) {
            (Ok(x), Ok(y), Ok(w), Ok(h)) => shot.crop(x, y, w, h).map_or(CaptureOutcome::Cancelled, CaptureOutcome::Captured),
            _ => CaptureOutcome::Failed(NativeError::InvalidInput("the chosen region")),
        },
        Ok(None) => CaptureOutcome::Cancelled,
        Err(error) => CaptureOutcome::Failed(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_capture_commands_can_start_a_capture() {
        let owner = NativeWindow::unchecked_for_tests(1);
        assert_eq!(CaptureRequest::from_command(ID_CAPTURE_SCREEN, owner).map(|r| r.mode()), Some(CaptureMode::Screen));
        assert_eq!(CaptureRequest::from_command(ID_CAPTURE_REGION, owner).map(|r| r.mode()), Some(CaptureMode::Region));
        assert!(CaptureRequest::from_command(ID_CAPTURE_SCREEN + 1000, owner).is_none());
    }
}
