//! Runtime-only browser probe. Run on an inactive desktop with scripts/native-gpui-webview.py.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
extern crate gpui_kit as gpui;

#[expect(dead_code, reason = "This native surface probe reuses application modules but exercises only preview hosting.")]
#[path = "../src/platform/distribution.rs"]
pub(crate) mod distribution;
#[expect(dead_code, reason = "This native surface probe reuses application modules but exercises only preview hosting.")]
#[path = "../src/platform/webview.rs"]
pub(crate) mod webview;
mod platform {
    pub(crate) use crate::webview;
}
#[expect(dead_code, reason = "This native surface probe reuses application modules but exercises only preview hosting.")]
#[path = "../src/preview.rs"]
mod preview;
#[path = "webview-probe/steps.rs"]
mod steps;

use gpui_kit::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window, WindowOptions, div};
use notepp_ui_gpui::GpuiWindow;
use preview::{Binding, Preview, PreviewEvent};
use std::{cell::Cell, path::PathBuf, process::ExitCode, rc::Rc, time::Duration};

const TEXT: &str = "# Native browser probe\n\n```mermaid\ngraph TD; A-->B;\n```\n\n```rust\nfn main() {}\n```\n";
const WATCHDOG: Duration = Duration::from_secs(110);

#[derive(Debug)]
struct Probe {
    view: Entity<Preview>,
    subscription: Option<Subscription>,
    output: PathBuf,
    failed: Rc<Cell<bool>>,
    steps: steps::Steps,
    finished: bool,
}

fn poll(kind: &str) -> String {
    let condition = if kind == "markdown" {
        "document.querySelector('#md h1')?.textContent==='Native browser probe' && document.querySelector('#md .mermaid svg') && document.querySelector('#md .hljs-keyword')"
    } else {
        "window.JSONEditor && document.querySelector('#je .jsoneditor') && document.querySelector('#je').textContent.includes('nativeProbe')"
    };
    format!(
        "(()=>{{let remaining=300;const check=()=>{{if({condition})window.noteppPost('probe:{kind}');else if(--remaining>0)setTimeout(check,100);else window.noteppPost('error:Probe DOM timeout');}};check();}})();"
    )
}

impl Probe {
    fn mount(output: PathBuf, failed: Rc<Cell<bool>>, window: &mut Window, cx: &mut gpui_kit::App) -> std::io::Result<Entity<Self>> {
        let profile = output.parent().ok_or_else(|| std::io::Error::other("Probe needs an absolute report destination."))?.join("browser-profile");
        let owner =
            GpuiWindow::new("Native webview probe", &mut notepp_ui_gpui::GpuiContext { window, app: cx }, |_, _| true).map_err(std::io::Error::other)?;
        let view = Preview::mount(&owner, profile, false, window, cx)?;
        let root = output.parent().ok_or_else(|| std::io::Error::other("Probe needs an absolute report destination."))?.to_path_buf();
        let entity = cx.new(|_| Self { view: view.clone(), subscription: None, output, failed, steps: steps::Steps::new(root, TEXT), finished: false });
        entity.update(cx, |probe, cx| {
            probe.subscription = Some(cx.subscribe_in(&view, window, |probe, view, event, _, cx| probe.event(view, event, cx)));
        });
        let content = preview::render_content(Binding { document: 1, revision: 1 }, None, TEXT, false)?;
        view.update(cx, |view, cx| {
            view.set_content(content, cx);
            view.set_active(true, cx);
        });
        Ok(entity)
    }

    fn fail(&mut self, message: &str, cx: &mut Context<Self>) {
        eprintln!("{message} (stage {})", self.steps.stage_name());
        self.failed.set(true);
        self.finished = true;
        cx.quit();
    }

    fn step_result(&mut self, outcome: Result<steps::Outcome, String>, cx: &mut Context<Self>) {
        match outcome {
            Ok(steps::Outcome::Waiting) => {}
            Ok(steps::Outcome::Finished(result)) => self.report(&result, cx),
            Err(message) => self.fail(&message, cx),
        }
    }

