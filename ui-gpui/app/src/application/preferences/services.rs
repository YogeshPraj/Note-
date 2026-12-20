//! Settings buttons that need a native service (vault encryption, agent server, Brain). The services owner carries them out.
use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::settings_pages::Action;
use notepp_ui_gpui::contract::error::{Result, UiError};

impl Application {
    /// Carry out a service action of the Security / AI Agents pages through the services owner's API.
    ///
    /// # Errors
    /// The service's own failure, shown as written.
    pub(super) fn service_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.settings_service(action, window, cx).map_err(|error| UiError::Backend { operation: "Run the settings service", detail: error.to_string() })
    }

    /// The live words of the AI Agents page: the server's state and the agents the user allowed.
    pub(super) fn refresh_service_facts(&mut self) {
        let allowed = &self.settings.mcp_clients;
        self.preferences.services.agents_status = self.mcp_status();
        self.preferences.services.agents_allowed =
            if allowed.is_empty() { "No agent has been allowed yet.".into() } else { format!("Allowed: {}.", allowed.join(", ")) };
    }
}
