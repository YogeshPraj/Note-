//! The AI agent server: the localhost MCP server of the core, its approvals, and the tools it runs on the UI thread.
//! Nothing starts until the application calls `mcp_start` (so headless tests never open a port).
use super::{Application, error::ServiceError, error::ServiceResult};
use crate::application::recovery::Phase;
use gpui_kit::{Context, Window};
use notepp_core::{
    crypto::iso_now,
    error::Error as CoreError,
    mcp::{
        access::{self, Level},
        activity,
        args::Args,
        commands,
        page_tools::GUIDE,
        server::{Job, Queue, Server},
        sessions::Sessions,
        tools,
    },
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

mod brain;
mod diagram;
mod edit;
mod pages;
mod save;
mod tabs;

const TICK: Duration = Duration::from_millis(50);
const RETRY: Duration = Duration::from_secs(3);
const ACTIVE: Duration = Duration::from_secs(300);
const PER_TICK: usize = 8;

/// What the user said about encrypted tabs, for as long as the agents run.
#[derive(Debug, Default)]
struct Grants {
    allowed: Vec<u64>,
    refused: Vec<u64>,
    asking: Option<u64>,
    /// The question is on screen.
    waiting: bool,
}

/// The server and what goes with it.
#[derive(Debug, Default)]
pub(super) struct Mcp {
    server: Option<Server>,
    queue: Queue,
    sessions: Sessions,
    problem: Option<String>,
    tried: Option<Instant>,
    ticking: bool,
    grants: Grants,
    pages: pages::Pages,
}

impl Mcp {
    /// Answer every call still waiting, queued or not, before the server or the application goes away.
    pub(super) fn drain(&mut self, why: &str) -> usize {
        while let Some(job) = self.queue.pop() {
            job.finish(Err(agent(format!("{why} Nothing was done."))));
        }
        self.pages.drain(why)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        self.drain("Note++ is closing.");
    }
}

pub(super) fn agent(message: impl Into<String>) -> CoreError {
    CoreError::Agent(message.into())
}

/// What the agent may do at `level`, for the approval question.
fn what_it_may_do(level: Level) -> &'static str {
    match level {
        Level::Read => "It can see your open tabs and read them, but not change them.",
        Level::Edit => "It can read, change and save your open documents, whiteboards and pictures.",
        Level::Full => "It can read, change and save your open documents, whiteboards and pictures, and change the window.",
    }
}

fn approval_text(name: &str, level: Level) -> String {
    format!(
        "An AI agent that calls itself \"{name}\" wants to work in Note++.\n\n{}\n\nOnly say Yes if you just connected this agent yourself.",
        what_it_may_do(level)
    )
}

/// The status line of the AI Agents settings page.
fn status_text(enabled: bool, running: Option<u16>, problem: Option<&str>) -> String {
    match (enabled, running, problem) {
        (_, Some(port), _) => format!(
            "Running at http://127.0.0.1:{port}/mcp. Only programs on this computer that have the token can connect, and you are asked about each new agent."
        ),
        (true, None, problem) => format!("Not running yet: it keeps trying. {}", problem.unwrap_or_default()).trim_end().to_string(),
        (false, ..) => "Off. Agents cannot connect.".to_string(),
    }
}

fn connected_text(names: &[String]) -> Option<String> {
    let first = names.first()?;
    Some(if names.len() > 1 { format!("AI connected: {first} +{}", names.len() - 1) } else { format!("AI connected: {first}") })
}

impl Application {
    /// Start serving agents: call once from the real application start. The server follows the settings from then on.
    pub(crate) fn mcp_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.services.mcp.ticking {
            return;
        }
        self.services.mcp.ticking = true;
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = cx.update(|window, cx| entity.update(cx, |app, cx| app.mcp_tick(window, cx))).and_then(std::convert::identity);
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The settings page's status text.
    pub(crate) fn mcp_status(&self) -> String {
        let mcp = &self.services.mcp;
        status_text(self.settings.mcp_enabled, mcp.server.as_ref().map(Server::port), mcp.problem.as_deref())
    }

    /// The status-bar label while an allowed agent has been heard from lately.
    pub(crate) fn mcp_connected_label(&self) -> Option<String> {
        connected_text(&self.services.mcp.sessions.active(ACTIVE))
    }

