//! The Quick Notes search and panel: one form that lists entries (the newest ones when browsing), filtered by what is
//! typed, and opens the chosen one on its line.
use super::{Spot, explain, run_query};
use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::brain::{self, Hit, Note, store::Index};
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};
use std::{cell::RefCell, rc::Rc};

const QUERY: usize = 102;
const RESULTS: usize = 103;
const FIND: usize = 104;
const TAGS: usize = 105;
const SHOWN_TAGS: usize = 12;

/// The most used tags as one line, for the panel.
fn tag_line(notes: &[Note]) -> String {
    let tags: Vec<String> = brain::tag_counts(notes).into_iter().take(SHOWN_TAGS).map(|(tag, count)| format!("#{tag} ({count})")).collect();
    if tags.is_empty() { "No tags yet. Write #tags in your notes.".into() } else { tags.join("   ") }
}

fn fill(host: &crate::application::services::dialog::FormHost, found: &[Hit], cx: &mut Context<Application>) {
    let rows = found.iter().map(|hit| vec![hit.day.map_or_else(String::new, |day| day.to_string()), hit.title.clone(), hit.snippet.clone()]).collect();
    let columns = ["When".to_string(), "Note".to_string(), "Text".to_string()];
    host.form.update(cx, |form, cx| form.list_fill(RESULTS, &columns, rows, cx)).ok();
}

impl Application {
    pub(super) fn brain_browse(&mut self, browse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.brain_store();
        let notes = match Index::default().notes(&store, self.brain_read_key().as_ref()) {
            Ok(notes) => Rc::new(notes),
            Err(error) => {
                self.report(explain(&error), cx);
                return;
            }
        };
        let hits: Rc<RefCell<Vec<Hit>>> = Rc::new(RefCell::new(Vec::new()));
        let hint = if browse { tag_line(&notes) } else { "Words, #tags, and today, yesterday, week, month or date:2026-11".into() };
        let spec = Spec {
            title: if browse { "Quick Notes" } else { "Search Quick Notes" },
            size: (620, 380),
            ctls: vec![
                ctl(TAGS, Kind::Label, &hint, 12, 10, 596, 18),
                ctl(QUERY, Kind::Edit, "", 12, 32, 500, 26),
                ctl(FIND, Kind::Button, "Search", 520, 32, 88, 26),
                ctl(RESULTS, Kind::List, "", 12, 68, 596, 250),
            ],
            ok: "Open",
            buttons: None,
            on_change: None,
            on_apply: None,
        };
        let (shown, kept) = (notes.clone(), hits.clone());
        let host = self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Changed(id) if *id == QUERY || *id == FIND => {
                    let text = host.form.read(cx).text(QUERY, cx).unwrap_or_default();
                    let found = run_query(&notes, &text, browse);
                    fill(host, &found, cx);
                    *hits.borrow_mut() = found;
                }
                FormEvent::Applied(_) => {
                    let picked = host.form.read(cx).list_selected_all(RESULTS).ok().and_then(|rows| rows.first().copied());
                    let target = picked.and_then(|row| hits.borrow().get(row).map(|found| (found.path.clone(), found.line)));
                    if let Some((path, line)) = target {
                        host.close(app, window, cx);
                        app.open_at(path, Spot::Line(line), window, cx);
                    }
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
        if let (Some(host), true) = (host, browse) {
            let found = run_query(&shown, "", true);
            fill(&host, &found, cx);
            *kept.borrow_mut() = found;
        }
    }
}
