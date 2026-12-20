//! The remaining original services: hashing, HTTP requests, Quick Notes, passwords, updates, About/Report/links,
//! notification history, file monitoring and log follow. Each command reports its outcome; nothing succeeds silently.
use super::{Application, Page};
use gpui_kit::{Context, Window};
use notepp_core::commands::{
    ID_ABOUT, ID_BRAIN_CAPTURE, ID_BRAIN_EXPORT, ID_BRAIN_FOLDER, ID_BRAIN_PANEL, ID_BRAIN_SEARCH, ID_BRAIN_SELECTION, ID_BRAIN_TODAY, ID_HASH_BASE,
    ID_HTTP_SEND, ID_LOG_FOLLOW, ID_MCP_LOG, ID_MCP_STOP, ID_MONITOR, ID_NOTICE_HISTORY, ID_PASSWORDS, ID_PW_LOCK, ID_PW_TOOLBAR, ID_REPORT_ISSUE,
    ID_UPDATE_AUTO, ID_UPDATE_CHECK, ID_UPDATE_PILL,
};

mod about;
mod brain;
mod clip_history;
mod clip_panel;
mod dialog;
mod error;
mod hash;
mod http;
mod mcp;
mod monitor;
mod passwords;
mod settings;
mod update;

pub(crate) use about::Notices;

/// Everything the services own: attach one as `Application::services` (`Default`).
#[derive(Debug, Default)]
pub(crate) struct Services {
    pub(crate) notices: Notices,
    clip: clip_history::Clips,
    http: http::Http,
    mcp: mcp::Mcp,
    monitors: monitor::Monitors,
    update: update::Updates,
}

impl Services {
    /// Stop waiting for a request in flight (called by the application's Cancel).
    pub(crate) fn cancel_all(&mut self) {
        self.http.cancel();
        self.mcp.drain("The user cancelled the work in progress.");
    }

    /// A request is in flight, so the Cancel command is meaningful.
    pub(crate) fn has_pending_work(&self) -> bool {
        self.http.is_running()
    }

    /// The update notice for the toolbar, if there is one.
    pub(crate) fn update_pill(&self, automatic: bool) -> Option<String> {
        update::pill(&self.update.state, automatic, self.update.progress.load(std::sync::atomic::Ordering::Relaxed))
    }
}

pub(super) const COMMANDS: &[usize] = &[
    ID_HASH_BASE,
    ID_HASH_BASE + 1,
    ID_HASH_BASE + 2,
    ID_HASH_BASE + 10,
    ID_HASH_BASE + 11,
    ID_HASH_BASE + 12,
    ID_HASH_BASE + 20,
    ID_HASH_BASE + 21,
    ID_HASH_BASE + 22,
    ID_HASH_BASE + 30,
    ID_HASH_BASE + 31,
    ID_HASH_BASE + 32,
    ID_HTTP_SEND,
    ID_PASSWORDS,
    ID_PW_LOCK,
    ID_PW_TOOLBAR,
    ID_MCP_STOP,
    ID_MCP_LOG,
    ID_UPDATE_PILL,
    ID_UPDATE_CHECK,
    ID_UPDATE_AUTO,
    ID_BRAIN_CAPTURE,
    ID_BRAIN_SELECTION,
    ID_BRAIN_TODAY,
    ID_BRAIN_SEARCH,
    ID_BRAIN_FOLDER,
    ID_BRAIN_EXPORT,
    ID_BRAIN_PANEL,
    ID_MONITOR,
    ID_LOG_FOLLOW,
    ID_ABOUT,
    ID_REPORT_ISSUE,
    ID_NOTICE_HISTORY,
];

/// Commands that need a text document in front.
const NEEDS_DOCUMENT: &[usize] = &[ID_HTTP_SEND, ID_MONITOR, ID_LOG_FOLLOW, ID_BRAIN_SELECTION];

impl Application {
    /// Whether a services command can run now.
    pub(super) fn services_enabled(&self, id: usize) -> bool {
        if hash::decode(id).is_some_and(|(_, mode)| mode == hash::Mode::Selection) || NEEDS_DOCUMENT.contains(&id) {
            return matches!(self.pages.get(self.active), Some(Page::Document(_)));
        }
        COMMANDS.contains(&id)
    }

    /// Run a services command. True when `id` belongs to the services, whatever the outcome (which is reported).
    pub(super) fn services_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((algo, mode)) = hash::decode(id) {
            self.hash_command(algo, mode, window, cx);
            return true;
        }
        match id {
            ID_HTTP_SEND => self.http_send(window, cx),
            ID_PASSWORDS | ID_PW_TOOLBAR => self.passwords_open(window, cx),
            ID_PW_LOCK => self.passwords_lock(cx),
            ID_MCP_STOP => self.mcp_stop(cx),
            ID_MCP_LOG => self.mcp_log(window, cx),
            ID_UPDATE_PILL => self.update_pill_action(window, cx),
            ID_UPDATE_CHECK => self.update_check(true, window, cx),
            ID_UPDATE_AUTO => self.update_toggle_auto(cx),
            ID_BRAIN_CAPTURE => self.brain_capture(window, cx),
            ID_BRAIN_SELECTION => self.brain_capture_selection(window, cx),
            ID_BRAIN_TODAY => self.brain_today(window, cx),
            ID_BRAIN_SEARCH => self.brain_search(window, cx),
            ID_BRAIN_FOLDER => self.brain_folder(cx),
            ID_BRAIN_EXPORT => self.brain_export(window, cx),
            ID_BRAIN_PANEL => self.brain_panel(window, cx),
            ID_MONITOR => self.monitor_toggle(window, cx),
            ID_LOG_FOLLOW => self.log_follow(window, cx),
            ID_ABOUT => self.about(window, cx),
            ID_REPORT_ISSUE => self.report_issue(cx),
            ID_NOTICE_HISTORY => self.notice_history(window, cx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hash_id_is_a_command_and_nothing_else_is() {
        for id in COMMANDS.iter().filter(|id| (ID_HASH_BASE..ID_HASH_BASE + 40).contains(id)) {
            assert!(hash::decode(*id).is_some());
        }
        let hashes = (ID_HASH_BASE..ID_HASH_BASE + 40).filter(|id| hash::decode(*id).is_some()).count();
        assert_eq!(hashes, 12);
        assert_eq!(COMMANDS.iter().filter(|id| hash::decode(**id).is_some()).count(), 12);
        assert!(!COMMANDS.contains(&1));
    }

    #[test]
    fn command_ids_are_unique() {
        let mut ids = COMMANDS.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len());
    }
}
