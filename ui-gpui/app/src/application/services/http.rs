//! Send HTTP Request: the request under the cursor of a `.http` document is sent from a worker, and the real response
//! (or the real error) opens in a read-only tab. Vault values leave only after the user agrees to the destination.
use super::Application;
use gpui_kit::{Context, Window};
use notepp_core::{
    bitwarden,
    error::Error as CoreError,
    http::{self, Request, Response},
};
use std::{collections::HashSet, sync::Arc};

/// Where requests go. The real one uses the network; tests substitute a fake.
pub(super) trait Transport: Send + Sync {
    /// # Errors
    /// The request, network, timeout or vault error.
    fn send(&self, request: &Request) -> Result<Response, CoreError>;
}

#[derive(Debug)]
pub(super) struct Network;

impl Transport for Network {
    fn send(&self, request: &Request) -> Result<Response, CoreError> {
        http::send(request, &mut |reference| bitwarden::resolve_reference(reference).ok())
    }
}

pub(crate) struct Http {
    /// The generation of the request in flight; a cancelled or superseded request's late result is dropped.
    running: Option<u64>,
    generation: u64,
    /// Origins the user agreed to send vault values to, for this session only.
    consented: HashSet<String>,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for Http {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Http").field("running", &self.running).finish_non_exhaustive()
    }
}

impl Default for Http {
    fn default() -> Self {
        Self { running: None, generation: 0, consented: HashSet::new(), transport: Arc::new(Network) }
    }
}

impl Http {
    pub(super) fn cancel(&mut self) {
        self.running = None;
    }

    pub(super) fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

/// The readable form of a response. Binary bodies are described, never dumped.
pub(super) fn response_text(request: &Request, response: &Response) -> String {
    let mut out =
        format!("{} {}\n{} {} - {} ms, {} bytes", request.method, request.url, response.status, response.status_text, response.time_ms, response.bytes);
    if response.redirects > 0 {
        out.extend([", ", &response.redirects.to_string(), " redirect(s) followed"]);
    }
    if !response.vault_used.is_empty() {
        out.extend(["\nVault items used: ", &response.vault_used.join(", ")]);
    }
    out.push('\n');
    for (name, value) in &response.headers {
        out.extend(["\n", name, ": ", value]);
    }
    out.push_str("\n\n");
    match (&response.body, response.binary) {
        (_, true) => out.extend(["(binary content, ", &response.content_type, ": not shown)"]),
        (Some(body), false) => out.push_str(body),
        (None, false) => out.push_str("(no body)"),
    }
    if response.truncated {
        out.push_str("\n\n(the body was cut off at the size limit)");
    }
    out
}

pub(super) fn failure_text(request: &Request, error: &CoreError) -> String {
    format!("{} {}\n\nThe request failed: {error}", request.method, request.url)
}

impl Application {
    pub(super) fn http_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.services.http.running.is_some() {
            self.report("A request is already running", cx);
            return;
        }
        let Some(doc) = self.document() else { return };
        let model = &doc.editor.read(cx).model;
        let line = model.position_at(model.cursor()).map_or(0, |position| position.line);
        let Some(request) = http::request_at(&model.text(), line) else {
            self.report("No request found at the cursor", cx);
            return;
        };
        match http::vault_consent(&request) {
            Some(consent) if !self.services.http.consented.contains(&consent.origin) => {
                let origin = consent.origin.clone();
                self.confirm(
                    "Send vault values?",
                    &consent.question,
                    {
                        let request = request.clone();
                        move |app, window, cx| {
                            app.services.http.consented.insert(origin.clone());
                            app.http_run(request.clone(), window, cx);
                        }
                    },
                    window,
                    cx,
                );
            }
            _ => self.http_run(request, window, cx),
        }
    }

    fn http_run(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        if self.services.http.running.is_some() {
            self.report("A request is already running", cx);
            return;
        }
        self.services.http.generation = self.services.http.generation.wrapping_add(1);
        let generation = self.services.http.generation;
        self.services.http.running = Some(generation);
        self.report(format!("Sending {} {} (Cancel stops waiting for it)...", request.method, request.url), cx);
        let transport = self.services.http.transport.clone();
        let sent = request.clone();
        self.spawn_job(
            move || transport.send(&sent),
            move |app, result, window, cx| {
                if app.services.http.running != Some(generation) {
                    return;
                }
                app.services.http.running = None;
                let text = match &result {
                    Ok(response) => response_text(&request, response),
                    Err(error) => failure_text(&request, error),
                };
                app.show_text(&text, window, cx);
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        Request { method: "GET".into(), url: "https://example.test/a".into(), headers: vec![], body: None, name: None }
    }

    fn response(binary: bool) -> Response {
        Response {
            status: 200,
            status_text: "OK".into(),
            headers: vec![("X-A".into(), "1".into())],
            body: Some("hello".into()),
            binary,
            content_type: "image/png".into(),
            bytes: 5,
            truncated: false,
            time_ms: 3,
            redirects: 0,
            vault_used: vec![],
        }
    }

    #[test]
    fn a_response_is_described_honestly() {
        let text = response_text(&request(), &response(false));
        assert!(text.starts_with("GET https://example.test/a\n200 OK") && text.ends_with("hello") && text.contains("X-A: 1"));
        assert!(response_text(&request(), &response(true)).contains("binary content"));
    }

    #[test]
    fn a_failure_is_not_a_response() {
        let text = failure_text(&request(), &CoreError::Timeout(30));
        assert!(text.contains("The request failed"));
    }

    #[test]
    fn a_cancelled_request_is_forgotten() {
        let mut http = Http { running: Some(1), ..Http::default() };
        http.cancel();
        assert_eq!(http.running, None);
    }
}