    fn mcp_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mcp_sync(cx);
        self.mcp_pages_tick(window, cx);
        if self.services.mcp.server.is_none() {
            return;
        }
        self.mcp_ask_agent(window, cx);
        self.mcp_ask_tab(window, cx);
        for _ in 0..PER_TICK {
            let Some(job) = self.services.mcp.queue.pop() else { break };
            if !job.expired() {
                self.mcp_run(job, window, cx);
            }
        }
    }

    /// Start, restart or stop the server to match the settings, retrying a busy port now and then.
    fn mcp_sync(&mut self, cx: &mut Context<Self>) {
        let mcp = &mut self.services.mcp;
        mcp.sessions.set_trusted(&self.settings.mcp_clients);
        let port = self.settings.mcp_port;
        if !self.settings.mcp_enabled {
            mcp.drain("The agents were turned off.");
            if mcp.server.take().is_some() {
                mcp.grants = Grants::default();
            }
            mcp.problem = None;
            return;
        }
        if mcp.server.as_ref().is_some_and(|server| port == 0 || server.port() == port) {
            return;
        }
        mcp.drain("The server is restarting.");
        mcp.server = None;
        if mcp.tried.is_some_and(|at| at.elapsed() < RETRY) {
            return;
        }
        mcp.tried = Some(Instant::now());
        let started = access::token().and_then(|token| Server::start(port, &token, mcp.queue.clone(), mcp.sessions.clone()));
        let notice = match started {
            Ok(server) => {
                mcp.server = Some(server);
                mcp.problem.take().map(|_| "The MCP server is running now".to_string())
            }
            Err(error) => {
                let first = mcp.problem.is_none();
                mcp.problem = Some(error.to_string());
                first.then(|| format!("The MCP server could not start, and will keep trying. {error}"))
            }
        };
        if let Some(notice) = notice {
            self.report(notice, cx);
        }
    }

    fn mcp_ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.services.mcp.sessions.next_to_ask() else { return };
        let text = approval_text(&name, Level::from_key(&self.settings.mcp_level));
        self.ask("Allow an AI agent?", &text, move |app, yes, _, cx| app.mcp_answer(&name, yes, cx), window, cx);
    }

    fn mcp_answer(&mut self, name: &str, yes: bool, cx: &mut Context<Self>) {
        self.services.mcp.sessions.answer(name, yes);
        if yes && !self.settings.mcp_clients.iter().any(|known| known == name) {
            self.settings.mcp_clients.push(name.to_string());
            self.save_preferences(cx);
        }
        let what = if yes { "approved by the user" } else { "refused by the user" };
        activity::append(&activity::note(&iso_now(), name, what, ""));
    }

    fn mcp_ask_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let grants = &mut self.services.mcp.grants;
        let Some(id) = grants.asking.filter(|_| !grants.waiting) else { return };
        grants.asking = None;
        let Some(title) = self.document_index(id).and_then(|index| self.tab_title(index)) else { return };
        self.services.mcp.grants.waiting = true;
        let text = format!("An AI agent wants to use the encrypted document \"{title}\". Its text would be shown to the agent. Allow it?");
        self.ask(
            "Allow an AI agent into an encrypted document?",
            &text,
            move |app, yes, _, _| {
                let grants = &mut app.services.mcp.grants;
                grants.waiting = false;
                if yes { grants.allowed.push(id) } else { grants.refused.push(id) }
            },
            window,
            cx,
        );
    }

    fn mcp_run(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.mcp_target(&job.args);
        if let Err(error) = self.mcp_ready(&job.tool) {
            pages::finish(job, &target, Err(error));
            return;
        }
        let Some(job) = self.mcp_page(job, &target, window, cx) else { return };
        let result = self.mcp_call(&job.tool, &job.args, window, cx);
        pages::finish(job, &target, result);
    }

    /// Agents only work once the session is restored and while nothing is closing; changes also wait out a running file operation.
    fn mcp_ready(&self, tool: &str) -> Result<(), CoreError> {
        if self.recovery.phase != Phase::Active || self.closing.is_some() {
            return Err(agent("Note++ is still starting or is closing. Try again in a moment."));
        }
        let reads = tools::find(tool).is_some_and(|spec| spec.level == Level::Read);
        if !reads && self.busy() {
            return Err(agent("Note++ is busy with another operation. Try again in a moment."));
        }
        Ok(())
    }

    fn mcp_call(&mut self, tool: &str, args: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, CoreError> {
        let spec = tools::find(tool).ok_or_else(|| agent(format!("There is no tool \"{tool}\".")))?;
        let allowed = Level::from_key(&self.settings.mcp_level);
        if spec.level > allowed {
            return Err(agent(format!("{tool} needs the level {}. Ask the user to choose it under Settings > AI Agents.", spec.level.label())));
        }
        let args = Args(args);
        match tool {
            "list_tabs" => Ok(self.mcp_list_tabs(cx)),
            "read_document" => self.mcp_read(args, cx),
            "find_text" => self.mcp_find(args, cx),
            "switch_tab" => self.mcp_switch(args, window, cx),
            "new_document" => self.mcp_new(args, window, cx),
            "edit_text" | "insert_text" | "write_document" | "replace_all" | "select_lines" => self.mcp_change(tool, args, window, cx),
            "run_command" => self.mcp_command(args, allowed, window, cx),
            "list_commands" => Ok(commands::listing()),
            "whiteboard_guide" => Ok(json!({ "guide": GUIDE })),
            "brain_overview" | "brain_read" | "brain_search" | "brain_add" => self.mcp_brain(tool, args, window, cx),
            _ => Err(agent(format!("\"{tool}\" works on whiteboards, pictures or diagrams, which agents cannot reach in this version of Note++."))),
        }
    }

    /// Stop every agent and turn the server off in the settings.
    pub(super) fn mcp_stop(&mut self, cx: &mut Context<Self>) {
        if !self.settings.mcp_enabled && self.services.mcp.server.is_none() {
            self.report("AI agents are off", cx);
            return;
        }
        self.settings.mcp_enabled = false;
        self.save_preferences(cx);
        let mcp = &mut self.services.mcp;
        mcp.drain("The agents were stopped by the user.");
        (mcp.server, mcp.problem, mcp.grants) = (None, None, Grants::default());
        activity::append(&activity::note(&iso_now(), "the user", "stopped all agents", ""));
        self.report("AI agents stopped. Turn them on again under Settings > AI Agents.", cx);
    }

    /// Show the activity log in a read-only tab.
    pub(super) fn mcp_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let log = activity::read();
        let status = self.mcp_status();
        let text = if log.trim().is_empty() { format!("{status}\n\nNo AI agent has done anything yet") } else { format!("{status}\n\n{log}") };
        self.show_text(&text, window, cx);
    }

    /// Copy the setup an agent needs (with the token) so it stays out of the clipboard history.
    ///
    /// # Errors
    /// The server is not running, or the token cannot be read.
    pub(super) fn mcp_copy_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> ServiceResult<()> {
        let Some(port) = self.services.mcp.server.as_ref().map(Server::port) else {
            return Err(ServiceError::Unavailable("The AI agent server is not running. Turn it on under Settings > AI Agents first."));
        };
        let setup = access::setup_text(port, &access::token()?);
        self.copy_hidden(&setup, "Agent setup copied. It leaves the clipboard in 30 seconds.", window, cx);
        Ok(())
    }

    /// Make a new token: the server restarts with it and agents need the new setup.
    ///
    /// # Errors
    /// The token cannot be made.
    pub(super) fn mcp_new_token(&mut self, cx: &mut Context<Self>) -> ServiceResult<()> {
        access::new_token()?;
        let mcp = &mut self.services.mcp;
        (mcp.server, mcp.tried) = (None, None);
        self.report("New token made. Agents need the new setup.", cx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_says_what_is_running() {
        assert!(status_text(true, Some(47811), None).starts_with("Running at http://127.0.0.1:47811/mcp."));
        assert_eq!(status_text(true, None, Some("Port 1 cannot be used")), "Not running yet: it keeps trying. Port 1 cannot be used");
        assert_eq!(status_text(false, None, None), "Off. Agents cannot connect.");
    }

    #[test]
    fn the_connected_label_names_the_first_agent() {
        assert_eq!(connected_text(&[]), None);
        assert_eq!(connected_text(&["Claude".into()]).as_deref(), Some("AI connected: Claude"));
        assert_eq!(connected_text(&["A".into(), "B".into(), "C".into()]).as_deref(), Some("AI connected: A +2"));
    }

    #[test]
    fn the_approval_names_the_agent_and_the_level() {
        let text = approval_text("Claude", Level::Read);
        assert!(text.contains("\"Claude\"") && text.contains("but not change them"));
        assert!(approval_text("x", Level::Full).contains("change the window"));
    }
}
