//! Agent tools that read: tabs, documents, search, switching, opening and creating.
use super::pages::{Start, Step};
use super::{Application, agent};
use crate::application::{Document, Page};
use crate::media::Kind;
use crate::rust_editor::Editor;
use gpui_kit::{Context, Entity, Window};
use notepp_core::{
    error::Error as CoreError,
    mcp::{access::Reach, args::Args, text},
    search::{self, Opts},
};
use serde_json::{Value, json};
use std::path::Path;

/// The most a single read gives; the agent reads on from `next_line`.
const MAX_READ: usize = 256 * 1024;
/// The largest file an agent can open: reading one blocks the window.
const MAX_OPEN: u64 = 64 * 1024 * 1024;
const MAX_HITS: usize = 200;
const MAX_HIT_LINE: usize = 300;

/// A text tab an agent works on.
pub(super) struct Tab {
    pub(super) index: usize,
    pub(super) id: u64,
    pub(super) title: String,
    pub(super) editor: Entity<Editor>,
}

pub(super) fn usize_of(number: u64) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

fn title_of(doc: &Document) -> String {
    doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| "Untitled".to_string(), |name| name.to_string_lossy().into_owned())
}

/// A path as the tab shows it: without Windows' `\\?\` prefix.
fn shown(path: Option<&Path>) -> Option<String> {
    path.map(|path| notepp_core::library::plain(path.to_path_buf()).display().to_string())
}

impl Application {
    pub(in crate::application::services) fn tab_title(&self, index: usize) -> Option<String> {
        match self.pages.get(index) {
            Some(Page::Document(doc)) => Some(title_of(doc)),
            _ => None,
        }
    }

    /// The title of the tab a call is about, for the log: never the text.
    pub(super) fn mcp_target(&self, args: &Value) -> String {
        let named = args.get("tab").and_then(Value::as_u64).and_then(|id| self.document_index(id));
        let path = args.get("path").and_then(Value::as_str);
        self.tab_title(named.unwrap_or(self.active)).or_else(|| path.map(str::to_string)).unwrap_or_default()
    }

    /// An encrypted tab needs the user's say-so, asked about once and remembered until the agents stop.
    fn mcp_guard(&mut self, id: u64, title: &str) -> Result<(), CoreError> {
        let grants = &mut self.services.mcp.grants;
        if grants.allowed.contains(&id) {
            return Ok(());
        }
        if grants.refused.contains(&id) {
            return Err(agent(format!("The user refused agents the encrypted document \"{title}\". Do not ask again.")));
        }
        grants.asking = Some(id);
        Err(agent(format!("\"{title}\" is encrypted, so Note++ is asking the user whether agents may use it. Try again once they have answered.")))
    }

    /// The text tab named by `tab`, or the active one.
    pub(super) fn mcp_tab(&mut self, args: Args<'_>) -> Result<Tab, CoreError> {
        let index = match args.number("tab")? {
            Some(id) => self.document_index(id).ok_or_else(|| agent(format!("There is no text tab {id}. Call list_tabs.")))?,
            None if self.pages.is_empty() => return Err(agent("No tab is open.")),
            None => self.active,
        };
        let Some(Page::Document(doc)) = self.pages.get(index) else {
            return Err(agent("The active tab is not a text document, and agents can only work on text for now."));
        };
        let tab = Tab { index, id: doc.id, title: title_of(doc), editor: doc.editor.clone() };
        if doc.meta.protected {
            self.mcp_guard(tab.id, &tab.title)?;
        }
        Ok(tab)
    }

