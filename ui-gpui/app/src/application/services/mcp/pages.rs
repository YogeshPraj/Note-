//! Agent tools that whiteboards and pictures carry out in their pages. A call waits here until its page replies (or a deadline passes),
//! and the agent is told only what the page really said. Nothing waits on the UI thread meanwhile.
use super::{Application, agent};
use crate::application::{Page, recovery::Phase};
use crate::media::{AgentReply, Kind};
use gpui_kit::{Context, Window};
use notepp_core::{
    crypto::iso_now,
    error::Error as CoreError,
    mcp::{access::Level, activity, args::Args, page_tools, server::Job, tools},
    workspace::TabKind,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a page has to answer.
const WAIT: Duration = Duration::from_secs(20);
/// The update pill follows the clock at this many ticks.
const PILL_EVERY: u8 = 5;
/// The clipboard history looks about once a second, as the original did.
const CLIP_EVERY: u8 = 20;

#[derive(Debug)]
pub(super) enum Step {
    /// The page answers a request about tab `tab`; with `save`, the tab is then saved.
    Reply { tab: u64, save: bool },
    /// A new picture tab, which will have the id `tab` that was reserved for it.
    Picture { tab: u64, width: u32, height: u32 },
    /// A file is loading: done when a text tab holds `path`, failed when the open job ends without one.
    Open { path: PathBuf },
    /// A text document is being saved; the save's own end answers, so no deadline cuts it short.
    Save,
    /// A Mermaid diagram is being drawn by the preview page; its callback answers, within the page's own timeouts.
    Diagram,
}

#[derive(Debug)]
pub(super) struct Pending {
    request: u64,
    step: Step,
    pub(super) job: Job,
    pub(super) target: String,
    deadline: Instant,
}

/// The calls waiting for a page.
#[derive(Debug, Default)]
pub(super) struct Pages {
    next: u64,
    waiting: Vec<Pending>,
    beat: u8,
}

pub(super) enum Start {
    Wait(Step),
    Done(Value),
}

/// Answer a call and write it in the activity log.
pub(super) fn finish(job: Job, target: &str, result: Result<Value, CoreError>) {
    let failure = result.as_ref().err().map(ToString::to_string);
    activity::append(&activity::line(&iso_now(), &job.client, &job.tool, target, failure.as_deref()));
    job.finish(result);
}

impl Pages {
    /// Tell every waiting caller why nothing more will happen. Needs no application, so a stop or a drop can run it.
    pub(super) fn drain(&mut self, why: &str) -> usize {
        let waiting = std::mem::take(&mut self.waiting);
        let count = waiting.len();
        for pending in waiting {
            let note = if matches!(pending.step, Step::Save) {
                format!("{why} A save may still finish: check list_tabs (\"modified\") before saving again.")
            } else {
                format!("{why} Check list_tabs before trying again.")
            };
            finish(pending.job, &pending.target, Err(agent(note)));
        }
        count
    }
}

/// A colour like `#fff` or `#ffffff` for a new picture's background; white when left out.
fn rgb_of(text: Option<&str>) -> Result<[u8; 3], CoreError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else { return Ok([255; 3]) };
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "white" => return Ok([255; 3]),
        "black" => return Ok([0; 3]),
        _ => {}
    }
    let bad = || agent("\"background\" must be a colour like #ffffff.");
    let hex = lower.strip_prefix('#').unwrap_or(&lower);
    let digits: Vec<u8> = hex.chars().map(|ch| ch.to_digit(16).and_then(|digit| u8::try_from(digit).ok())).collect::<Option<_>>().ok_or_else(bad)?;
    match digits.as_slice() {
        [red, green, blue] => Ok([*red * 17, *green * 17, *blue * 17]),
        [red_high, red_low, green_high, green_low, blue_high, blue_low] => {
            Ok([*red_high * 16 + *red_low, *green_high * 16 + *green_low, *blue_high * 16 + *blue_low])
        }
        _ => Err(bad()),
    }
}

fn check_media_save(args: Args<'_>, current: Option<&Path>) -> Result<(), CoreError> {
    let Some(current) = current else {
        return Err(agent("This tab has no file yet, and agents cannot choose where a whiteboard or picture goes. Ask the user to save it once."));
    };
    match args.opt_text("path")? {
        Some(path) if Path::new(path) != current => Err(agent("A whiteboard or picture can only be saved where it already is.")),
        _ => Ok(()),
    }
}

fn kind_matches(wanted: TabKind, kind: Kind) -> bool {
    matches!((wanted, kind), (TabKind::Whiteboard, Kind::Whiteboard) | (TabKind::Image, Kind::Image))
}

