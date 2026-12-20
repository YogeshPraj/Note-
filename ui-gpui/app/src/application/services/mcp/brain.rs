//! Agent tools for Quick Notes, behind the user's `brain_agents` setting. Notes are read with the unlocked key only.
use super::{Application, agent, tabs::usize_of};
use crate::application::Page;
use crate::application::services::dialog::{Target, now};
use gpui_kit::{Context, Window};
use notepp_core::{
    brain::{
        self, Date,
        store::{Index, Store},
    },
    error::Error as CoreError,
    mcp::{args::Args, text},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};

const MAX_READ: usize = 60_000;

/// Whether the setting lets agents use Quick Notes, for reading or for adding.
fn gate(setting: &str, add: bool) -> Result<(), CoreError> {
    match (setting, add) {
        ("add", _) | ("read", false) => Ok(()),
        ("read", true) => Err(agent("The user lets agents search and read Quick Notes but not add to it (Settings, Quick Notes).")),
        _ => Err(agent("The user has not allowed agents into Quick Notes (Settings, Quick Notes).")),
    }
}

impl Application {
    pub(super) fn mcp_brain(&mut self, tool: &str, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        gate(&self.settings.brain_agents, tool == "brain_add")?;
        let store = Store::new(brain::root(&self.profile));
        match tool {
            "brain_read" => self.mcp_brain_read(&store, args),
            "brain_add" => self.mcp_brain_add(&store, args, window, cx),
            _ => {
                let notes = Index::default().notes(&store, self.brain_read_key().as_ref())?;
                if tool == "brain_overview" { Ok(overview(&notes)) } else { search(&notes, args) }
            }
        }
    }

    fn mcp_brain_read(&self, store: &Store, args: Args<'_>) -> Result<Value, CoreError> {
        let want = PathBuf::from(args.text("note")?);
        let listed = store
            .list()
            .into_iter()
            .find(|listed| listed.path == want)
            .ok_or_else(|| agent("That is not a note of Quick Notes. Use a path from brain_search or brain_overview."))?;
        let all = store.read(&listed.path, self.brain_read_key().as_ref())?;
        let start = args.number("start_line")?.map_or(1, usize_of);
        let part = text::lines(&all, start, args.number("line_count")?.map(usize_of), MAX_READ);
        Ok(json!({
            "note": listed.name, "first_line": part.first, "last_line": part.last, "total_lines": part.total, "next_line": part.next, "text": part.text,
        }))
    }

    fn mcp_brain_add(&mut self, store: &Store, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let body = args.text("text")?.trim();
        if body.is_empty() {
            return Err(agent("\"text\" is empty."));
        }
        let key = self.brain_write_key()?;
        let (when, note) = (now(), brain::note_path(&store.root));
        let open = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_ref() == Some(&note) => Some((doc.id, doc.editor.clone())),
            _ => None,
        });
        let Some((id, editor)) = open else {
            let (path, line) = store.add(&when, body, None, key.as_ref())?;
            return Ok(json!({ "note": path.display().to_string(), "line": line }));
        };
        // The note is open: the entry goes in through the tab, as one undo step that keeps what the user has typed.
        let (old, revision) = editor.read_with(cx, |editor, _| (editor.model.text(), editor.model.revision()));
        let new = brain::with_entry(&old, &when, body, None);
        let (start, tail) = brain::tail_edit(&old, &new);
        let target = Target { id, revision: Some(revision), range: Some(start..old.len()) };
        self.replace_in(target, tail, window, cx).map_err(|error| agent(error.to_string()))?;
        let line = brain::entries(&new).last().map_or(1, |entry| entry.line);
        Ok(json!({ "note": note.display().to_string(), "line": line }))
    }
}

fn overview(notes: &[brain::Note]) -> Value {
    let mut per_day: BTreeMap<Date, usize> = BTreeMap::new();
    for day in notes.iter().flat_map(|note| brain::entries(&note.text)).filter_map(|entry| entry.day) {
        *per_day.entry(day).or_insert(0) += 1;
    }
    let recent: Vec<Value> = per_day.iter().rev().take(14).map(|(day, n)| json!({ "day": day.to_string(), "entries": n })).collect();
    let files: Vec<Value> = notes.iter().map(|note| json!({ "name": note.name, "note": note.path.display().to_string() })).collect();
    let tags: Vec<Value> = brain::tag_counts(notes).into_iter().take(50).map(|(tag, n)| json!({ "tag": tag, "entries": n })).collect();
    json!({ "days": per_day.len(), "recent_days": recent, "notes": files, "tags": tags })
}

fn search(notes: &[brain::Note], args: Args<'_>) -> Result<Value, CoreError> {
    let query = brain::parse_query(args.text("query")?, Date::of(&now()));
    if query.is_empty() {
        return Err(agent("Give some words, a #tag or a day to search for."));
    }
    let limit = usize_of(args.number("limit")?.unwrap_or(20)).clamp(1, 50);
    let rows: Vec<Value> = brain::search(notes, &query, limit)
        .iter()
        .map(|hit| json!({ "note": hit.path.display().to_string(), "line": hit.line, "title": hit.title, "snippet": hit.snippet, "tags": hit.tags }))
        .collect();
    Ok(json!({ "count": rows.len(), "results": rows }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_decides_what_agents_may_do_with_quick_notes() {
        assert!(gate("add", true).is_ok() && gate("read", false).is_ok() && gate("add", false).is_ok());
        assert!(gate("read", true).unwrap_err().to_string().contains("not add"));
        assert!(gate("off", false).unwrap_err().to_string().contains("has not allowed"));
        assert!(gate("", true).is_err());
    }

    #[test]
    fn a_search_needs_something_to_look_for() {
        let value = json!({ "query": "  " });
        assert!(search(&[], Args(&value)).unwrap_err().to_string().contains("Give some words"));
    }
}
