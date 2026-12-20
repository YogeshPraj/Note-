//! The only translation between portable file filters and wx wildcard syntax.
use crate::contract::{
    dialog::{FileFilter, FileRequest, FileSelection},
    error::{Result, UiError},
};
use std::path::PathBuf;
use wxdragon::prelude::*;

pub(super) fn backend(operation: &'static str, detail: impl Into<String>) -> UiError {
    UiError::Backend { operation, detail: detail.into() }
}

pub(super) fn accepted(code: i32) -> Result<bool> {
    match code {
        ID_OK => Ok(true),
        ID_CANCEL => Ok(false),
        code => Err(backend("Opening a native dialog", format!("Unexpected native result {code}"))),
    }
}

pub(super) fn legacy(title: &str, wildcard: &str) -> Result<FileRequest> {
    let fields: Vec<_> = wildcard.split('|').collect();
    if fields.len() % 2 != 0 {
        return Err(UiError::InvalidInput("A native file filter is missing its patterns"));
    }
    let filters = fields.as_chunks::<2>().0.iter().map(|p| FileFilter::new(p[0], &p[1].split(';').collect::<Vec<_>>())).collect();
    let request = FileRequest::new(title, filters);
    request.validate()?;
    Ok(request)
}

fn builder(parent: &impl WxWidget, request: &FileRequest, saving: bool) -> Result<FileDialog> {
    crate::backend::ensure(parent)?;
    request.validate()?;
    let wildcard = request.filters.iter().map(|f| format!("{}|{}", f.label, f.patterns.join(";"))).collect::<Vec<_>>().join("|");
    if saving && request.multiple {
        return Err(UiError::InvalidInput("A save dialog cannot select multiple paths"));
    }
    let style = if saving {
        FileDialogStyle::Save | FileDialogStyle::OverwritePrompt
    } else if request.multiple {
        FileDialogStyle::Open | FileDialogStyle::FileMustExist | FileDialogStyle::Multiple
    } else {
        FileDialogStyle::Open | FileDialogStyle::FileMustExist
    };
    let mut builder = FileDialog::builder(parent).with_message(&request.title).with_default_file(&request.name).with_wildcard(&wildcard).with_style(style);
    if let Some(directory) = &request.directory {
        builder = builder.with_default_dir(directory.to_str().ok_or(UiError::InvalidInput("The dialog folder is not valid Unicode"))?);
    }
    let filter = i32::try_from(request.filter).map_err(|_| UiError::InvalidInput("Too many file filters"))?;
    let dialog = builder.build();
    dialog.set_filter_index(filter);
    Ok(dialog)
}

pub(super) fn open(parent: &impl WxWidget, request: &FileRequest) -> Result<Option<Vec<PathBuf>>> {
    let dialog = builder(parent, request, false)?;
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    let paths = if request.multiple { dialog.get_paths() } else { dialog.get_path().into_iter().collect() };
    if paths.is_empty() || paths.iter().any(String::is_empty) {
        return Err(backend("Opening files", "The dialog accepted without a path"));
    }
    Ok(Some(paths.into_iter().map(PathBuf::from).collect()))
}

pub(super) fn save(parent: &impl WxWidget, request: &FileRequest) -> Result<Option<FileSelection>> {
    let dialog = builder(parent, request, true)?;
    if !accepted(dialog.show_modal())? {
        return Ok(None);
    }
    let chosen = usize::try_from(dialog.get_filter_index()).map_err(|_| backend("Saving a file", "The dialog returned an invalid filter"))?;
    if chosen >= request.filters.len() {
        return Err(backend("Saving a file", "The dialog returned an unknown filter"));
    }
    let path = dialog.get_path().filter(|p| !p.is_empty()).ok_or_else(|| backend("Saving a file", "The dialog accepted without a path"))?;
    Ok(Some(FileSelection { path: PathBuf::from(path), filter: chosen }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_failure_is_not_treated_as_user_cancellation() {
        assert_eq!(accepted(ID_CANCEL), Ok(false));
        assert!(matches!(accepted(-999), Err(UiError::Backend { .. })));
    }

    #[test]
    fn compatibility_filters_keep_labels_and_each_separate_pattern() {
        let request = legacy("Open", "Images|*.png;*.jpg|All files|*.*").unwrap();
        assert_eq!(request.filters, vec![FileFilter::new("Images", &["*.png", "*.jpg"]), FileFilter::new("All files", &["*.*"])]);
        assert!(matches!(legacy("Open", "Images|*.png|missing patterns"), Err(UiError::InvalidInput(_))));
    }
}
