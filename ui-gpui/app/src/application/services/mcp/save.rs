//! The agent's save of a text document: answered only when the save has really ended, with what happened.
use super::pages::{Start, Step};
use super::{Application, agent};
use crate::application::files::{SaveDone, SaveEnd};
use gpui_kit::{Context, Window};
use notepp_core::{error::Error as CoreError, mcp::args::Args};
use serde_json::{Value, json};
use std::path::PathBuf;

/// What the agent is told when its save has ended.
pub(super) fn saved_reply(tab: u64, end: SaveEnd) -> Result<Value, CoreError> {
    match end {
        SaveEnd::Committed { path, current: true } => Ok(json!({ "tab": tab, "path": path.display().to_string(), "saved": true })),
        SaveEnd::Committed { path, current: false } => Ok(json!({
            "tab": tab, "path": path.display().to_string(), "saved": true, "modified": true,
            "note": "The file was written, but newer edits arrived while saving, so the tab is still modified.",
        })),
        SaveEnd::Cancelled => Err(agent("The save was cancelled. Nothing was written.")),
        SaveEnd::Failed(message) => Err(agent(format!("The save failed: {message}"))),
    }
}

impl Application {
    /// Start saving the named (or active) text tab. A different path is create-only; the stale-disk check runs on the worker.
    pub(super) fn mcp_save_text(&mut self, request: u64, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let tab = self.mcp_tab(args)?;
        let asked = args.opt_text("path")?.map(PathBuf::from);
        let revision = self.agent_revision(tab.id, cx);
        let id = tab.id;
        let then: SaveDone = Box::new(move |app, end, _, _| app.mcp_save_ended(request, id, end));
        self.agent_save_notify(id, revision, asked, Some(then), window, cx).map_err(|error| agent(error.to_string()))?;
        Ok(Start::Wait(Step::Save))
    }

    fn mcp_save_ended(&mut self, request: u64, tab: u64, end: SaveEnd) {
        if let Some(pending) = self.mcp_take_pending(request) {
            super::pages::finish(pending.job, &pending.target, saved_reply(tab, end));
        }
    }

    /// Whether `save_document` is about a text tab (the named one, or the active one when none is named).
    pub(super) fn mcp_save_is_text(&self, args: Args<'_>) -> bool {
        match args.number("tab") {
            Ok(Some(id)) => self.document_index(id).is_some(),
            _ => self.active_media().is_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_committed_save_is_a_success() {
        let path = PathBuf::from("a.txt");
        assert_eq!(saved_reply(1, SaveEnd::Committed { path: path.clone(), current: true }).ok(), Some(json!({ "tab": 1, "path": "a.txt", "saved": true })));
        assert!(saved_reply(1, SaveEnd::Committed { path, current: false }).is_ok_and(|v| v["modified"] == true));
        assert!(saved_reply(1, SaveEnd::Cancelled).is_err());
        assert!(saved_reply(1, SaveEnd::Failed("disk full".into())).is_err_and(|e| e.to_string().contains("disk full")));
    }
}
