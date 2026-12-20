//! The content of a floating window: its own `ChromeView` (no menus, tools, tabs or status bar, a Dock Back header) around the page's
//! shared editor or media entity, and the window's own native owner. The owner and the chrome are what dialogs, popups and focus
//! cycling use while a float window is the active one.
use super::float::request_close;
use crate::{application::Application, media::Media, rust_editor::Editor};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, Styled as _,
    Subscription, WeakEntity, Window, component::ActiveTheme as _, div,
};
use notepp_ui_gpui::{
    GpuiContext, GpuiWindow,
    chrome::{ChromeEvent, ChromeLabels, ChromeView, Header, Visibility},
    contract::chrome::HeaderEvent,
};
use std::{io, path::PathBuf};

/// What a float window shows.
pub(super) enum Content {
    Editor(Entity<Editor>),
    Media(Entity<Media>),
}

/// Everything the window needs from the application to build itself.
pub(super) struct Spec {
    pub(super) content: Content,
    pub(super) title: String,
    pub(super) profile: PathBuf,
    pub(super) main: AnyWindowHandle,
    pub(super) app: WeakEntity<Application>,
    pub(super) id: u64,
    pub(super) header: Header,
}

/// The chrome and native owner of one float window, kept by the workbench while the window exists.
#[derive(Clone)]
pub(in crate::application) struct FloatChrome {
    pub(in crate::application) chrome: Entity<ChromeView>,
    pub(in crate::application) owner: GpuiWindow,
    /// The media page this window hosts, so its native host can be released before the window is destroyed.
    pub(in crate::application) media: Option<Entity<Media>>,
}

impl std::fmt::Debug for FloatChrome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloatChrome").finish_non_exhaustive()
    }
}

pub(super) struct FloatHost {
    pub(super) shown: Result<FloatChrome, String>,
    app: WeakEntity<Application>,
    doc: u64,
    _events: Subscription,
}

impl Spec {
    /// Create the window's owner, hide the bars, set the header and put the page in. A media page takes its native host over from
    /// its previous window here (and errors, leaving that host untouched, if it has not confirmed its latest scene).
    fn mount(self, chrome: &Entity<ChromeView>, float: &mut Window, cx: &mut Context<FloatHost>) -> io::Result<GpuiWindow> {
        let Self { content, title, profile, main, app, id, header } = self;
        let owner = GpuiWindow::new(&title, &mut GpuiContext { window: &mut *float, app: &mut *cx }, move |_, cx| {
            request_close(main, app.clone(), id, cx);
            false
        })
        .map_err(io::Error::other)?;
        let bars = Visibility { menus: false, tools: false, tabs: false, status: false };
        chrome.update(cx, |chrome, cx| {
            chrome.set_visibility(bars, float, cx);
            chrome.set_header(Some(header), cx);
        });
        match content {
            Content::Editor(editor) => chrome.update(cx, |chrome, cx| chrome.set_content(editor, cx)),
            Content::Media(media) => {
                std::fs::create_dir_all(&profile)?;
                Media::host_view(&media, &owner, profile, float, cx)?;
                chrome.update(cx, |chrome, cx| chrome.set_content(media, cx));
            }
        }
        Ok(owner)
    }
}

impl FloatHost {
    pub(super) fn build(spec: Spec, float: &mut Window, cx: &mut Context<Self>) -> Self {
        let (app, doc, main) = (spec.app.clone(), spec.id, spec.main);
        let media = match &spec.content {
            Content::Media(media) => Some(media.clone()),
            Content::Editor(_) => None,
        };
        let chrome = cx.new(|cx| ChromeView::new(ChromeLabels::default(), cx));
        let routed = app.clone();
        let events = cx.subscribe_in(&chrome, float, move |_, _, event, window, cx| route(&routed, main, doc, event, window, cx));
        let shown = spec
            .mount(&chrome, float, cx)
            .map(|owner| FloatChrome { chrome, owner, media })
            .map_err(|error| format!("Cannot show the page in this window: {error}"));
        Self { shown, app, doc, _events: events }
    }
}

/// Chrome events of a float window run on the application with this window as the current one.
fn route(app: &WeakEntity<Application>, main: AnyWindowHandle, id: u64, event: &ChromeEvent, window: &mut Window, cx: &mut Context<FloatHost>) {
    let result = match event {
        ChromeEvent::Header(HeaderEvent::Close) => {
            super::float::request_dock_back(main, app.clone(), id, cx);
            return;
        }
        ChromeEvent::Header(HeaderEvent::Focus) => app.update(cx, |app, cx| app.float_pressed(id, cx)),
        other => app.update(cx, |app, cx| app.chrome_event(other, window, cx)),
    };
    if let Err(error) = result {
        eprintln!("Cannot deliver a floating window event: {error}");
    }
}

impl Render for FloatHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (app, doc) = (self.app.clone(), self.doc);
        let body = match &self.shown {
            Ok(shown) => div().size_full().child(shown.chrome.clone()),
            Err(failure) => div().size_full().p_4().text_color(cx.theme().danger).child(failure.clone()),
        };
        div().size_full().bg(cx.theme().background).child(body).on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if let Err(error) = app.update(cx, |app, cx| app.float_pressed(doc, cx)) {
                eprintln!("Cannot activate the floating page: {error}");
            }
        })
    }
}

impl Application {
    /// The chrome of the float window `window`, when it is one.
    pub(in crate::application) fn floating_chrome(&self, window: &Window, cx: &gpui_kit::App) -> Option<Entity<ChromeView>> {
        self.bench(cx).and_then(|bench| bench.read(cx).float_host(window.window_handle())).map(|shown| shown.chrome)
    }

    /// The native owner of the float window `window`, when it is one.
    pub(in crate::application) fn floating_owner(&self, window: &Window, cx: &gpui_kit::App) -> Option<GpuiWindow> {
        self.bench(cx).and_then(|bench| bench.read(cx).float_host(window.window_handle())).map(|shown| shown.owner)
    }
}
