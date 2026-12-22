//! The result list, as Notepad++'s Search Results window: the latest search grouped by file (each group folds), the
//! earlier searches folded underneath, and a right-click menu to copy, open, filter, fold and clear the results.
use super::{Action, Past, SearchView};
use crate::application::results::{Entry, ResultSet};
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, WeakEntity,
    component::{
        Icon, IconName,
        list::ListItem,
        menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
        scroll::ScrollableElement as _,
    },
    div,
};

/// The file groups of a result list in order: the shown name and the entries in it. Results from one document have no
/// path and form a single unnamed group.
fn groups(set: &ResultSet) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (index, entry) in set.entries.iter().enumerate() {
        let name = entry.path.as_ref().map_or_else(String::new, |path| path.display().to_string());
        match groups.last_mut() {
            Some((last, members)) if *last == name => members.push(index),
            _ => groups.push((name, vec![index])),
        }
    }
    groups
}

/// Whether entry `index` is the first hit on its line: as in Notepad++, a line with several hits is listed once.
fn first_on_line(set: &ResultSet, index: usize) -> bool {
    let same = |a: &Entry, b: &Entry| a.line == b.line && a.path == b.path && a.doc == b.doc;
    index.checked_sub(1).and_then(|before| set.entries.get(before)).zip(set.entries.get(index)).is_none_or(|(before, entry)| !same(before, entry))
}

fn line(entry: &Entry) -> String {
    format!("Line {}: {}", entry.line, entry.preview)
}

fn heading(query: &str, set: &ResultSet) -> String {
    format!("Search \"{query}\" ({})", set.summary)
}

fn chevron(open: bool) -> Icon {
    Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight })
}

impl SearchView {
    /// An earlier search becomes the current list again; the current one goes back among the earlier ones.
    fn promote(&mut self, index: usize) {
        if index >= self.past.len() {
            return;
        }
        let past = self.past.remove(index);
        if let Some(old) = self.results.take() {
            self.past.insert(0, Past { set: old, query: std::mem::take(&mut self.query), open: false });
        }
        self.results = Some(past.set);
        self.query = past.query;
        self.folded.clear();
    }

    /// "Find in These Results": the current entries whose line matches the Find box become a new list.
    fn find_in_results(&mut self, cx: &mut Context<Self>) {
        let Some(set) = &self.results else { return };
        let opts = self.opts(cx);
        let regex = match notepp_core::search::compile(&opts) {
            Ok(regex) => regex,
            Err(error) => return self.say(error.to_string(), cx),
        };
        let entries: Vec<Entry> = set.entries.iter().filter(|entry| regex.is_match(&entry.preview).unwrap_or(false)).cloned().collect();
        let summary = format!("{} of {} results", entries.len(), set.entries.len());
        let filtered = ResultSet::new(set.origin.clone(), entries, summary);
        let query = format!("{} in \"{}\"", opts.find, self.query);
        self.set_results(filtered, query, cx);
    }