    /// Writes the combined result once; the driver validates its exact shape.
    fn report(&mut self, extra: &serde_json::Value, cx: &mut Context<Self>) {
        let mut result = serde_json::json!({ "markdown": true, "mermaid": true, "highlight": true, "json": true });
        if let (Some(base), Some(extra)) = (result.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        self.finished = true;
        let (output, failed) = (self.output.clone(), self.failed.clone());
        let write = cx.background_spawn(async move { std::fs::write(output, result.to_string()) });
        cx.spawn(async move |_, cx| {
            if let Err(error) = write.await {
                eprintln!("{error}");
                failed.set(true);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// One bound for the whole serial run, so a runtime that never answers fails instead of hanging.
    fn watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WATCHDOG).await;
            if let Err(error) = this.update(cx, |probe, cx| {
                if !probe.finished {
                    probe.fail("The native export steps timed out", cx);
                }
            }) {
                eprintln!("{error}");
            }
        })
        .detach();
    }

    fn export_event(&mut self, view: &Entity<Preview>, event: &PreviewEvent, cx: &mut Context<Self>) {
        let outcome = view.update(cx, |view, _| match event {
            PreviewEvent::Export(binding, raw) => self.steps.on_export(view, *binding, raw),
            PreviewEvent::Printed(id, error) => self.steps.on_printed(view, *id, error.clone()),
            PreviewEvent::Diagram(raw) => self.steps.on_diagram(view, raw),
            _ => Ok(steps::Outcome::Waiting),
        });
        self.step_result(outcome, cx);
    }
    fn event(&mut self, view: &Entity<Preview>, event: &PreviewEvent, cx: &mut Context<Self>) {
        let failed = self.failed.clone();
        match event {
            PreviewEvent::Ready(binding) => {
                view.update(cx, |view, _| {
                    if !view.shows(*binding) {
                        failed.set(true);
                    }
                    if let Err(error) = view.eval(&poll("markdown")) {
                        eprintln!("{error}");
                        failed.set(true);
                    }
                });
            }
            PreviewEvent::Message(binding, message) if message == "probe:markdown" && binding.document == 1 => {
                view.update(cx, |view, cx| {
                    let content =
                        preview::Content { binding: Binding { document: 2, revision: 1 }, kind: "json", payload: "{\"nativeProbe\":true}".into(), dark: false };
                    view.set_content(content, cx);
                    if let Err(error) = view.eval(&poll("json")) {
                        eprintln!("{error}");
                        failed.set(true);
                    }
                });
            }
            PreviewEvent::Message(binding, message) if message == "probe:json" && binding.document == 2 => {
                view.update(cx, |view, cx| {
                    match preview::render_content(steps::BINDING, None, TEXT, false) {
                        Ok(content) => view.set_content(content, cx),
                        Err(error) => {
                            eprintln!("{error}");
                            failed.set(true);
                        }
                    }
                    if let Err(error) = view.eval(&poll("markdown")) {
                        eprintln!("{error}");
                        failed.set(true);
                    }
                });
            }
            PreviewEvent::Message(binding, message) if message == "probe:markdown" && *binding == steps::BINDING => {
                let started = view.update(cx, |view, _| steps::Steps::start(view));
                self.step_result(started.map(|()| steps::Outcome::Waiting), cx);
                Self::watch(cx);
            }
            PreviewEvent::Export(..) | PreviewEvent::Printed(..) | PreviewEvent::Diagram(..) => self.export_event(view, event, cx),
            PreviewEvent::Error(error) => {
                eprintln!("{error}");
                failed.set(true);
                cx.quit();
            }
            PreviewEvent::Message(..) => {}
        }
    }
}

#[derive(Debug)]
struct Startup(Option<Entity<Probe>>);

impl Render for Startup {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.iter().cloned())
    }
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        webview::pump();
        div().size_full().child(self.view.clone())
    }
}

fn main() -> ExitCode {
    let Some(output) = std::env::args_os().nth(1).map(PathBuf::from) else { return ExitCode::FAILURE };
    let failed = Rc::new(Cell::new(false));
    let result = failed.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let failure = failed.clone();
        let opening = gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
            let startup = cx.new(|_| Startup(None));
            match Probe::mount(output, failed.clone(), window, cx) {
                Ok(probe) => startup.update(cx, |startup, _| startup.0 = Some(probe)),
                Err(failure) => {
                    eprintln!("{failure}");
                    failed.set(true);
                    cx.quit();
                }
            }
            startup
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("{error}");
                failure.set(true);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    if result.get() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
