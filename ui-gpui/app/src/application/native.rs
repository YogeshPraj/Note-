//! Application-side owner of the native shell services: the tray icon, system-wide capture keys, hand-offs from later
//! launches and screen capture. The application creates one [`NativeShell`] after its window exists, calls
//! [`NativeShell::poll`] from a ~100 ms timer and routes the [`ShellEvent`]s; it never touches Win32 itself.

use std::path::PathBuf;

use notepp_core::commands::{ID_CAPTURE_REGION, ID_CAPTURE_SCREEN};
use notepp_core::keymap::KeyMap;

mod commands;
mod date;
mod goto;
mod host;
mod jobs;
mod moving;
mod opening;
mod queue;
mod targets;

pub(crate) use commands::COMMANDS;
pub(crate) use host::Hosted;

use crate::platform::capture::{CaptureJob, CaptureOutcome, CaptureRequest, Shot, start};
use crate::platform::native::{
    Activation, CloseDecision, HotkeyService, Lifecycle, NativeError, NativeWindow, Registration, SLOTS, Tray, TrayEvent, TrayImage,
};

/// The command behind each system-wide key slot.
const SLOT_COMMANDS: [usize; SLOTS] = [ID_CAPTURE_SCREEN, ID_CAPTURE_REGION];
const TOOLTIP: &str = "Note++";
const TRAY_ICON_SIDE: u32 = 32;

/// What the application must do.
#[derive(Debug)]
pub(crate) enum ShellEvent {
    /// A later launch asked to open these files (non-empty), as tabs.
    OpenFiles(Vec<PathBuf>),
    /// The window came back from the tray (or was shown by a later launch); refresh anything that paused while hidden.
    WindowRestored,
    /// The tray's Exit: run the normal Exit command with its unsaved-text guard (`begin_exit` / `cancel_exit`).
    ExitRequested,
    /// A finished capture: open it as a picture tab.
    Captured(Shot),
    /// A problem to show once (a failed capture, a bad hand-off request, a hotkey another program owns).
    Problem(String),
}

/// The result of a close request.
#[derive(Debug)]
pub(crate) enum CloseOutcome {
    /// The window is hidden and the icon is in the tray: cancel the close.
    Hidden,
    /// Let the close end the program.
    Proceed,
    /// The tray icon could not be shown: cancel the close and keep the window visible; show the error.
    Failed(NativeError),
}

/// The tray picture from the packaged icon.
pub(crate) fn tray_image() -> Option<TrayImage> {
    let (width, height, rgba) = notepp_core::icon::ico_picture(include_bytes!("../../../../assets/app.ico"), TRAY_ICON_SIDE)?;
    Some(TrayImage { width, height, rgba })
}

/// Problem texts for keys that could not be registered. A key of `Unset` or `Registered` is not a problem.
pub(crate) fn registration_problems(results: [Registration; SLOTS], keymap: &KeyMap) -> Vec<String> {
    let name = |slot: usize| notepp_core::registry::spec(SLOT_COMMANDS[slot]).map_or("A capture command", |s| s.palette);
    let key = |slot: usize| keymap.chord(SLOT_COMMANDS[slot]).map_or_else(String::new, |c| notepp_core::shortcuts::format(&c));
    results
        .iter()
        .enumerate()
        .filter_map(|(slot, result)| match result {
            Registration::Conflict(_) => Some(format!("{} has no system-wide key: {} is already used by another program.", name(slot), key(slot))),
            Registration::Rejected => Some(format!("{} has no system-wide key: {} would capture ordinary typing.", name(slot), key(slot))),
            Registration::Unset | Registration::Registered => None,
        })
        .collect()
}

/// The running native services.
#[derive(Debug)]
pub(crate) struct NativeShell {
    owner: NativeWindow,
    lifecycle: Lifecycle,
    tray: Option<Tray>,
    hotkeys: Option<HotkeyService>,
    capture: Option<CaptureJob>,
    in_tray: bool,
    problems: Vec<String>,
}

