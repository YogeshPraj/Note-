//! Preferences: the settings pages, their persistence in the isolated profile, and the commands that open them.
//! The pages come from the core's page model; see `catalog` for what is offered and `apply` for how changes go live.
mod apply;
mod catalog;
mod colour_view;
mod colours;
mod context;
mod context_view;
mod dialogs;
mod intent;
mod services;
mod shortcut_view;
mod shortcuts;
mod state;

pub(super) use state::State;

use super::{Application, Page};
use gpui_kit::{Context, Window};
use notepp_core::{commands as c, menu::MenuSpec, settings_pages::theme_names};
use notepp_ui_gpui::{
    contract::{error::Result, settings::Value},
    settings::{Settings, SettingsEvent},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read as _},
    path::Path,
    rc::Rc,
};

/// Command ids this module handles, besides `ID_PRESET_BASE + n` for every theme (see `handles`).
pub(super) const COMMANDS: &[usize] = &[
    c::ID_PREFS,
    c::ID_STYLE_CFG,
    c::ID_SHORTCUTS,
    c::ID_EDIT_CONTEXT,
    c::ID_ENC_SETTINGS,
    c::ID_IMPORT_THEME,
    c::ID_EXPORT_THEME,
    c::ID_MD_TOOLBAR,
    c::ID_UPDATE_AUTO,
];

pub(super) fn handles(id: usize) -> bool {
    COMMANDS.contains(&id) || id.checked_sub(c::ID_PRESET_BASE).is_some_and(|n| n < theme_names().len())
}

/// What the isolated profile keeps between runs (`preferences.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Configuration {
    pub settings: notepp_core::settings::Settings,
    pub dark: bool,
    /// Text of the editor's context-menu file; empty means the default menu.
    pub context_menu: String,
}

impl Application {
    /// Adopt stored preferences: bounded values, known shortcuts and colours only, and the theme they were saved with.
    ///
    /// # Errors
    /// The shared theme could not be applied.
    pub(super) fn apply_configuration(&mut self, configuration: Configuration, cx: &mut Context<Self>) -> Result<()> {
        let Configuration { mut settings, dark, context_menu } = configuration;
        settings.clamp();
        shortcuts::sanitize(&mut settings.shortcuts);
        colours::sanitize(&mut settings);
        self.settings = settings;
        self.dark = dark;
        self.set_media_theme(cx);
        self.preferences.context_menu = context::sanitize(&context_menu);
        colours::apply_look(&self.settings, dark, cx)?;
        self.bind_commands(cx);
        self.configure_chrome(cx);
        Ok(())
    }

