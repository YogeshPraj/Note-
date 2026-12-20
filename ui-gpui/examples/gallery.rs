extern crate gpui_kit as gpui;

use gpui::{
    AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, WeakEntity, Window, WindowOptions, component::ActiveTheme, div,
};
use notepp_ui_gpui::{
    ControlView, GpuiButton, GpuiContext, GpuiInput, GpuiList, GpuiToggle, GpuiWindow,
    contract::{
        control::{Action, Control, Input, InputEvent, List, ListEvent, TextValue, Toggle},
        error::{Result, UiError},
        theme::Theme,
    },
    theme,
};
use std::rc::Rc;

#[path = "gallery_support/mod.rs"]
mod showcase;

#[derive(Debug)]
struct GalleryHost(AnyView);

impl Render for GalleryHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

#[derive(Debug, Clone)]
struct Ports {
    apply: GpuiButton,
    query: GpuiInput,
    toggle: GpuiToggle,
    notes: GpuiList,
}

#[derive(Debug)]
struct Gallery {
    controls: Vec<Entity<ControlView>>,
    list: Entity<ControlView>,
    ports: Ports,
    status: String,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut context = GpuiContext { window, app: cx };
        let (query, query_port) = GpuiInput::new("query", &mut context);
        let (toggle, toggle_port) = GpuiToggle::new("include", "Include folders", &mut context);
        let (apply, apply_port) = GpuiButton::new("apply", "Apply query", &mut context);
        let (list, list_port) = GpuiList::new("notes", &mut context);
        Self {
            controls: vec![query, toggle, apply],
            list,
            ports: Ports { apply: apply_port, query: query_port, toggle: toggle_port, notes: list_port },
            status: "Shared ports backed by GPUI Kit. Select a row; Enter or double-click activates it.".into(),
        }
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = Theme::default().spacing;
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(theme::length(spacing.xl))
            .gap(theme::length(spacing.md))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child("Note++ GPUI Kit adapter")
            .children(self.controls.iter().cloned())
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .child(self.status.clone())
    }
}

fn status(view: &WeakEntity<Gallery>, context: &mut GpuiContext<'_>, message: String) -> Result<()> {
    view.update(context.app, |view, cx| {
        view.status = message;
        cx.notify();
    })
    .map_err(|_| UiError::Detached)
}

fn connect(view: &Entity<Gallery>, window: &mut Window, app: &mut App) -> Result<GpuiWindow> {
    let ports = view.read(app).ports.clone();
    let mut context = GpuiContext { window, app };
    let owner = GpuiWindow::new("Note++ GPUI adapter", &mut context, |_, _| true)?;
    let failure = Rc::new(|error| eprintln!("GPUI adapter event failed: {error}"));
    ports.query.set_accessible_name(&mut context, "Library query")?;
    ports.notes.set_accessible_name(&mut context, "Library notes")?;
    ports.notes.set_rows(&mut context, Rc::new(vec!["Release notes".into(), "Project ideas".into(), "Reading list".into()]))?;
    let target = view.downgrade();
    let query = ports.query.clone();
    let toggle = ports.toggle.clone();
    let callback = owner.callback(
        &context,
        move |(), context| {
            let query = query.read_text(context)?;
            let folders = toggle.checked(context)?;
            status(&target, context, format!("Query: {query}; include folders: {folders}"))
        },
        failure.clone(),
    )?;
    ports.apply.on_activate(&mut context, callback)?;
    let target = view.downgrade();
    let callback = owner.callback(
        &context,
        move |event, context| {
            if let InputEvent::Submitted(value) = event {
                status(&target, context, format!("Submitted: {value}"))?;
            }
            Ok(())
        },
        failure.clone(),
    )?;
    ports.query.on_input(&mut context, callback)?;
    let target = view.downgrade();
    let callback = owner.callback(&context, move |event: Result<ListEvent>, context| status(&target, context, format!("List event: {:?}", event?)), failure)?;
    ports.notes.on_list_event(&mut context, callback)?;
    Ok(owner)
}

fn main() {
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        gpui_kit::init(cx);
        if let Err(error) = theme::apply(&Theme::light(), cx) {
            eprintln!("Cannot initialize the adapter theme: {error}");
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let opening = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            let view = cx.new(|cx| Gallery::new(window, cx));
            let content = match connect(&view, window, cx).and_then(|owner| showcase::Showcase::mount(view.clone(), owner, window, cx)) {
                Ok(catalog) => catalog.into(),
                Err(error) => {
                    eprintln!("Cannot initialize the adapter gallery: {error}");
                    view.update(cx, |view, cx| {
                        view.status = format!("Adapter setup failed: {error}");
                        cx.notify();
                    });
                    view.into()
                }
            };
            cx.new(|_| GalleryHost(content))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("Cannot open the adapter gallery: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
