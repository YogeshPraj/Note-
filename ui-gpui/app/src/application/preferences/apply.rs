//! Applying preference changes: the settings rows' values become core settings, and the application follows live.
use super::{
    catalog, colours, context,
    intent::{self, Intent},
    shortcuts,
};
use crate::application::{Application, Page};
use gpui_kit::{Context, Window};
use notepp_core::settings::PRESETS;
use notepp_core::settings_pages::{Action, Change, Value as CoreValue, change};
use notepp_ui_gpui::{
    contract::{
        error::{Result, UiError},
        settings::Value,
    },
    settings::Settings,
};
use std::{fmt::Display, path::Path};

pub(super) const FONT_KEY: &str = "font_family";
pub(super) const UI_SIZE_KEY: &str = "ui_font_size";
const MAX_FONT_NAME: usize = 128;

fn failed(operation: &'static str, error: impl Display) -> UiError {
    UiError::Backend { operation, detail: error.to_string() }
}

/// Keys of the first minimal preferences page still accepted, so older callers keep working.
fn canonical(key: &str) -> &str {
    match key {
        "show_toolbar" => "toolbar",
        "show_tabbar" => "tabbar",
        "show_statusbar" => "statusbar",
        "tab_width" => "tab",
        "preview_remote_images" => "remote_images",
        "font" => FONT_KEY,
        other => other,
    }
}

fn core_value(value: &Value) -> Option<CoreValue> {
    match value {
        Value::Bool(on) => Some(CoreValue::Bool(*on)),
        Value::Int(n) => Some(CoreValue::Int(*n)),
        Value::Choice(i) => Some(CoreValue::Choice(*i)),
        Value::Pressed => Some(CoreValue::Pressed),
        Value::Text(_) => None,
    }
}

fn valid_font(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= MAX_FONT_NAME && !name.chars().any(char::is_control)
}

impl Application {
    pub(in crate::application) fn preference(&mut self, key: &str, value: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if let ("font", Value::Pressed) = (key, value) {
            self.choose_font(window, cx);
            return Ok(());
        }
        let key = canonical(key);
        match (key, value) {
            (FONT_KEY, Value::Text(font)) if valid_font(font) => {
                self.settings.font = font.trim().to_string();
                return self.settings_applied(false, window, cx);
            }
            (FONT_KEY, _) => return Err(UiError::InvalidInput("Enter an installed font family name")),
            (intent::KEY_SHORTCUTS | intent::KEY_COLOURS | intent::KEY_CONTEXT, Value::Text(text)) => return self.apply_intent(text, window, cx),
            (UI_SIZE_KEY, Value::Int(points)) => {
                self.settings.ui_font_size = i32::try_from(*points).unwrap_or(0);
                self.settings.clamp();
                return self.settings_applied(false, window, cx);
            }
            ("dark", Value::Bool(dark)) => return self.apply_theme(usize::from(*dark), window, cx),
            _ => {}
        }
        let core = core_value(value).ok_or(UiError::InvalidInput("Invalid preference value"))?;
        let remote_images = self.settings.preview_remote_images;
        match change(&mut self.settings, key, &core) {
            Change::Setting { rebuild } => {
                self.settings_applied(rebuild, window, cx)?;
                self.remote_images_changed(remote_images, window, cx);
                Ok(())
            }
            Change::Action(action) => self.preference_action(action, window, cx),
            Change::Nothing => Err(UiError::InvalidInput("Unknown preference")),
        }
    }

    fn remote_images_changed(&mut self, before: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.enabled && before != self.settings.preview_remote_images {
            self.toggle_preview(window, cx);
            self.toggle_preview(window, cx);
        }
    }

    /// Make the new settings live: editors, chrome visibility, preview, and the isolated profile.
    pub(super) fn settings_applied(&mut self, rebuild: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        colours::apply_look(&self.settings, self.dark, cx)?;
        for page in &self.pages {
            if let Page::Document(doc) = page {
                doc.editor.update(cx, |editor, cx| editor.configure(&self.settings, cx));
            }
        }
        self.update_visibility(window, cx);
        self.configure_chrome(cx);
        self.preview.changed = true;
        self.save_preferences(cx);
        if rebuild { self.rebuild_preferences(window, cx) } else { Ok(()) }
    }

    /// Theme `index` of the core's theme list: the two defaults, then the presets; the preset decides light or dark.
    pub(super) fn apply_theme(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let (dark, preset) = match index {
            0 => (false, None),
            1 => (true, None),
            n => n.checked_sub(2).and_then(|at| PRESETS.get(at)).map(|preset| (preset.dark, Some(preset))).ok_or(UiError::InvalidInput("Unknown theme"))?,
        };
        self.settings.apply_preset(dark, preset);
        self.dark = dark;
        self.set_media_theme(cx);
        self.settings_applied(true, window, cx)
    }

