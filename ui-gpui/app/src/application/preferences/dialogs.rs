//! The native dialogs of the preferences: the font chooser and the Open / Save requests for theme files.
use super::colours;
use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::settings::{parse_hex, to_hex};
use notepp_ui_gpui::contract::dialog::{FileFilter, FileRequest, Request, Response};

fn theme_filters() -> Vec<FileFilter> {
    vec![FileFilter::new("Theme files", &["*.json"]), FileFilter::new("All files", &["*.*"])]
}

impl Application {
    pub(super) fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = Request::Font { face: self.settings.font.clone(), points: self.settings.font_size };
        self.present(
            request,
            |app, result, window, cx| match result {
                Ok(Response::Font(Some((face, points)))) => {
                    let outcome = app.use_font(&face, points, window, cx);
                    if let Err(error) = outcome {
                        app.report(error, cx);
                    }
                }
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// Pick the colour of role `key` with the system's dialog, starting from the one in use.
    pub(super) fn choose_role_colour(&mut self, dark: bool, key: String, window: &mut Window, cx: &mut Context<Self>) {
        let current = colours::entries(&self.settings, dark).into_iter().find(|entry| entry.key == key).and_then(|entry| parse_hex(&entry.hex));
        let Some(current) = current else { return self.report(format!("\"{key}\" is not a colour role"), cx) };
        self.present(
            Request::Colour(current),
            move |app, result, window, cx| match result {
                Ok(Response::Colour(Some(picked))) => {
                    let outcome = colours::set(&mut app.settings, dark, &key, &to_hex(picked)).map_err(|error| error.to_string());
                    if let Err(error) = outcome.and_then(|()| app.settings_applied(true, window, cx).map_err(|error| error.to_string())) {
                        app.report(error, cx);
                    }
                }
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// Ask for a theme file to import (`import`) or a place to export the current theme to.
    pub(super) fn theme_file(&mut self, import: bool, window: &mut Window, cx: &mut Context<Self>) {
        if import {
            let request = Request::Open(FileRequest::new("Import theme", theme_filters()));
            self.present(
                request,
                |app, result, window, cx| match result {
                    Ok(Response::Files(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            app.import_theme(path, window, cx);
                        }
                    }
                    Ok(_) => {}
                    Err(error) => app.report(error, cx),
                },
                window,
                cx,
            );
        } else {
            let mut file = FileRequest::new("Export theme", theme_filters());
            file.name = "theme.json".into();
            self.present(
                Request::Save(file),
                |app, result, window, cx| match result {
                    Ok(Response::Saved(Some(selection))) => app.theme_exported(&selection.path, window, cx),
                    Ok(_) => {}
                    Err(error) => app.report(error, cx),
                },
                window,
                cx,
            );
        }
    }
}
