//! The service buttons of the Security / AI Agents pages. Each one does its real effect or says exactly why it cannot.
use super::{Application, error::ServiceError, error::ServiceResult};
use gpui_kit::{Context, Window};
use notepp_core::settings_pages::Action;

impl Application {
    /// Carry out a service action of the settings pages.
    ///
    /// # Errors
    /// `Unavailable` for what this build does not provide; the message names it.
    pub(in crate::application) fn settings_service(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) -> ServiceResult<()> {
        match action {
            Action::CopyBrainPrompt => {
                self.copy_plain(notepp_core::brain::AGENT_PROMPT, window, cx);
                self.report("Copied the Quick Notes instructions for an agent", cx);
                Ok(())
            }
            Action::ForgetAgents => {
                self.settings.mcp_clients.clear();
                self.save_preferences(cx);
                self.report("Agents are asked again the next time they connect", cx);
                Ok(())
            }
            Action::ShowAgentLog => {
                self.mcp_log(window, cx);
                Ok(())
            }
            Action::CopyAgentSetup => self.mcp_copy_setup(window, cx),
            Action::NewAgentToken => self.mcp_new_token(cx),
            Action::BrainEncrypt(on) => self.brain_encrypt_set(on, window, cx),
            Action::Encryption(_) => Err(ServiceError::Unavailable("Encryption settings are handled by the protected-document service")),
            Action::ChooseFont | Action::Theme(_) | Action::ResetColours => Err(ServiceError::Unavailable("This action is handled by the preferences page")),
        }
    }
}
