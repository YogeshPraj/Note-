//! The native dialogs of the preferences: the font chooser and the Open / Save requests for theme files.
use crate::application::Application;
use gpui_kit::{Context, Window};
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
