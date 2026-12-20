//! When the close button means "go to the tray" and when it means "end the program".
//!
//! Exit stays guarded: the tray's Exit only asks; the application runs its usual unsaved-text guard, calls
//! [`Lifecycle::begin_exit`] right before closing and [`Lifecycle::cancel_exit`] if the user declined.

/// What the window should do with a close request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseDecision {
    /// Veto the close; hide the window and show the tray icon.
    GoToTray,
    /// Let the close proceed and end the program.
    Close,
}

/// Close-to-tray state shared by the window and the tray icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lifecycle {
    exiting: bool,
}

impl Lifecycle {
    /// The program is ending on purpose (File > Exit, the tray's Exit, an installing update).
    pub fn begin_exit(&mut self) {
        self.exiting = true;
    }

    /// The program is not ending after all (the user declined to lose unsaved text).
    pub fn cancel_exit(&mut self) {
        self.exiting = false;
    }

    pub fn exiting(&self) -> bool {
        self.exiting
    }

    /// `can_veto` is false when the system forces the window closed (logging off): that always ends the program.
    /// `tray_enabled` is false when the user turned close-to-tray off or no tray icon could be created.
    pub fn close_requested(&self, can_veto: bool, tray_enabled: bool) -> CloseDecision {
        if can_veto && tray_enabled && !self.exiting { CloseDecision::GoToTray } else { CloseDecision::Close }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_goes_to_the_tray_unless_ending_or_forced() {
        let mut life = Lifecycle::default();
        assert_eq!(life.close_requested(true, true), CloseDecision::GoToTray);
        assert_eq!(life.close_requested(false, true), CloseDecision::Close, "logging off cannot be vetoed");
        assert_eq!(life.close_requested(true, false), CloseDecision::Close, "no tray, no hiding");
        life.begin_exit();
        assert_eq!(life.close_requested(true, true), CloseDecision::Close);
        life.cancel_exit();
        assert_eq!(life.close_requested(true, true), CloseDecision::GoToTray, "a declined exit returns to normal");
    }
}
