//! Find, Count, Find All, Mark and Replace All over every open document tab: the panel's "Current tab" box is off.
//!
//! One worker job searches a snapshot of every document. Nothing is applied unless every document it touches is
//! unchanged since the snapshot, so a Replace All never covers only some of the tabs it reported.
use super::{
    engine::{self, Step},
    error::SearchError,
    ops::{self, Done, Meta, Op, select_range},
    plural,
};
use crate::application::{
    Application, Page,
    results::{Origin, ResultSet},
};
use gpui_kit::{Context, Window};
use notepp_core::search::Opts;
use std::{io, ops::Range, sync::atomic::AtomicBool};

struct Snapshot {
    text: String,
    selection: Range<usize>,
    eol: String,
    read_only: bool,
}

/// Which snapshot a match is in, and what was found there.
enum Found {
    Step(usize, Step),
    Each(Vec<(usize, Done)>, usize),
}

/// Find Next / Previous: the rest of the selected tab first, then the other tabs in tab order, then the selected tab
/// again from its other end (when wrapping is on). `tabs[0]` is the selected tab.
fn step(tabs: &[Snapshot], opts: &Opts, forward: bool, cancel: &AtomicBool) -> Result<Found, SearchError> {
    let Some(first) = tabs.first() else { return Ok(Found::Step(0, Step::NotFound)) };
    let here = engine::step(&first.text, opts, &first.selection, forward, cancel)?;
    if matches!(here, Step::Found { wrapped: false, .. }) {
        return Ok(Found::Step(0, here));
    }
    for (index, tab) in tabs.iter().enumerate().skip(1) {
        let edge = if forward { 0 } else { tab.text.len() };
        if let Step::Found { range, .. } = engine::step(&tab.text, opts, &(edge..edge), forward, cancel)? {
            return Ok(Found::Step(index, Step::Found { range, wrapped: false }));
        }
    }
    Ok(Found::Step(0, here))
}

fn each(op: Op, tabs: &[Snapshot], opts: &Opts, cancel: &AtomicBool) -> Result<Found, SearchError> {
    let mut done = Vec::new();
    let mut read_only = 0;
    for (index, tab) in tabs.iter().enumerate() {
        if tab.read_only && op == Op::ReplaceAll {
            read_only += 1;
            continue;
        }
        done.push((index, ops::work(op, &tab.text, opts, &tab.selection, &tab.eol, cancel)?));
    }
    Ok(Found::Each(done, read_only))
}

impl Application {
    /// Run `op` on every open document tab. Replace (one match) always stays in the selected tab.
    pub(super) fn search_tabs(&mut self, op: Op, opts: Opts, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.search_generation(cx);
        let active = self.document().map(|doc| doc.id);
        let mut tabs: Vec<(Meta, String, Snapshot)> = Vec::new();
        for page in &self.pages {
            if let Page::Document(doc) = page {
                let model = &doc.editor.read(cx).model;
                let title =
                    doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into());
                let snapshot = Snapshot { text: model.text(), selection: model.selection(), eol: model.eol().to_owned(), read_only: model.is_read_only() };
                tabs.push((Meta { id: doc.id, revision: model.revision(), generation }, title, snapshot));
            }
        }
        if let Op::Step(forward) = op {
            let at = tabs.iter().position(|(meta, ..)| Some(meta.id) == active).unwrap_or(0);
            tabs.rotate_left(at);
            if !forward && tabs.len() > 1 {
                tabs[1..].reverse();
            }
        }
        let (metas, snapshots): (Vec<_>, Vec<_>) = tabs.into_iter().map(|(meta, title, snapshot)| ((meta, title), snapshot)).unzip();
        self.run_job(
            "Searching open tabs...",
            false,
            window,
            cx,
            move |cancel| {
                match op {
                    Op::Step(forward) => step(&snapshots, &opts, forward, cancel),
                    _ => each(op, &snapshots, &opts, cancel),
                }
                .map_err(io::Error::from)
            },
            move |app, found, window, cx| match app.tabs_apply(&metas, found, window, cx) {
                Ok(message) => app.search_say(message, cx),
                Err(error) => app.report(error, cx),
            },
        );
    }

    fn tabs_apply(&mut self, metas: &[(Meta, String)], found: Found, window: &mut Window, cx: &mut Context<Self>) -> Result<String, SearchError> {
        match found {
            Found::Step(_, Step::NotFound) => Ok("No match in any open tab.".into()),
            Found::Step(index, Step::Found { range, wrapped }) => {
                let (meta, title) = metas.get(index).ok_or(SearchError::Stale("The document"))?;
                let editor = self.search_fresh(*meta, cx)?;
                let page = self.document_index(meta.id).ok_or(SearchError::Stale("The document"))?;
                self.select(page, window, cx);
                select_range(&editor, range, window, cx)?;
                Ok(match (index, wrapped) {
                    (0, true) => "Reached the last tab; continued from the other end.".into(),
                    (0, false) => "Found.".into(),
                    _ => format!("Found in {title}."),
                })
            }
            Found::Each(done, read_only) => self.tabs_each(metas, done, read_only, window, cx),
        }
    }

    fn tabs_each(
        &mut self,
        metas: &[(Meta, String)],
        done: Vec<(usize, Done)>,
        read_only: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, SearchError> {
        let mut fresh = Vec::new();
        for (index, result) in done {
            let (meta, title) = metas.get(index).ok_or(SearchError::Stale("The document"))?;
            fresh.push((*meta, title.clone(), self.search_fresh(*meta, cx)?, result));
        }
        let (mut total, mut tabs, mut entries) = (0, 0, Vec::new());
        let (mut marked, mut replaced) = (false, false);
        for (meta, title, editor, result) in fresh {
            let (count, found) = match result {
                Done::Count(count) => (count, Vec::new()),
                Done::Edits(edits) => {
                    replaced = true;
                    if !edits.is_empty() {
                        ops::apply_edits(&editor, &edits, window, cx)?;
                    }
                    (edits.len(), Vec::new())
                }
                Done::Entries(found, _) => (found.len(), found),
                Done::Marked(spans, found, _, clear) => {
                    marked = !clear;
                    let count = spans.len();
                    self.search_mark(&editor, spans, clear, cx);
                    (count, found)
                }
                Done::Step(_) | Done::Replaced { .. } => (0, Vec::new()),
            };
            total += count;
            tabs += usize::from(count > 0);
            entries.extend(found.into_iter().map(|mut entry| {
                entry.doc = Some(meta.id);
                entry.path = Some(title.clone().into());
                entry
            }));
        }
        let summary = format!("{}{} in {}", if replaced { "Replaced " } else { "" }, plural(total, "match", "matches"), plural(tabs, "tab", "tabs"));
        if !entries.is_empty() || marked {
            let revisions =
                metas.iter().filter_map(|(meta, _)| self.search_editor(meta.id).map(|editor| (meta.id, editor.read(cx).model.revision()))).collect();
            self.search_show(ResultSet::new(Origin::Tabs(revisions), entries, summary.clone()), cx);
        }
        let skipped = if read_only > 0 { format!("; {} read-only skipped", plural(read_only, "tab", "tabs")) } else { String::new() };
        Ok(format!("{summary}{skipped}."))
    }
}