    fn copy_results(&self, paths: bool, cx: &mut Context<Self>) {
        let Some(set) = &self.results else { return };
        let text = if paths {
            groups(set).into_iter().map(|(name, _)| name).filter(|name| !name.is_empty()).collect::<Vec<_>>().join("\n")
        } else {
            set.entries.iter().enumerate().filter(|(index, _)| first_on_line(set, *index)).map(|(_, entry)| entry.label()).collect::<Vec<_>>().join("\n")
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn menu(view: &WeakEntity<Self>, purge: bool, menu: PopupMenu) -> PopupMenu {
        let item = |label: &'static str, run: fn(&mut Self, &mut Context<Self>)| {
            let view = view.clone();
            PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let _ = view.update(cx, |view, cx| {
                    run(view, cx);
                    cx.notify();
                });
            })
        };
        menu.item(item("Copy", |view, cx| view.copy_results(false, cx)))
            .item(item("Copy Pathnames", |view, cx| view.copy_results(true, cx)))
            .item(item("Find in These Results", Self::find_in_results))
            .item(item("Open All", |view, cx| view.act(Action::OpenAll, cx)))
            .separator()
            .item(item("Collapse All", |view, _| {
                view.folded = view.results.as_ref().map(|set| groups(set).into_iter().map(|(name, _)| name).collect()).unwrap_or_default();
                view.past.iter_mut().for_each(|past| past.open = false);
            }))
            .item(item("Expand All", |view, _| view.folded.clear()))
            .item(item("Clear All", |view, _| {
                view.results = None;
                view.past.clear();
                view.query.clear();
            }))
            .separator()
            .item(item("Purge for Every Search", |view, _| view.purge_results = !view.purge_results).checked(purge))
    }

    fn current_rows(&self, set: &ResultSet, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let mut rows = Vec::new();
        for (number, (name, members)) in groups(set).into_iter().enumerate() {
            let open = !self.folded.contains(&name);
            let named = !name.is_empty();
            if named {
                let label = format!("{name} ({} hits)", members.len());
                let key = name.clone();
                rows.push(
                    ListItem::new(("search-group", number))
                        .text_sm()
                        .accessibility_label(label.clone())
                        .child(div().flex().gap_1().items_center().min_w_0().child(chevron(open)).child(div().truncate().child(label)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if !view.folded.remove(&key) {
                                view.folded.insert(key.clone());
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            if !open {
                continue;
            }
            for index in members.into_iter().filter(|index| first_on_line(set, *index)) {
                let Some(entry) = set.entries.get(index) else { continue };
                let label = if named { line(entry) } else { entry.label() };
                let indent = if named { gpui_kit::px(24.) } else { gpui_kit::px(0.) };
                rows.push(
                    ListItem::new(("search-result", index))
                        .text_sm()
                        .selected(set.cursor == Some(index))
                        .accessibility_label(label.clone())
                        .child(div().pl(indent).flex_1().min_w_0().truncate().child(label))
                        .on_click(cx.listener(move |view, _, _, cx| view.act(Action::Open(index), cx)))
                        .into_any_element(),
                );
            }
        }
        rows
    }

    fn past_rows(&self, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let mut rows = Vec::new();
        let mut flat: usize = 0;
        for (number, past) in self.past.iter().enumerate() {
            let label = heading(&past.query, &past.set);
            rows.push(
                ListItem::new(("search-past", number))
                    .text_sm()
                    .accessibility_label(label.clone())
                    .child(div().flex().gap_1().items_center().min_w_0().child(chevron(past.open)).child(div().truncate().child(label)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(past) = view.past.get_mut(number) {
                            past.open = !past.open;
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            for (index, entry) in past.set.entries.iter().enumerate().filter(|_| past.open) {
                rows.push(
                    ListItem::new(("search-past-result", flat))
                        .text_sm()
                        .child(div().pl(gpui_kit::px(24.)).flex_1().min_w_0().truncate().child(entry.label()))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.promote(number);
                            view.act(Action::Open(index), cx);
                        }))
                        .into_any_element(),
                );
                flat += 1;
            }
        }
        rows
    }

    pub(super) fn result_list(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.results.is_none() && self.past.is_empty() {
            return None;
        }
        let mut rows = Vec::new();
        let mut title = String::new();
        if let Some(set) = &self.results {
            title = heading(&self.query, set);
            rows = self.current_rows(set, cx);
        }
        rows.extend(self.past_rows(cx));
        let (view, purge) = (cx.entity().downgrade(), self.purge_results);
        Some(
            div().flex().flex_col().flex_shrink_0().gap_1().child(div().id("search-results-title").child(title)).child(
                div()
                    .id("search-results")
                    .max_h(gpui_kit::px(220.0))
                    .child(div().id("search-results-rows").children(rows).context_menu(move |menu, _, _| Self::menu(&view, purge, menu)))
                    .overflow_y_scrollbar(),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::results::Origin;
    use notepp_core::search::Hit;

    fn entry(path: Option<&str>, line: usize) -> Entry {
        Entry::new(Hit { path: path.map(Into::into), line, start: 0, end: 1, text: "x".into() }, "x", None)
    }

    #[test]
    fn results_group_by_file_in_order() {
        let set = ResultSet::new(Origin::Files { root: "r".into() }, vec![entry(Some("a"), 1), entry(Some("a"), 2), entry(Some("b"), 1)], String::new());
        let found: Vec<(String, Vec<usize>)> = groups(&set);
        assert_eq!(found, vec![("a".to_owned(), vec![0, 1]), ("b".to_owned(), vec![2])]);
        let single = ResultSet::new(Origin::Document { id: 1, revision: 1 }, vec![entry(None, 1), entry(None, 4)], String::new());
        assert_eq!(groups(&single), vec![(String::new(), vec![0, 1])]);
        let twice = ResultSet::new(Origin::Document { id: 1, revision: 1 }, vec![entry(None, 3), entry(None, 3), entry(None, 5)], String::new());
        assert_eq!((0..3).map(|index| first_on_line(&twice, index)).collect::<Vec<_>>(), [true, false, true], "a line with two hits is listed once");
    }
}