impl Application {
    /// Take a call for a whiteboard or picture. Gives the job back when it is not one; otherwise it is answered now or when the page replies.
    pub(super) fn mcp_page(&mut self, job: Job, target: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Job> {
        let page = page_tools::kind_of(&job.tool).is_some()
            || matches!(job.tool.as_str(), "new_whiteboard" | "new_picture" | "preview_diagram" | "open_file" | "save_document");
        if !page {
            return Some(job);
        }
        let pages = &mut self.services.mcp.pages;
        pages.next += 1;
        let request = pages.next;
        match self.mcp_page_start(&job, request, window, cx) {
            Err(error) => finish(job, target, Err(error)),
            Ok(Start::Done(value)) => finish(job, target, Ok(value)),
            Ok(Start::Wait(step)) => {
                let pending = Pending { request, step, job, target: target.to_string(), deadline: Instant::now() + WAIT };
                self.services.mcp.pages.waiting.push(pending);
            }
        }
        None
    }

    fn mcp_media_open(&self, id: u64, cx: &Context<Self>) -> bool {
        self.media_pages().iter().any(|media| media.read(cx).id() == id)
    }

    fn mcp_page_start(&mut self, job: &Job, request: u64, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let tool = job.tool.as_str();
        let spec = tools::find(tool).ok_or_else(|| agent(format!("There is no tool \"{tool}\".")))?;
        let allowed = Level::from_key(&self.settings.mcp_level);
        if spec.level > allowed {
            return Err(agent(format!("{tool} needs the level {}. Ask the user to choose it under Settings > AI Agents.", spec.level.label())));
        }
        let args = Args(&job.args);
        match tool {
            "preview_diagram" => self.mcp_diagram(request, args, window, cx),
            "new_whiteboard" => self.mcp_new_board(window, cx),
            "new_picture" => self.mcp_new_picture(args, window, cx),
            "open_file" => self.mcp_open(args, window, cx),
            "save_document" if self.mcp_save_is_text(args) => self.mcp_save_text(request, args, window, cx),
            _ => self.mcp_page_call(request, tool, args, &job.args, window, cx),
        }
    }

    fn mcp_new_board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let before = self.pages.len();
        self.new_whiteboard(window, cx);
        match self.pages.last() {
            Some(Page::Media(media)) if self.pages.len() > before => {
                let media = media.read(cx);
                Ok(Start::Done(json!({ "tab": media.id(), "title": media.title() })))
            }
            _ => Err(agent("The whiteboard could not be opened.")),
        }
    }

    fn mcp_new_picture(&mut self, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let side = |name: &str| -> Result<u32, CoreError> {
            args.number(name)?.and_then(|n| u32::try_from(n).ok()).ok_or_else(|| agent(format!("\"{name}\" must be a whole number of pixels.")))
        };
        let (width, height) = (side("width")?, side("height")?);
        let rgb = rgb_of(args.opt_text("background")?)?;
        let tab = self.new_picture(width, height, rgb, window, cx).map_err(|error| agent(error.to_string()))?;
        Ok(Start::Wait(Step::Picture { tab, width, height }))
    }

