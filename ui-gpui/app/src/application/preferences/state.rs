/// Settings rows with a real effect.
const OFFERED: &[&str] = &[
    "font",
    "font_family",
    "font_size",
    "tab",
    "spaces",
    "fold",
    "bookmark",
    "caret_line",
    "smart",
    "edge",
    "eol",
    "start_with_os",
    "auto_update",
    "mcp_on",
    "mcp_level",
    "mcp_port",
    "mcp_copy",
    "mcp_token",
    "mcp_forget",
    "mcp_log",
    "brain_prompt",
    "brain_agents",
    "brain_encrypt",
    "enc_setup",
    "enc_password",
    "enc_recovery",
    "enc_import",
    "enc_lock",
    "line_numbers",
    "toolbar",
    "tabbar",
    "statusbar",
    "remote_images",
    "encoding",
    "theme",
    "shortcuts_editor",
    "colours_editor",
    "context_editor",
];

/// What the Security and AI Agents pages say, supplied by the services owner.
#[derive(Clone, Debug, Default)]
pub(crate) struct ServiceFacts {
    pub encryption: String,
    pub unlocked: bool,
    pub agents_status: String,
    pub agents_allowed: String,
}

/// Preference state that is not a core setting. Owned by the application as one field.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// `contextmenu.txt` text of the isolated profile; empty means the default menu.
    pub context_menu: String,
    pub services: ServiceFacts,
}

/// Whether row `key` has a real effect in this application; the others are listed as unavailable.
pub(crate) fn offered(key: &str) -> bool {
    OFFERED.contains(&key) || (key == "lock" && cfg!(windows))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_with_an_effect_are_offered() {
        assert!(offered("tab") && offered("mcp_on") && offered("start_with_os"));
        assert!(offered("enc_setup") && offered("enc_lock") && offered("lock") == cfg!(windows));
    }
}
