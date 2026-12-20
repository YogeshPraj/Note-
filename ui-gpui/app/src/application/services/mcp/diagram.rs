//! The agent tool `preview_diagram`: a Mermaid diagram drawn by the Markdown preview page, handed back as a PNG.
//! Nothing in Note++ changes; the picture is the page's own, and a failure carries the page's own words.
use super::pages::{Start, finish};
use super::{Application, agent};
use crate::application::Page;
use crate::application::preview::diagram::{DiagramError, DiagramRequest};
use crate::preview::Binding;
use gpui_kit::{Context, Window};
use notepp_core::{error::Error as CoreError, mcp::args::Args, mcp::text, textools::base64_encode};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

fn failure(error: &DiagramError) -> CoreError {
    agent(error.to_string())
}

/// The reply for a drawn picture or the reason there is none.
fn outcome(result: Result<Vec<u8>, DiagramError>) -> Result<Value, CoreError> {
    match result {
        Ok(png) => Ok(json!({ "image_png": base64_encode(&png) })),
        Err(error) => Err(failure(&error)),
    }
}

impl Application {
    /// Start drawing. The call waits as `Step::Diagram` unless the draw was refused on the spot.
    pub(super) fn mcp_diagram(&mut self, request: u64, args: Args<'_>, window: &mut Window, cx: &mut Context<Self>) -> Result<Start, CoreError> {
        let draw = match args.opt_text("text")? {
            Some(source) => DiagramRequest { source: source.to_string(), bound: None, protected: false },
            None => self.mcp_diagram_tab(args, cx)?,
        };
        // A refusal can come back before this function does, when no pending call exists yet to answer.
        let early: Rc<RefCell<Option<Result<Value, CoreError>>>> = Rc::default();
        let slot = Rc::clone(&early);
        self.preview_diagram(
            draw,
            window,
            cx,
            Box::new(move |app, result, _| {
                let result = outcome(result);
                match app.mcp_take_pending(request) {
                    Some(pending) => finish(pending.job, &pending.target, result),
                    None => *slot.borrow_mut() = Some(result),
                }
            }),
        );
        let early = early.borrow_mut().take();
        match early {
            Some(result) => result.map(Start::Done),
            None => Ok(Start::Wait(super::pages::Step::Diagram)),
        }
    }

    fn mcp_diagram_tab(&mut self, args: Args<'_>, cx: &Context<Self>) -> Result<DiagramRequest, CoreError> {
        let tab = self.mcp_tab(args)?;
        let protected = matches!(self.pages.get(tab.index), Some(Page::Document(doc)) if doc.meta.protected);
        let all = tab.editor.read(cx).model.text();
        let source = text::mermaid_source(&all).ok_or_else(|| agent("That tab has no Mermaid diagram."))?;
        let revision = self.agent_revision(tab.id, cx).ok_or_else(|| agent("The tab is gone."))?;
        Ok(DiagramRequest { source, bound: Some(Binding { document: tab.id, revision }), protected })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_an_image_reply_and_a_failure_keeps_the_pages_words() {
        let reply = outcome(Ok(vec![137, 80, 78, 71])).ok();
        assert_eq!(reply.and_then(|value| value["image_png"].as_str().map(str::to_string)).as_deref(), Some("iVBORw=="));
        let error = outcome(Err(DiagramError::Mermaid("Mermaid says: bad".into()))).err().map(|error| error.to_string());
        assert!(error.is_some_and(|text| text.contains("Mermaid says: bad")));
    }
}