    fn preference_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        match action {
            Action::Theme(index) => self.apply_theme(index, window, cx),
            Action::Encryption(action) => {
                self.encryption_action(action, window, cx);
                Ok(())
            }
            Action::ResetColours => {
                colours::reset(&mut self.settings, self.dark);
                self.settings_applied(true, window, cx)
            }
            Action::ChooseFont => {
                self.choose_font(window, cx);
                Ok(())
            }
            other => self.service_action(other, window, cx),
        }
    }

    pub(super) fn apply_intent(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        match intent::decode(text).map_err(|error| failed("Read the preference request", error))? {
            Intent::Shortcut { id, text } => {
                self.edit_shortcuts(cx, |map| shortcuts::assign(map, id, &text).map_err(|error| failed("Assign the shortcut", error)))
            }
            Intent::ShortcutReset { id } => self.edit_shortcuts(cx, |map| {
                shortcuts::reset(map, id);
                Ok(())
            }),
            Intent::ShortcutsResetAll => self.edit_shortcuts(cx, |map| {
                map.clear();
                Ok(())
            }),
            Intent::Colour { dark, key, hex } => {
                let mut next = self.settings.clone();
                colours::set(&mut next, dark, &key, &hex).map_err(|error| failed("Set the colour", error))?;
                self.settings = next;
                self.settings_applied(false, window, cx)
            }
            Intent::ColourPick { dark, key } => {
                self.choose_role_colour(dark, key, window, cx);
                Ok(())
            }
            Intent::ColoursReset { dark } => {
                colours::reset(&mut self.settings, dark);
                self.settings_applied(true, window, cx)
            }
            Intent::ThemeImport { path } if path.is_empty() => {
                self.theme_file(true, window, cx);
                Ok(())
            }
            Intent::ThemeExport { path } if path.is_empty() => {
                self.theme_file(false, window, cx);
                Ok(())
            }
            Intent::ThemeImport { path } => {
                self.import_theme(Path::new(&path), window, cx);
                Ok(())
            }
            Intent::ThemeExport { path } => {
                self.export_theme(Path::new(&path), window, cx);
                Ok(())
            }
            Intent::Context { names } => {
                self.preferences.context_menu =
                    context::rewrite(&self.preferences.context_menu, &names).map_err(|error| failed("Save the context menu", error))?;
                self.settings_applied(false, window, cx)
            }
            Intent::ContextText { text } => {
                self.preferences.context_menu = context::validate_text(&text).map_err(|error| failed("Save the context menu", error))?;
                self.settings_applied(false, window, cx)
            }
        }
    }

    pub(super) fn use_font(&mut self, face: &str, points: i32, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if !valid_font(face) {
            return Err(UiError::InvalidInput("Enter an installed font family name"));
        }
        self.settings.font = face.trim().to_string();
        self.settings.font_size = points;
        self.settings.clamp();
        self.settings_applied(true, window, cx)
    }

    /// Import a theme file on a worker (cancel = Cancel File Work); the result is adopted only if the colours are unchanged meanwhile.
    ///
    /// A failed or cancelled import is reported when the worker ends.
    pub(super) fn import_theme(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (snapshot, source, shown) = (self.settings.clone(), path.to_path_buf(), path.display().to_string());
        self.run_job(
            "Importing theme...",
            false,
            window,
            cx,
            move |cancel| colours::import(&snapshot, &source, cancel).map_err(|error| std::io::Error::other(format!("Import the theme: {error}"))),
            move |app, imported, window, cx| {
                let count = imported.count;
                if !imported.adopt(&mut app.settings) {
                    return app.report("The colours changed while the theme was read; nothing was imported.", cx);
                }
                match app.settings_applied(true, window, cx) {
                    Ok(()) => {
                        app.message = format!("Imported {count} theme colours from {shown}.");
                        app.sync(cx);
                    }
                    Err(error) => app.report(error, cx),
                }
            },
        );
    }

    /// Export the current colours on a worker through the atomic write; a failure or cancel keeps the existing file.
    fn export_theme(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (snapshot, target, shown) = (self.settings.clone(), path.to_path_buf(), path.display().to_string());
        self.run_job(
            "Exporting theme...",
            true,
            window,
            cx,
            move |cancel| colours::export(&snapshot, &target, cancel).map_err(|error| std::io::Error::other(format!("Export the theme: {error}"))),
            move |app, (), _, cx| {
                app.message = format!("Theme exported to {shown}.");
                app.sync(cx);
            },
        );
    }

    pub(super) fn theme_exported(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.export_theme(path, window, cx);
    }
    /// Change the shortcut overrides atomically; conflicts stay reported (the core keeps the loser on its default).
    fn edit_shortcuts(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut std::collections::BTreeMap<String, String>) -> Result<()>) -> Result<()> {
        let mut next = self.settings.shortcuts.clone();
        edit(&mut next)?;
        self.settings.shortcuts = next;
        self.save_preferences(cx);
        self.bind_commands(cx);
        self.configure_chrome(cx);
        if let Some(problem) = shortcuts::problems(&self.settings.shortcuts).first() {
            self.message = problem.to_string();
            self.sync(cx);
        }
        Ok(())
    }

    /// Rebuild the pages so rows show the new state; the editors' views keep their own local state across a rebuild.
    pub(super) fn rebuild_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.refresh_service_facts();
        let pages = catalog::build(&self.settings, self.dark, &self.preferences);
        let view: Option<gpui_kit::Entity<Settings>> =
            self.pages.iter().find_map(|page| if let Page::Preferences(view) = page { Some(view.clone()) } else { None });
        match view {
            Some(view) => view.update(cx, |settings, cx| settings.replace_pages(pages, window, cx)),
            None => Ok(()),
        }
    }
}