    pub(super) fn open_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_preferences_page(None, window, cx);
    }

    /// Open (or focus) the preferences tab, on page `id` when given.
    pub(super) fn open_preferences_page(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let index = match self.pages.iter().position(|page| matches!(page, Page::Preferences(_))) {
            Some(index) => index,
            None => match self.mount_preferences(window, cx) {
                Ok(index) => index,
                Err(error) => return self.report(error, cx),
            },
        };
        self.select(index, window, cx);
        if let (Some(id), Page::Preferences(view)) = (id, &self.pages[index]) {
            let opened = view.update(cx, |settings, cx| settings.select_page(id, cx));
            if let Err(error) = opened {
                self.report(error, cx);
            }
        }
    }

    fn mount_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<usize> {
        self.refresh_service_facts();
        let pages = catalog::build(&self.settings, self.dark, &self.preferences);
        let view = Settings::mount(pages, "general", Rc::new(|_, _| Ok(())), window, cx)?;
        self.subscriptions.push(cx.subscribe_in(&view, window, |app, _, event, window, cx| {
            if let SettingsEvent::Changed { key, value } = event
                && let Err(error) = app.preference(key, value, window, cx)
            {
                app.report(error, cx);
            }
        }));
        self.pages.push(Page::Preferences(view));
        Ok(self.pages.len() - 1)
    }

    /// Handle a preferences command. True when `id` is one of them (failures are reported, never silent).
    pub(super) fn preferences_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match id {
            c::ID_PREFS => self.open_preferences(window, cx),
            c::ID_STYLE_CFG => self.open_preferences_page(Some("colours"), window, cx),
            c::ID_IMPORT_THEME => self.theme_file(true, window, cx),
            c::ID_EXPORT_THEME => self.theme_file(false, window, cx),
            c::ID_SHORTCUTS => self.open_preferences_page(Some("shortcuts"), window, cx),
            c::ID_EDIT_CONTEXT => self.open_preferences_page(Some("context"), window, cx),
            c::ID_ENC_SETTINGS => self.open_preferences_page(Some("security"), window, cx),
            c::ID_MD_TOOLBAR => {
                self.settings.md_toolbar = !self.settings.md_toolbar;
                if let Err(error) = self.settings_applied(false, window, cx) {
                    self.report(error, cx);
                }
            }
            c::ID_UPDATE_AUTO => {
                let result = self.preference("auto_update", &Value::Bool(!self.settings.auto_update), window, cx);
                if let Err(error) = result {
                    self.report(error, cx);
                }
            }
            _ => match id.checked_sub(c::ID_PRESET_BASE) {
                Some(n) if n < theme_names().len() => {
                    if let Err(error) = self.apply_theme(n, window, cx) {
                        self.report(error, cx);
                    }
                }
                _ => return false,
            },
        }
        true
    }

    pub(super) fn save_preferences(&mut self, cx: &mut Context<Self>) {
        self.recovery.changed = true;
        self.message = "Preferences changed; saving to the isolated GPUI profile.".into();
        self.sync(cx);
    }

    pub(super) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.apply_theme(usize::from(!self.dark), window, cx) {
            self.report(error, cx);
        }
    }

    pub(super) fn configuration(&self) -> Configuration {
        Configuration { settings: self.settings.clone(), dark: self.dark, context_menu: self.preferences.context_menu.clone() }
    }

    /// The editor's right-click menu from the user's context-menu list, with the effective shortcuts.
    pub(in crate::application) fn context_menu_spec(&self, json: bool) -> MenuSpec {
        context::menu(&self.preferences.context_menu, &self.settings.shortcuts, json)
    }
}

pub(super) fn load(profile: &Path) -> io::Result<Configuration> {
    match std::fs::File::open(profile.join("preferences.json")) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
            if bytes.len() > 1024 * 1024 {
                return Err(io::Error::other("Preferences exceed the 1 MiB limit."));
            }
            serde_json::from_slice(&bytes).map_err(io::Error::other)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Configuration::default()),
        Err(error) => Err(error),
    }
}

pub(super) fn save(profile: &Path, configuration: &Configuration) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(configuration).map_err(io::Error::other)?;
    notepp_core::files::atomic_write(&profile.join("preferences.json"), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_preferences_survive_a_round_trip_and_old_files_still_load() {
        let dir = std::env::temp_dir().join(format!("notepp-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut configuration = Configuration { dark: true, context_menu: "Edit: Cut\n".into(), ..Configuration::default() };
        configuration.settings.shortcuts.insert("3301".into(), "Ctrl+Alt+P".into());
        save(&dir, &configuration).unwrap();
        let loaded = load(&dir).unwrap();
        assert!(loaded.dark && loaded.context_menu == "Edit: Cut\n");
        assert_eq!(loaded.settings.shortcuts.get("3301").map(String::as_str), Some("Ctrl+Alt+P"));
        std::fs::write(dir.join("preferences.json"), br#"{"dark":true}"#).unwrap();
        assert_eq!(load(&dir).unwrap().context_menu, "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_handled_commands_include_every_theme_and_nothing_else() {
        assert!(handles(c::ID_SHORTCUTS) && handles(c::ID_PRESET_BASE) && handles(c::ID_PRESET_BASE + theme_names().len() - 1));
        assert!(!handles(c::ID_PRESET_BASE + theme_names().len()) && !handles(c::ID_THEME));
    }
}