impl NativeShell {
    /// Start the services for the window `owner_raw` (from `HasWindowHandle::window_handle(window)`). The tray and the
    /// hotkeys are optional: when one cannot start, the rest works and the reason arrives as a [`ShellEvent::Problem`] from [`Self::poll`].
    ///
    /// # Errors
    /// The window handle is not valid.
    pub fn start(owner_raw: isize, keymap: &KeyMap) -> Result<Self, NativeError> {
        let mut shell = Self {
            owner: NativeWindow::from_raw(owner_raw)?,
            lifecycle: Lifecycle::default(),
            tray: None,
            hotkeys: None,
            capture: None,
            in_tray: false,
            problems: Vec::new(),
        };
        shell.tray = if let Some(image) = tray_image() {
            Tray::start(&image, TOOLTIP).map_err(|e| shell.problems.push(format!("No tray icon: {e}"))).ok()
        } else {
            shell.problems.push("No tray icon: the packaged icon is unreadable".into());
            None
        };
        shell.hotkeys = HotkeyService::start().map_err(|e| shell.problems.push(format!("No system-wide capture keys: {e}"))).ok();
        shell.sync_keymap(keymap);
        Ok(shell)
    }

    /// Register the capture commands' system-wide keys from `keymap`; call again whenever the key map changes.
    pub fn sync_keymap(&mut self, keymap: &KeyMap) {
        let Some(hotkeys) = &self.hotkeys else { return };
        match hotkeys.set([keymap.chord(ID_CAPTURE_SCREEN), keymap.chord(ID_CAPTURE_REGION)]) {
            Ok(results) => self.problems.extend(registration_problems(results, keymap)),
            Err(error) => self.problems.push(format!("Capture keys could not be updated: {error}")),
        }
    }

    /// Whether an exit that the tray asked for is still undecided.
    pub fn exiting(&self) -> bool {
        self.lifecycle.exiting()
    }

    /// Handle a window close request. `tray_wanted` is the user's close-to-tray choice.
    pub fn close_requested(&mut self, can_veto: bool, tray_wanted: bool) -> CloseOutcome {
        match self.lifecycle.close_requested(can_veto, tray_wanted && self.tray.is_some()) {
            CloseDecision::Close => CloseOutcome::Proceed,
            CloseDecision::GoToTray => self.enter_tray().map_or_else(CloseOutcome::Failed, |()| CloseOutcome::Hidden),
        }
    }

    /// Hide the window and show the tray icon (also for a launch with `--tray`). The window is hidden only after the
    /// icon exists, so the program is never left running with neither.
    ///
    /// # Errors
    /// There is no tray or the icon was refused; the window stays visible.
    pub fn enter_tray(&mut self) -> Result<(), NativeError> {
        let tray = self.tray.as_ref().ok_or(NativeError::Stopped)?;
        tray.show()?;
        if let Err(error) = self.owner.hide() {
            // The icon without a hidden window would be a lie; take it back.
            if let Err(second) = tray.hide() {
                self.problems.push(format!("The tray icon could not be removed: {second}"));
            }
            return Err(error);
        }
        self.in_tray = true;
        Ok(())
    }

    /// The program is ending on purpose; the next close is not sent to the tray.
    pub fn begin_exit(&mut self) {
        self.lifecycle.begin_exit();
    }

    /// The user declined to lose unsaved text; normal close-to-tray resumes.
    pub fn cancel_exit(&mut self) {
        self.lifecycle.cancel_exit();
    }

    /// Run Capture Screen or Capture Region (`command` is the registry id).
    ///
    /// # Errors
    /// Not a capture command, a capture is running, or the display cannot be read.
    pub fn run_capture(&mut self, command: usize) -> Result<(), NativeError> {
        let request = CaptureRequest::from_command(command, self.owner).ok_or(NativeError::InvalidInput("not a capture command"))?;
        self.capture = Some(start(request)?);
        Ok(())
    }

