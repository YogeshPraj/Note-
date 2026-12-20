//! Open and Save through the system's own file dialogs (GPUI's platform prompts). They take no file-type list, so a
//! saved name without an extension gets the selected filter's, as the custom picker and Windows' own default
//! extension did; the system dialog itself asks before replacing an existing file.

use super::{GpuiDialogs, backend, session::Pending};
use crate::{
    GpuiContext,
    contract::{
        dialog::{FileRequest, FileSelection, Response},
        error::UiError,
    },
};
use gpui::PathPromptOptions;
use std::{path::PathBuf, rc::Rc};

pub(super) fn open(context: &mut GpuiContext<'_>, request: &FileRequest, pending: Rc<Pending>) {
    if let Err(error) = request.validate() {
        pending.finish(Err(error), context.app);
        return;
    }
    let options = PathPromptOptions { files: true, directories: false, multiple: request.multiple, prompt: Some(request.title.clone().into()) };
    let receiver = context.app.prompt_for_paths(options);
    GpuiDialogs::wait(context.app, pending, async move {
        let paths = receiver.await.map_err(|error| backend("Receiving the files to open", error))?.map_err(|error| backend("Choosing files", error))?;
        Ok(Response::Files(paths.filter(|paths| !paths.is_empty())))
    });
}

pub(super) fn save(context: &mut GpuiContext<'_>, request: &FileRequest, pending: Rc<Pending>) {
    let checked = request.validate().and(if request.multiple { Err(UiError::InvalidInput("A save picker cannot select multiple files")) } else { Ok(()) });
    if let Err(error) = checked {
        pending.finish(Err(error), context.app);
        return;
    }
    let directory = request.directory.clone().unwrap_or_default();
    let name = (!request.name.is_empty()).then_some(request.name.as_str());
    let receiver = context.app.prompt_for_new_path(&directory, name);
    let (filter, extension) = (request.filter, default_extension(request));
    GpuiDialogs::wait(context.app, pending, async move {
        let path =
            receiver.await.map_err(|error| backend("Receiving the save destination", error))?.map_err(|error| backend("Choosing where to save", error))?;
        Ok(Response::Saved(path.map(|path| FileSelection { path: with_extension(path, extension.as_deref()), filter })))
    });
}

/// The selected filter's first pattern as an extension, when it names one (`*.md`, not `*` or `*.*`).
fn default_extension(request: &FileRequest) -> Option<String> {
    let pattern = request.filters.get(request.filter)?.patterns.first()?;
    let extension = pattern.strip_prefix("*.")?;
    (!extension.is_empty() && !extension.contains(['*', '?', '['])).then(|| extension.to_owned())
}

fn with_extension(path: PathBuf, extension: Option<&str>) -> PathBuf {
    match extension {
        Some(extension) if path.extension().is_none() => path.with_extension(extension),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::dialog::FileFilter;

    #[test]
    fn a_name_without_extension_takes_the_selected_filters() {
        let mut request = FileRequest::new("Save", vec![FileFilter::new("All", &["*.*"]), FileFilter::new("Markdown", &["*.md", "*.markdown"])]);
        assert_eq!(default_extension(&request), None);
        request.filter = 1;
        assert_eq!(default_extension(&request).as_deref(), Some("md"));
        assert_eq!(with_extension(PathBuf::from("notes"), Some("md")), PathBuf::from("notes.md"));
        assert_eq!(with_extension(PathBuf::from("notes.txt"), Some("md")), PathBuf::from("notes.txt"));
    }
}
