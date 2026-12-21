//! Dialog data and completion delivery. Implementations may finish now (modal) or on a later UI turn.
use crate::{
    error::{Result, UiError},
    geom::Rgb,
};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Info,
    Question,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buttons {
    Ok,
    YesNo {
        safe_no: bool,
    },
    YesNoCancel,
    /// Unsaved work: `Yes` saves, `No` discards, `Cancel` keeps it open.
    SaveDiscardCancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Ok,
    Yes,
    No,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub text: String,
    pub icon: Icon,
    pub buttons: Buttons,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    pub label: String,
    pub patterns: Vec<String>,
}

impl FileFilter {
    pub fn new(label: &str, patterns: &[&str]) -> Self {
        Self { label: label.into(), patterns: patterns.iter().map(|p| (*p).into()).collect() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequest {
    pub title: String,
    pub filters: Vec<FileFilter>,
    pub directory: Option<PathBuf>,
    pub name: String,
    pub filter: usize,
    pub multiple: bool,
}

impl FileRequest {
    pub fn new(title: &str, filters: Vec<FileFilter>) -> Self {
        Self { title: title.into(), filters, directory: None, name: String::new(), filter: 0, multiple: false }
    }
    /// # Errors
    /// Rejects missing filters, invalid selection and native-filter separator injection.
    pub fn validate(&self) -> Result<()> {
        if self.filter >= self.filters.len() {
            return Err(UiError::InvalidInput("Select an existing file filter"));
        }
        for filter in &self.filters {
            if filter.label.is_empty()
                || filter.label.contains(['|', '\0'])
                || filter.patterns.is_empty()
                || filter.patterns.iter().any(|p| p.is_empty() || p.contains(['|', ';', '\0']))
            {
                return Err(UiError::InvalidInput("File filters require a label and separate nonempty patterns"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSelection {
    pub path: PathBuf,
    pub filter: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Message(Message),
    Open(FileRequest),
    Save(FileRequest),
    Folder { title: String },
    Choice { title: String, prompt: String, choices: Vec<String> },
    Colour(Rgb),
    Font { face: String, points: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Message(Reply),
    Files(Option<Vec<PathBuf>>),
    Saved(Option<FileSelection>),
    Folder(Option<PathBuf>),
    Choice(Option<usize>),
    Colour(Option<Rgb>),
    Font(Option<(String, i32)>),
}

pub type Completion = Box<dyn FnOnce(Result<Response>)>;

pub trait Dialogs<Context = ()> {
    /// Deliver exactly one completion, including cancellation or detached-owner errors.
    /// Native owners and event-loop pumping belong to the adapter, never to the caller.
    fn present(&self, context: &mut Context, request: Request, complete: Completion);
}

#[cfg(test)]
mod tests;
