//! Cancellable, all-or-nothing work. Paths remain native identities, never display strings.
use notepp_core::{
    error::Error,
    library::{Library, Progress, Snapshot},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

#[derive(Debug, Default)]
pub(super) struct Jobs {
    active: Option<Arc<Progress>>,
}

impl Jobs {
    pub(super) fn begin(&mut self) -> Arc<Progress> {
        self.cancel();
        let progress = Arc::new(Progress::default());
        self.active = Some(progress.clone());
        progress
    }

    pub(super) fn cancel(&mut self) {
        if let Some(progress) = self.active.take() {
            progress.cancel.store(true, Ordering::Release);
        }
    }

    pub(super) fn accept(&mut self, progress: &Arc<Progress>) -> bool {
        if !self.active.as_ref().is_some_and(|active| Arc::ptr_eq(active, progress)) {
            return false;
        }
        self.active = None;
        !progress.cancel.load(Ordering::Acquire)
    }

    pub(super) fn active(&self) -> Option<&Arc<Progress>> {
        self.active.as_ref()
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Debug)]
pub(super) enum Source {
    Scan(PathBuf),
    Search(Arc<Snapshot>),
}

#[derive(Debug, Default)]
pub(super) struct Filter {
    pub(super) text: String,
    pub(super) tags: Vec<String>,
    pub(super) folder: Option<PathBuf>,
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    pub(super) label: String,
}

#[derive(Debug)]
pub(super) struct Output {
    pub(super) snapshot: Arc<Snapshot>,
    pub(super) rows: Vec<Row>,
}

pub(super) fn run(source: Source, filter: &Filter, progress: &Progress) -> Result<Output, Error> {
    check(progress)?;
    let snapshot = match source {
        Source::Scan(root) => Arc::new(Library::open(&root)?.snapshot(progress)?),
        Source::Search(snapshot) => snapshot,
    };
    let mut rows = Vec::new();
    for note in snapshot.search(&filter.text, &filter.tags, progress)? {
        check(progress)?;
        if filter.folder.as_ref().is_some_and(|folder| !note.path.starts_with(folder)) {
            continue;
        }
        let tags = note.tags.iter().map(|tag| format!("#{tag}")).collect::<Vec<_>>().join(" ");
        rows.push(Row { path: snapshot.root().join(&note.path), label: format!("{} — {}  {tags}", note.title, note.path.display()) });
    }
    check(progress)?;
    Ok(Output { snapshot, rows })
}

fn check(progress: &Progress) -> Result<(), Error> {
    if progress.cancel.load(Ordering::Acquire) { Err(Error::Cancelled) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_completed_work_and_superseded_results_are_rejected() {
        let mut jobs = Jobs::default();
        let first = jobs.begin();
        let second = jobs.begin();
        assert!(first.cancel.load(Ordering::Acquire));
        assert!(!jobs.accept(&first));
        assert!(jobs.accept(&second));
        assert!(!jobs.accept(&second));
        let completed = jobs.begin();
        jobs.cancel();
        assert!(!jobs.accept(&completed));
    }

    #[test]
    fn drop_and_cancellation_before_publication_prevent_success() {
        let mut jobs = Jobs::default();
        let progress = jobs.begin();
        progress.cancel.store(true, Ordering::Release);
        assert!(!jobs.accept(&progress));
        assert!(matches!(run(Source::Scan(PathBuf::from("nonexistent")), &Filter::default(), &progress), Err(Error::Cancelled)));
        let pending = jobs.begin();
        drop(jobs);
        assert!(pending.cancel.load(Ordering::Acquire));
    }
}
