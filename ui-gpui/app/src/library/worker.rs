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
}

impl Filter {
    /// One search box: words starting with `#` are exact tags, every other word must appear.
    pub(super) fn parse(query: &str) -> Self {
        let (tags, words): (Vec<&str>, Vec<&str>) = query.split_whitespace().partition(|word| word.starts_with('#') && word.len() > 1);
        Self { text: words.join(" "), tags: tags.into_iter().map(str::to_owned).collect() }
    }
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    /// The note's path under the library root.
    pub(super) relative: PathBuf,
    pub(super) title: String,
    pub(super) tags: Vec<String>,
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
        rows.push(Row { path: snapshot.root().join(&note.path), relative: note.path.clone(), title: note.title.clone(), tags: note.tags.clone() });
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
    fn one_query_splits_into_words_and_exact_tags() {
        let filter = Filter::parse("  ship #work café #  #rust ");
        assert_eq!(filter.text, "ship café #");
        assert_eq!(filter.tags, ["#work", "#rust"]);
        assert_eq!(Filter::parse("").text, "");
    }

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
