//! Owned native child webviews; platform callbacks never borrow GPUI entities.
#[path = "webview/assets.rs"]
pub(crate) mod assets;

use assets::Surface;
use gpui_kit::{BackgroundExecutor, Bounds, Pixels, Window};
use raw_window_handle::RawWindowHandle;
use std::{
    io,
    path::Path,
    rc::Rc,
    sync::{Arc, atomic::AtomicUsize},
};
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Loaded,
    Message(String),
    Error(String),
}

pub(crate) struct Native {
    view: WebView,
    _context: WebContext,
}

impl std::fmt::Debug for Native {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWebView").finish_non_exhaustive()
    }
}

impl Native {
    pub(crate) fn new(window: &Window, profile: &Path, executor: BackgroundExecutor, remote_images: bool, receive: Rc<dyn Fn(Event)>) -> io::Result<Self> {
        Self::open(Surface::Preview, window, profile, executor, remote_images, receive)
    }

    /// The underlying wry view, for platform extensions such as native printing.
    pub(crate) fn view(&self) -> &WebView {
        &self.view
    }

    pub(crate) fn open(
        surface: Surface,
        window: &Window,
        profile: &Path,
        executor: BackgroundExecutor,
        remote_images: bool,
        receive: Rc<dyn Fn(Event)>,
    ) -> io::Result<Self> {
        let handle = raw_window_handle::HasWindowHandle::window_handle(window).map_err(io::Error::other)?;
        if !matches!(handle.as_raw(), RawWindowHandle::Win32(_) | RawWindowHandle::AppKit(_) | RawWindowHandle::Xlib(_)) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "Native child webviews require Windows, macOS or X11."));
        }
        #[cfg(target_os = "linux")]
        gtk::init().map_err(io::Error::other)?;
        let mut context = WebContext::new(Some(profile.join("webview")));
        let ipc = receive.clone();
        let loaded = receive;
        let root = assets::asset_root()?;
        let requests = Arc::new(AtomicUsize::new(0));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_asynchronous_custom_protocol("notepp".into(), move |_, request, responder| {
                let permit = match assets::Permit::acquire(requests.clone()) {
                    Ok(permit) => permit,
                    Err(error) => {
                        responder.respond(assets::busy(&error));
                        return;
                    }
                };
                let root = root.clone();
                executor
                    .spawn(async move {
                        responder.respond(assets::serve_surface(surface, &root, &request, remote_images));
                        drop(permit);
                    })
                    .detach();
            })
            .with_ipc_handler(move |request| {
                if assets::surface_uri(surface, request.uri()) {
                    ipc(Event::Message(request.into_body()));
                } else {
                    ipc(Event::Error("Rejected a webview message from an untrusted page.".into()));
                }
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) && assets::surface_url(surface, &url) {
                    loaded(Event::Loaded);
                }
            })
            .with_navigation_handler(move |url| assets::surface_url(surface, &url) || url == "about:blank")
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_clipboard(false)
            .with_visible(false)
            .with_url(surface.url())
            .build_as_child(window)
            .map_err(io::Error::other)?;
        Ok(Self { view, _context: context })
    }

    pub(crate) fn bounds(&self, bounds: Bounds<Pixels>) -> io::Result<()> {
        let value = |value: Pixels| f64::from(value.as_f32());
        self.view
            .set_bounds(wry::Rect {
                position: wry::dpi::LogicalPosition::new(value(bounds.origin.x), value(bounds.origin.y)).into(),
                size: wry::dpi::LogicalSize::new(value(bounds.size.width), value(bounds.size.height)).into(),
            })
            .map_err(io::Error::other)
    }

    pub(crate) fn visible(&self, visible: bool) -> io::Result<()> {
        self.view.set_visible(visible).map_err(io::Error::other)
    }

    pub(crate) fn eval(&self, script: &str) -> io::Result<()> {
        self.view.evaluate_script(script).map_err(io::Error::other)
    }

    /// Give the keyboard back to the application window: a browser that was clicked keeps it otherwise, and typing
    /// then goes to the page instead of the editor beside it.
    pub(crate) fn release_focus(&self) -> io::Result<()> {
        self.view.focus_parent().map_err(io::Error::other)
    }
}

pub(crate) fn pump() {
    #[cfg(target_os = "linux")]
    for _ in 0..16 {
        if !gtk::events_pending() {
            break;
        }
        gtk::main_iteration_do(false);
    }
}