    /// Collect everything that happened since the last call.
    pub fn poll(&mut self) -> Vec<ShellEvent> {
        let mut events = Vec::new();
        self.poll_tray(&mut events);
        self.poll_keys(&mut events);
        self.poll_capture(&mut events);
        events.extend(self.problems.drain(..).map(ShellEvent::Problem));
        events
    }

    fn poll_tray(&mut self, events: &mut Vec<ShellEvent>) {
        let clicks = self.tray.as_ref().map(Tray::drain).unwrap_or_default();
        for click in clicks {
            match click {
                TrayEvent::Open => self.leave_tray(Activation::User, events),
                TrayEvent::Exit => {
                    // The unsaved-text prompts need a visible window.
                    self.leave_tray(Activation::User, events);
                    events.push(ShellEvent::ExitRequested);
                }
            }
        }
    }

    /// A later launch asked to show Note++: bring the window out of the tray without taking the keyboard.
    pub fn show_for_launch(&mut self) -> Vec<ShellEvent> {
        let mut events = Vec::new();
        self.leave_tray(Activation::Background, &mut events);
        events
    }

    fn poll_keys(&mut self, events: &mut Vec<ShellEvent>) {
        let slots = self.hotkeys.as_ref().map(HotkeyService::drain).unwrap_or_default();
        let exiting = self.lifecycle.exiting();
        for slot in slots.into_iter().filter(|_| !exiting) {
            if let Some(&command) = SLOT_COMMANDS.get(slot)
                && let Err(error) = self.run_capture(command)
            {
                events.push(ShellEvent::Problem(format!("Capture: {error}")));
            }
        }
    }

    fn poll_capture(&mut self, events: &mut Vec<ShellEvent>) {
        let Some(outcome) = self.capture.as_ref().and_then(CaptureJob::poll) else { return };
        self.capture = None;
        match outcome {
            CaptureOutcome::Captured(shot) => {
                self.leave_tray(Activation::Background, events);
                events.push(ShellEvent::Captured(shot));
            }
            CaptureOutcome::Cancelled => {}
            CaptureOutcome::Failed(error) => events.push(ShellEvent::Problem(format!("Capture: {error}"))),
        }
    }

    /// Bring the window back and take the icon out of the tray (no-op unless it was in the tray).
    fn leave_tray(&mut self, how: Activation, events: &mut Vec<ShellEvent>) {
        if !self.in_tray {
            return;
        }
        if let Err(error) = self.owner.restore(how) {
            events.push(ShellEvent::Problem(format!("The window could not be restored: {error}")));
            return;
        }
        if let Some(Err(error)) = self.tray.as_ref().map(Tray::hide) {
            events.push(ShellEvent::Problem(format!("The tray icon could not be removed: {error}")));
        }
        self.in_tray = false;
        events.push(ShellEvent::WindowRestored);
    }

    /// Stop the timers' workers and remove the tray icon (accepted exit). Safe to call twice.
    pub fn shutdown(&mut self) {
        self.capture = None;
        self.hotkeys = None;
        self.tray = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packaged_icon_makes_a_tray_picture() {
        let image = tray_image().unwrap();
        assert_eq!(image.rgba.len(), usize::try_from(image.width * image.height * 4).unwrap());
    }

    #[test]
    fn only_real_problems_are_reported_for_capture_keys() {
        let keymap = KeyMap::default();
        assert_eq!(registration_problems([Registration::Registered, Registration::Unset], &keymap).len(), 0);
        let problems = registration_problems([Registration::Conflict(1409), Registration::Rejected], &keymap);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].contains("another program") && problems[1].contains("ordinary typing"));
    }

    #[test]
    fn slots_map_to_the_two_capture_commands() {
        assert_eq!(SLOT_COMMANDS, [ID_CAPTURE_SCREEN, ID_CAPTURE_REGION]);
    }
}
