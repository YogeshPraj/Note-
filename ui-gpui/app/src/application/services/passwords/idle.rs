//! Locking the vault after the user has been away: real keyboard and mouse input keeps it open, the clock alone does not.
use super::super::Application;
use crate::platform::services_secret;
use gpui_kit::{Context, Window};
use notepp_core::bitwarden;

/// Input newer than this counts as activity since the last look (the look runs about once a second).
const ACTIVE_WITHIN_MS: u32 = 1500;

/// Whether the user was active just now: the window is in front and input is recent.
fn recently_active(window_active: bool, idle_ms: Option<u32>) -> bool {
    window_active && idle_ms.is_some_and(|idle| idle < ACTIVE_WITHIN_MS)
}

impl Application {
    /// Apply the settings' minutes, note real activity and lock when the idle time is up. Cheap while the vault is locked.
    pub(in crate::application::services) fn passwords_idle_tick(&mut self, window: &Window, cx: &mut Context<Self>) {
        bitwarden::set_auto_lock_minutes(self.settings.passwords_auto_lock_min);
        if !bitwarden::is_unlocked() {
            return;
        }
        let ours = window.is_window_active() || services_secret::foreground_is_ours();
        if recently_active(ours, services_secret::idle_millis()) {
            bitwarden::touch();
        }
        if bitwarden::tick_auto_lock() {
            self.report("Passwords locked after inactivity", cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recent_input_in_the_front_window_counts() {
        assert!(recently_active(true, Some(200)));
        assert!(!recently_active(false, Some(200)));
        assert!(!recently_active(true, Some(60_000)));
        assert!(!recently_active(true, None));
    }
}