    pub(super) fn mcp_list_tabs(&self, cx: &Context<Self>) -> Value {
        let tabs: Vec<Value> = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(index, page)| match page {
                Page::Document(doc) => {
                    let editor = doc.editor.read(cx);
                    let lines = (!doc.meta.protected).then(|| editor.model.lines().len());
                    // As the wx app: the language only for a readable text tab.
                    let language = (!doc.meta.protected).then(|| editor.language_label());
                    Some(json!({
                        "id": doc.id, "title": title_of(doc), "path": shown(doc.path.as_deref()), "kind": "text", "modified": editor.model.is_dirty(),
                        "active": index == self.active, "encrypted": doc.meta.protected, "lines": lines, "language": language,
                    }))
                }
                Page::Media(media) => {
                    let media = media.read(cx);
                    let kind = if media.kind() == Kind::Whiteboard { "whiteboard" } else { "picture" };
                    Some(json!({
                        "id": media.id(), "title": media.title(), "path": shown(media.path()), "kind": kind, "modified": media.dirty(),
                        "active": index == self.active, "encrypted": media.protected(),
                    }))
                }
                Page::Compare(view) => {
                    let view = view.read(cx);
                    Some(json!({
                        "id": view.id(), "title": view.title(), "path": null, "kind": "compare", "modified": false,
                        "active": index == self.active, "encrypted": false,
                    }))
                }
                Page::Preferences(_) => None,
            })
            .collect();
        let folder = self.workspace.as_ref().map(|tree| tree.root().display().to_string());
        json!({ "tabs": tabs, "workspace_folder": folder })
    }

    pub(super) fn mcp_read(&mut self, args: Args<'_>, cx: &Context<Self>) -> Result<Value, CoreError> {
        let tab = self.mcp_tab(args)?;
        let all = tab.editor.read(cx).model.text();
        let start = args.number("start_line")?.map_or(1, usize_of);
        let slice = text::lines(&all, start, args.number("line_count")?.map(usize_of), MAX_READ);
        Ok(json!({
            "tab": tab.id, "title": tab.title, "first_line": slice.first, "last_line": slice.last, "total_lines": slice.total,
            "next_line": slice.next, "line_cut_short": slice.cut, "text": slice.text,
        }))
    }

    pub(super) fn mcp_find(&mut self, args: Args<'_>, cx: &Context<Self>) -> Result<Value, CoreError> {
        let tab = self.mcp_tab(args)?;
        let options = Opts {
            find: args.text("find")?.to_string(),
            match_case: args.flag("match_case")?,
            whole_word: args.flag("whole_word")?,
            regex: args.flag("regex")?,
            ..Opts::default()
        };
        if options.find.is_empty() {
            return Err(agent("\"find\" must not be empty."));
        }
        let all = tab.editor.read(cx).model.text();
        let spans = search::all_matches(&all, &search::compile(&options)?);
        let matches: Vec<Value> = spans
            .iter()
            .take(MAX_HITS)
            .map(|&(start, end)| {
                let line = text::line_of(&all, start);
                let shown = text::lines(&all, line, Some(1), MAX_HIT_LINE).text.trim_end_matches(['\r', '\n']);
                json!({ "line": line, "start": start, "end": end, "text": shown })
            })
            .collect();
        Ok(json!({ "tab": tab.id, "count": spans.len(), "matches": matches, "more": spans.len() > MAX_HITS }))
    }

    pub(super) fn mcp_switch(&mut self, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let id = args.number("tab")?.ok_or_else(|| agent("\"tab\" is required."))?;
        let tab = self.mcp_tab(args)?;
        self.select(tab.index, window, cx);
        Ok(json!({ "tab": id, "title": tab.title }))
    }

    pub(super) fn mcp_open(&mut self, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let asked = Path::new(args.text("path")?);
        let open: Vec<&Path> = self.pages.iter().filter_map(|page| if let Page::Document(doc) = page { doc.path.as_deref() } else { None }).collect();
        let reach = Reach { workspace: self.workspace.as_ref().map(crate::application::workspace::tree::TreeModel::root), open, profile: &self.profile };
        // The tab keeps the plain drive form (see open_paths), so the path is matched in that form too.
        let path = notepp_core::library::plain(reach.check(asked)?);
        let meta = std::fs::metadata(&path).map_err(|error| agent(format!("{} cannot be read: {error}", path.display())))?;
        if !meta.is_file() || meta.len() > MAX_OPEN {
            return Err(agent(format!("{} is not a file, or is larger than 64 MiB.", path.display())));
        }
        let known = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_ref() == Some(&path) => Some((doc.id, title_of(doc))),
            _ => None,
        });
        if let Some((id, title)) = known {
            if let Some(index) = self.document_index(id) {
                self.select(index, window, cx);
            }
            return Ok(Start::Done(json!({ "tab": id, "title": title, "kind": "text" })));
        }
        if self.busy() {
            return Err(agent("Note++ is busy with another file operation. Try again in a moment."));
        }
        self.open_paths(vec![path.clone()], window, cx);
        Ok(Start::Wait(Step::Open { path }))
    }

    pub(super) fn mcp_new(&mut self, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let body = args.opt_text("text")?.unwrap_or_default();
        crate::rust_editor::limits::check_document(body).map_err(|error| agent(error.to_string()))?;
        self.new_document("", None, window, cx);
        let tab = self.mcp_tab(Args(&Value::Null))?;
        if !body.is_empty() {
            self.mcp_write_all(&tab, body, window, cx)?;
        }
        Ok(json!({ "tab": tab.id, "title": tab.title }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::pages::Start;
    use crate::application::Application;
    use gpui_kit::{AppContext as _, TestAppContext, base::Root};
    use notepp_core::mcp::args::Args;
    use serde_json::json;

    /// A tab restored with a `\\?\` path keeps the plain form, which is what agents see and send back.
    #[gpui_kit::test]
    fn a_restored_verbatim_path_is_listed_plain_and_found_again(cx: &mut TestAppContext) {
        let base = std::env::temp_dir().join(format!("notepp-mcp-tabs-{}", std::process::id()));
        let (profile, folder) = (base.join("profile"), base.join("work"));
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("notes.md");
        std::fs::write(&file, "# Notes\n").unwrap();
        let stored = if cfg!(windows) { format!(r"\\?\{}", file.display()) } else { file.display().to_string() };
        cx.update(gpui_kit::init);
        let mut application = None;
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|cx| Application::with_profile(Vec::new(), profile.clone(), window, cx));
            application = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        let app = application.unwrap();
        let open = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                app.update(cx, |app, cx| {
                    app.set_workspace(folder.clone(), cx);
                    app.mcp_open(Args(&json!({ "path": file.display().to_string() })), window, cx).map(|start| matches!(start, Start::Done(_)))
                })
            })
            .unwrap()
        };
        cx.update_window(window.into(), |_, window, cx| app.update(cx, |app, cx| app.new_document("# Notes\n", Some(stored.clone().into()), window, cx)))
            .unwrap();
        assert!(open(cx).unwrap(), "the agent's plain path finds the restored tab, not a second copy");
        let listed = cx.update_window(window.into(), |_, _, cx| app.update(cx, |app, cx| app.mcp_list_tabs(cx))).unwrap();
        let tab = listed["tabs"].as_array().unwrap().iter().find(|tab| tab["title"] == "notes.md").unwrap().clone();
        assert_eq!(tab["path"], file.display().to_string());
        assert_eq!(tab["language"], "Markdown");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
