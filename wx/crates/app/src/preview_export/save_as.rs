//! Markdown Save As selects a document destination or reuses the rendered preview exporter.

use std::path::{Path, PathBuf};

use notepp_core::commands as c;
use notepp_core::error::Error;

use crate::app::Shared;
use crate::widgets::ask;

const FORMATS: [(&str, &str); 6] = [("Markdown", "md"), ("Text", "txt"), ("All files", "*"), ("PDF", "pdf"), ("Word document", "docx"), ("PNG image", "png")];

pub(crate) fn run(shared: &Shared) {
    let (frame, title, source, tab, key) = {
        let app = shared.borrow();
        let tab = &app.ws.tabs[app.ws.active];
        (app.frame, tab.title.clone(), tab.path.clone(), tab.id, app.ws.preview_key())
    };
    let directory = source.as_deref().and_then(Path::parent).map(|p| p.to_string_lossy().into_owned());
    let name = Path::new(&title).file_stem().unwrap_or_default().to_string_lossy();
    let wildcard = FORMATS.iter().map(|(label, ext)| format!("{label} (*.{ext})|*.{ext}")).collect::<Vec<_>>().join("|");
    let Some((picked, selected)) = ask::save_file_typed(&frame, "Save As", directory.as_deref(), &name, &wildcard, 0) else { return };
    let (path, command) = match destination(&picked, selected) {
        Ok(destination) => destination,
        Err(error) => return super::report(shared, &error),
    };
    if path != picked && path.exists() && !ask::yes_no(&frame, "Replace file", &format!("{} already exists. Replace it?", path.display()), true) {
        return;
    }
    let current = {
        let app = shared.borrow();
        app.ws.tabs[app.ws.active].id == tab && app.ws.preview_key() == key
    };
    if !current {
        return super::report(shared, &Error::Request("The document changed while choosing a destination. Use Save As again.".into()));
    }
    if let Some(command) = command {
        super::start_at(shared, command, Some(path));
    } else {
        let mut app = shared.borrow_mut();
        let crate::app::App { ws, ui, .. } = &mut *app;
        ws.save_as_to(ui, path);
        app.refresh();
    }
}

fn export_command(extension: &str) -> Option<usize> {
    match extension.to_ascii_lowercase().as_str() {
        "pdf" => Some(c::ID_PREVIEW_PDF),
        "docx" => Some(c::ID_PREVIEW_DOCX),
        "png" => Some(c::ID_PREVIEW_PNG),
        _ => None,
    }
}

fn destination(picked: &Path, selected: usize) -> Result<(PathBuf, Option<usize>), Error> {
    let (_, extension) = FORMATS.get(selected).ok_or_else(|| Error::InvalidRequest("Choose a supported Save As file type.".into()))?;
    let mut path = picked.to_path_buf();
    if path.extension().is_none() && *extension != "*" {
        path.set_extension(extension);
    }
    let actual = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    if export_command(extension).is_some() && !actual.eq_ignore_ascii_case(extension) {
        return Err(Error::InvalidRequest(format!("Choose a .{extension} destination for this file type.")));
    }
    let command = export_command(actual);
    Ok((path, command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_types_supply_extensions_and_route_to_preview_commands() {
        for (selected, ext, command) in [(3, "pdf", c::ID_PREVIEW_PDF), (4, "docx", c::ID_PREVIEW_DOCX), (5, "png", c::ID_PREVIEW_PNG)] {
            assert_eq!(destination(Path::new("report"), selected).unwrap(), (PathBuf::from(format!("report.{ext}")), Some(command)));
            assert_eq!(destination(Path::new(&format!("report.{}", ext.to_uppercase())), selected).unwrap().1, Some(command));
        }
    }

    #[test]
    fn typed_export_extensions_do_not_fall_through_to_text_saving() {
        for selected in 0..3 {
            for (ext, command) in [("pdf", c::ID_PREVIEW_PDF), ("docx", c::ID_PREVIEW_DOCX), ("png", c::ID_PREVIEW_PNG)] {
                assert_eq!(destination(Path::new(&format!("report.{ext}")), selected).unwrap().1, Some(command));
            }
        }
    }

    #[test]
    fn normal_document_destinations_stay_document_saves() {
        assert_eq!(destination(Path::new("report"), 0).unwrap(), (PathBuf::from("report.md"), None));
        assert_eq!(destination(Path::new("report"), 1).unwrap(), (PathBuf::from("report.txt"), None));
        assert_eq!(destination(Path::new("report"), 2).unwrap(), (PathBuf::from("report"), None));
        assert_eq!(destination(Path::new("report.markdown"), 0).unwrap(), (PathBuf::from("report.markdown"), None));
    }

    #[test]
    fn mismatched_export_extensions_are_rejected_instead_of_mislabelling_output() {
        for selected in 3..6 {
            assert!(destination(Path::new("report.md"), selected).is_err());
        }
        assert!(destination(Path::new("report"), FORMATS.len()).is_err());
    }
}