    /// Send a page tool (or the save's sync) to the page of the named or the active tab.
    fn mcp_page_call(
        &mut self,
        request: u64,
        tool: &str,
        args: Args<'_>,
        raw: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Start, CoreError> {
        let index = match args.number("tab")? {
            Some(id) => self
                .pages
                .iter()
                .position(|page| matches!(page, Page::Media(media) if media.read(cx).id() == id))
                .ok_or_else(|| agent(format!("There is no whiteboard or picture tab {id}. Call list_tabs.")))?,
            None => self.active,
        };
        let Some(Page::Media(media)) = self.pages.get(index) else {
            return Err(agent("The active tab is not a whiteboard or picture. Name one with \"tab\"."));
        };
        let media = media.clone();
        let saving = tool == "save_document";
        let (id, kind, title, protected, path) = {
            let media = media.read(cx);
            (media.id(), media.kind(), media.title().to_owned(), media.protected(), media.path().map(Path::to_path_buf))
        };
        if let Some(wanted) = page_tools::kind_of(tool).filter(|_| !saving)
            && !kind_matches(wanted, kind)
        {
            let what = if wanted == TabKind::Image { "picture" } else { "whiteboard" };
            return Err(agent(format!("\"{title}\" is not a {what}.")));
        }
        if protected {
            return Err(agent(format!("\"{title}\" is encrypted, and agents cannot use encrypted documents.")));
        }
        if saving {
            check_media_save(args, path.as_deref())?;
        }
        self.select(index, window, cx);
        let op = json!({ "tool": if saving { "sync" } else { tool }, "args": raw });
        media.update(cx, |media, cx| media.agent(&json!(request), &op, cx));
        Ok(Start::Wait(Step::Reply { tab: id, save: saving }))
    }

    /// A page has answered a request (called by the media event handler for every reply).
    pub(in crate::application) fn mcp_media_reply(&mut self, tab: u64, reply: &AgentReply, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = &mut self.services.mcp.pages.waiting;
        let found = waiting.iter().position(|p| matches!(p.step, Step::Reply { tab: t, .. } if t == tab) && reply.id.as_u64() == Some(p.request));
        let Some(pending) = found.map(|at| waiting.remove(at)) else { return };
        let save = matches!(pending.step, Step::Reply { save: true, .. });
        let result = match &reply.error {
            Some(message) => Err(agent(message.clone())),
            None if save => self.mcp_media_save(tab, window, cx),
            None => Ok(reply.result.clone().unwrap_or(Value::Null)),
        };
        finish(pending.job, &pending.target, result);
    }

    fn mcp_media_save(&mut self, tab: u64, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let media =
            self.media_pages().into_iter().find(|media| media.read(cx).id() == tab).ok_or_else(|| agent("The tab was closed before it could be saved."))?;
        let path = media.read(cx).path().map(|path| path.display().to_string());
        self.save_media(&media, window, cx);
        Ok(json!({ "tab": tab, "path": path, "started": true, "note": "The save has started; the tab is clean once it finishes." }))
    }

    /// Fail calls whose page has gone or not answered, finish new pictures, and keep the update pill moving.
    pub(super) fn mcp_pages_tick(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pages = &mut self.services.mcp.pages;
        pages.beat = pages.beat.wrapping_add(1);
        let beat = pages.beat;
        let waiting = std::mem::take(&mut pages.waiting);
        let stopping = self.recovery.phase != Phase::Active || self.closing.is_some();
        let mut keep = Vec::new();
        for pending in waiting {
            let result =
                if stopping { Some(Err(agent("Note++ is closing. Check list_tabs before trying again."))) } else { self.mcp_pending_result(&pending, cx) };
            match result {
                Some(result) => finish(pending.job, &pending.target, result),
                None => keep.push(pending),
            }
        }
        self.services.mcp.pages.waiting = keep;
        if beat.is_multiple_of(PILL_EVERY) {
            self.refresh_update_pill(cx);
        }
        if beat.is_multiple_of(CLIP_EVERY) {
            self.clip_poll(cx);
            self.passwords_idle_tick(window, cx);
        }
    }

    fn mcp_pending_result(&self, pending: &Pending, cx: &Context<Self>) -> Option<Result<Value, CoreError>> {
        let saving = matches!(pending.step, Step::Save);
        let own_clock = saving || matches!(pending.step, Step::Diagram);
        if pending.job.expired() || (Instant::now() >= pending.deadline && !own_clock) {
            return Some(Err(agent(if saving {
                "The save is still running, or has ended, after this reply. Check list_tabs (\"modified\") before saving again."
            } else {
                "The page did not answer in time. Check with list_tabs before trying again."
            })));
        }
        match pending.step {
            Step::Save | Step::Diagram => None,
            Step::Reply { tab, .. } => (!self.mcp_media_open(tab, cx)).then(|| Err(agent("The tab was closed before its page answered."))),
            Step::Picture { tab, width, height } => {
                self.mcp_media_open(tab, cx).then(|| Ok(json!({ "tab": tab, "picture": { "width": width, "height": height } })))
            }
            Step::Open { ref path } => self.mcp_open_result(path),
        }
    }

    /// Take the waiting call with this request number out of the table.
    pub(super) fn mcp_take_pending(&mut self, request: u64) -> Option<Pending> {
        let waiting = &mut self.services.mcp.pages.waiting;
        let at = waiting.iter().position(|pending| pending.request == request)?;
        Some(waiting.remove(at))
    }

    /// Whether the file's text tab exists now, or the open job has ended without one.
    fn mcp_open_result(&self, path: &Path) -> Option<Result<Value, CoreError>> {
        let found = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_deref() == Some(path) => Some(doc.id),
            _ => None,
        });
        if let Some(id) = found {
            let title = self.document_index(id).and_then(|index| self.tab_title(index));
            return Some(Ok(json!({ "tab": id, "title": title, "kind": "text" })));
        }
        (!self.busy()).then(|| Err(agent(format!("{} could not be opened. The user has been told why in the status line.", path.display()))))
    }

    /// The picture's tab could not be made after it was accepted.
    pub(in crate::application) fn mcp_picture_failed(&mut self, tab: u64, error: &str, _cx: &mut Context<Self>) {
        let waiting = &mut self.services.mcp.pages.waiting;
        let found = waiting.iter().position(|p| matches!(p.step, Step::Picture { tab: t, .. } if t == tab));
        if let Some(pending) = found.map(|at| waiting.remove(at)) {
            finish(pending.job, &pending.target, Err(agent(error)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backgrounds_are_colours() {
        assert_eq!(rgb_of(None).ok(), Some([255; 3]));
        assert_eq!(rgb_of(Some("#fff")).ok(), Some([255; 3]));
        assert_eq!(rgb_of(Some("#10ff80")).ok(), Some([16, 255, 128]));
        assert_eq!(rgb_of(Some("Black")).ok(), Some([0; 3]));
        assert!(rgb_of(Some("#12")).is_err());
        assert!(rgb_of(Some("teal")).is_err());
    }

    #[test]
    fn a_picture_or_board_only_saves_where_it_is() {
        let none = json!({});
        let elsewhere = json!({ "path": "other.png" });
        let here = Path::new("a.png");
        assert!(check_media_save(Args(&none), None).is_err());
        assert!(check_media_save(Args(&none), Some(here)).is_ok());
        assert!(check_media_save(Args(&elsewhere), Some(here)).is_err());
    }

    #[test]
    fn kinds_match_their_tabs() {
        assert!(kind_matches(TabKind::Image, Kind::Image));
        assert!(!kind_matches(TabKind::Whiteboard, Kind::Image));
    }
}
