//! Help > About / Report an Issue, links that open in the system browser, and the notification history.
use super::Application;
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::dialog::Icon;
use std::collections::VecDeque;

const KEPT: usize = 50;

pub(super) fn about_text() -> String {
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    format!(
        "Note++\nVersion {} ({build} build)\n\nA developer-focused text editor in Rust.\n\nAuthor: Yogesh Prajapati\nhttps://github.com/YogeshPraj/Note-",
        notepp_core::update::VERSION
    )
}

pub(super) fn report_url() -> String {
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    notepp_core::update::issue_url(&format!("{} {}", std::env::consts::OS, std::env::consts::ARCH), build)
}

/// The last notices of the session, newest last.
#[derive(Debug, Default)]
pub(crate) struct Notices {
    items: VecDeque<String>,
}

impl Notices {
    /// Remember a notice with its UTC time. Empty notices are ignored; only the last 50 are kept.
    pub(crate) fn record(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let now = crate::platform::services::utc_now();
        if self.items.len() == KEPT {
            self.items.pop_front();
        }
        self.items.push_back(format!("{:02}:{:02}:{:02}  {}", now.hour, now.minute, now.second, text.trim()));
    }

    pub(super) fn text(&self) -> String {
        if self.items.is_empty() { "No notifications in this session.".into() } else { self.items.iter().map(String::as_str).collect::<Vec<_>>().join("\n") }
    }
}

impl Application {
    pub(super) fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tell("About Note++", &about_text(), Icon::Info, window, cx);
    }

    pub(super) fn report_issue(&mut self, cx: &mut Context<Self>) {
        self.open_link(&report_url(), cx);
    }

    /// Open a web or mail link in the system's program; anything else is refused and reported.
    pub(crate) fn open_link(&mut self, target: &str, cx: &mut Context<Self>) {
        if let Err(error) = crate::platform::services::open_link(target) {
            self.report(format!("Cannot open the link: {error}"), cx);
        }
    }

    pub(super) fn notice_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.services.notices.text();
        self.show_text(&text, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_fifty_notices_are_kept() {
        let mut notices = Notices::default();
        assert_eq!(notices.text(), "No notifications in this session.");
        for number in 0..60 {
            notices.record(&format!("notice {number}"));
        }
        notices.record("   ");
        assert_eq!(notices.text().lines().count(), KEPT);
        assert!(notices.text().contains("notice 59") && !notices.text().contains("notice 9\n") && !notices.text().ends_with("notice 9"));
        assert!(!notices.text().contains("notice 0\n") && !notices.text().contains("notice 5\n"));
    }

    #[test]
    fn about_and_report_name_the_build() {
        assert!(about_text().contains(notepp_core::update::VERSION));
        assert!(report_url().starts_with("https://"));
    }
}
