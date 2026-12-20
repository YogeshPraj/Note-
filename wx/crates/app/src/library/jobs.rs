//! Owned workers. Only complete, uncancelled results may reach the native controls.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
};

use notepp_core::{
    error::Error,
    library::{Library, Progress, Snapshot},
};

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(super) struct Row {
    pub path: PathBuf,
    pub label: String,
}

#[derive(Debug)]
pub(super) enum Output {
    Scanned(Arc<Snapshot>),
    Found(Vec<Row>),
}

pub(super) struct Worker {
    handle: JoinHandle<Result<Output, Error>>,
    pub progress: Arc<Progress>,
    pub scanning: bool,
}

impl Worker {
    pub fn scan(root: PathBuf) -> Result<Self, Error> {
        Self::start(true, move |progress| {
            let snapshot = Library::open(&root)?.snapshot(progress)?;
            Ok(Output::Scanned(Arc::new(snapshot)))
        })
    }

    pub fn search(snapshot: Arc<Snapshot>, query: String, tags: Vec<String>, folder: PathBuf) -> Result<Self, Error> {
        Self::start(false, move |progress| {
            let notes = snapshot.search(&query, &tags, progress)?;
            let mut rows = Vec::new();
            for note in notes {
                if progress.cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                if !folder.as_os_str().is_empty() && !note.path.starts_with(&folder) {
                    continue;
                }
                let tags = note.tags.iter().map(|tag| format!("#{tag}")).collect::<Vec<_>>().join(" ");
                rows.push(Row { path: snapshot.root().join(&note.path), label: format!("{}  |  {}  {tags}", note.title, note.path.display()) });
            }
            Ok(Output::Found(rows))
        })
    }

    fn start(scanning: bool, task: impl FnOnce(&Progress) -> Result<Output, Error> + Send + 'static) -> Result<Self, Error> {
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let handle = thread::Builder::new()
            .name("library".into())
            .spawn(move || task(&p))
            .map_err(|error| Error::Io(format!("Cannot start the Library worker: {error}")))?;
        Ok(Self { handle, progress, scanning })
    }

    pub fn finished(&self) -> bool {
        self.handle.is_finished()
    }

    pub fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }

    pub fn join(self) -> Result<Output, Error> {
        let result = self.handle.join().map_err(|_| Error::Io("The Library worker stopped unexpectedly. Refresh to try again.".into()))?;
        if self.progress.cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { result }
    }
}
