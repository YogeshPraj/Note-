//! Floating windows: a document shown in its own native window. The window renders the document's shared editor entity;
//! the document page stays in `Application.pages`, so save, close and recovery are unchanged. Closing the window never
//! discards anything: it asks the main window's guarded close flow, which prompts for unsaved changes.
use super::{
    float_host::{Content, FloatChrome, FloatHost, Spec},
    media_float::Target,
    model::{Place, new_float_rect},
    release,
};
use crate::application::{Application, Page};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Bounds, Context, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions, px, size};
use notepp_core::{placement::Area, session::FloatRect};
use notepp_ui_gpui::chrome::Header;

fn float_area(window: &Window) -> Area {
    let bounds = window.bounds();
    let whole = |pixels: gpui_kit::Pixels| crate::platform::pixel_integer(f32::from(pixels));
    Area { x: whole(bounds.origin.x), y: whole(bounds.origin.y), w: whole(bounds.size.width), h: whole(bounds.size.height) }
}

/// A saved float rectangle fitted to the displays that exist now, so a window never comes back off-screen.
///
/// # Errors
/// No display, or one too small for a window.
pub(in crate::application) fn clamp_float(rect: FloatRect, cx: &App) -> std::io::Result<FloatRect> {
    let works: Vec<_> = cx.displays().iter().map(|display| display.visible_bounds()).collect();
    super::geometry::fit(rect, &works)
}

fn float_options(rect: FloatRect, title: String) -> WindowOptions {
    let origin = crate::platform::logical_point(rect.x, rect.y);
    let extent = size(px(f32::from(u16::try_from(rect.w).unwrap_or(800))), px(f32::from(u16::try_from(rect.h).unwrap_or(600))));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, extent))),
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..TitlebarOptions::default() }),
        ..WindowOptions::default()
    }
}

impl Application {
    /// Float Tab: move the active document to its own window.
    pub(in crate::application) fn float_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, _)) = self.active_placeable(cx) else {
            self.report("Only a document, picture or whiteboard can be shown in its own window.", cx);
            return;
        };
        if self.layout.place(id) != Place::Strip || !self.layout_can_float(cx) {
            self.report("The last tab in the strip cannot be moved to its own window.", cx);
            return;
        }
        let cascade = i32::try_from(self.layout.floats.len()).unwrap_or(0).saturating_mul(32);
        let rect = new_float_rect(&[float_area(window)], cascade);
        self.layout.float(id, rect);
        self.open_float(id, rect, window, cx);
        self.sync(cx);
    }

    /// Show a placed page in its own window. A document opens at once; a media page first confirms its latest scene.
    pub(in crate::application) fn open_float(&mut self, id: u64, rect: FloatRect, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.page_index_of(id, cx) else { return };
        match &self.pages[index] {
            Page::Document(_) => self.spawn_float(id, rect, window, cx),
            Page::Media(media) => {
                let media = media.clone();
                self.media_move(id, &media, Target::Float(rect), window, cx);
            }
            _ => {}
        }
    }

    /// Open the native window; the page's entity is shown there with its own chrome and owner (see `float_host`).
    pub(super) fn spawn_float(&mut self, id: u64, rect: FloatRect, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.page_index_of(id, cx) else { return };
        let content = match &self.pages[index] {
            Page::Document(doc) => Content::Editor(doc.editor.clone()),
            Page::Media(media) => Content::Media(media.clone()),
            _ => return,
        };
        let title = self.float_title(index, cx);
        let main = self.bench(cx).and_then(|bench| bench.read(cx).main_window()).unwrap_or_else(|| window.window_handle());
        let spec = Spec {
            content,
            title: title.clone(),
            profile: self.session_dir.join(format!("float-{id}")),
            main,
            app: cx.weak_entity(),
            id,
            header: self.float_header(index, cx),
        };
        let opening = gpui_kit::open_window(float_options(rect, title), cx, move |float, cx| cx.new(|cx| FloatHost::build(spec, float, cx)));
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let shown = result.as_ref().ok().map(|(_, host)| host.read_with(cx, |host, _| host.shown.clone()));
            if let Err(error) = this.update(cx, |app, cx| app.float_opened(id, result.map(|(handle, _)| handle), shown, cx)) {
                eprintln!("Cannot register the floating window: {error}");
            }
        })
        .detach();
    }

    fn float_header(&self, index: usize, cx: &Context<Self>) -> Header {
        let heading = self.main_heading(index, cx);
        Header {
            title: heading.as_ref().map_or_else(|| "Note++".to_owned(), |heading| heading.title.clone()),
            badge: None,
            dirty: heading.is_some_and(|heading| heading.modified),
            current: true,
            close_label: Some("Dock Back".to_owned()),
        }
    }

    fn float_opened<E: std::fmt::Display>(
        &mut self,
        id: u64,
        result: Result<AnyWindowHandle, E>,
        shown: Option<Result<FloatChrome, String>>,
        cx: &mut Context<Self>,
    ) {
        let handle = match result {
            Ok(handle) => handle,
            Err(error) => {
                self.layout.restore(id);
                self.report(format!("Cannot open the floating window: {error}"), cx);
                self.sync(cx);
                return;
            }
        };
        let host = match shown {
            Some(Ok(host)) => host,
            Some(Err(failure)) => {
                close_window(handle, cx);
                self.layout.restore(id);
                self.report(failure, cx);
                self.sync(cx);
                return;
            }
            None => {
                close_window(handle, cx);
                return;
            }
        };
        let (Some(bench), Some(index)) = (self.bench(cx), self.page_index_of(id, cx)) else {
            close_window(handle, cx);
            return;
        };
        bench.update(cx, |bench, _| bench.add_float(id, handle, host));
        self.float_bind(index, handle, cx);
        self.focus_float(index, handle, cx);
    }

    /// A document's editor events must reach the application with the float window as the current one. Deferred: the window is
    /// updated outside this application update.
    fn float_bind(&mut self, index: usize, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        let content = match self.pages.get(index) {
            Some(Page::Document(doc)) => Content::Editor(doc.editor.clone()),
            Some(Page::Media(media)) => Content::Media(media.clone()),
            _ => return,
        };
        cx.spawn(async move |this, cx| {
            let bound = handle.update(cx, |_, window, cx| {
                this.update(cx, |app, cx| match &content {
                    Content::Editor(editor) => app.bind_editor_events(editor, window, cx),
                    Content::Media(media) => Application::bind_media_events(media, window, cx),
                })
            });
            if let Err(error) = bound.and_then(|inner| inner) {
                eprintln!("Cannot bind the floating editor: {error}");
            }
        })
        .detach();
    }

    /// Run `run` on the main window when `window` is a float window: dock-back work rebinds events and hosts to the main window.
    pub(super) fn off_main(&mut self, window: &Window, id: u64, run: fn(&mut Self, u64, &mut Window, &mut Context<Self>), cx: &mut Context<Self>) -> bool {
        let Some(main) = self.bench(cx).and_then(|bench| bench.read(cx).main_window()).filter(|&main| main != window.window_handle()) else { return false };
        cx.spawn(async move |this, cx| {
            let ran = main.update(cx, |_, window, cx| this.update(cx, |app, cx| run(app, id, window, cx)));
            if let Err(error) = ran.and_then(|inner| inner) {
                eprintln!("Cannot run on the main window: {error}");
            }
        })
        .detach();
        true
    }

    fn focus_float(&mut self, index: usize, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        let editor = match &self.pages[index] {
            Page::Document(doc) => {
                self.last_document = Some(doc.id);
                Some(doc.editor.clone())
            }
            Page::Media(_) => None,
            _ => return,
        };
        self.remember_strip(cx);
        self.active = index;
        let result = handle.update(cx, |_, window, cx| {
            window.activate_window();
            if let Some(editor) = editor {
                editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
        });
        if let Err(error) = result {
            self.report(format!("Cannot activate the floating window: {error}"), cx);
        }
        self.sync(cx);
    }

    /// Selecting a floating document's tab raises its window. True when the page was handled here.
    pub(in crate::application) fn layout_select(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.pages.get(index).and_then(|page| Self::page_id(page, cx)) else { return false };
        let handle = self.bench(cx).and_then(|bench| bench.read(cx).floats().into_iter().find(|(doc, _)| *doc == id)).map(|(_, handle)| handle);
        match handle {
            Some(handle) if self.layout.place(id) == Place::Float => {
                self.focus_float(index, handle, cx);
                true
            }
            _ => false,
        }
    }

    /// Remember the active page when it is in the strip, so the main window can get it back after a floating window took over.
    fn remember_strip(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.pages.get(self.active).and_then(|page| Self::page_id(page, cx)).filter(|&id| self.layout.place(id) == Place::Strip) else { return };
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, _| bench.set_strip_active(id));
        }
    }

    /// The main window became active: if a floating page holds `active`, give it back to the page the strip last showed.
    pub(in crate::application) fn layout_main_activated(&mut self, cx: &mut Context<Self>) {
        let floated = self.pages.get(self.active).and_then(|page| Self::page_id(page, cx)).is_some_and(|id| self.layout.place(id) == Place::Float);
        if !floated {
            return;
        }
        let Some(index) = self.bench(cx).and_then(|bench| bench.read(cx).strip_active()).and_then(|id| self.page_index_of(id, cx)) else { return };
        if self.layout.place(Self::page_id(&self.pages[index], cx).unwrap_or_default()) != Place::Strip {
            return;
        }
        self.active = index;
        if let Page::Document(doc) = &self.pages[index] {
            self.last_document = Some(doc.id);
        }
        self.sync(cx);
    }

    /// The user pressed inside a floating window: commands now apply to its document.
    pub(super) fn float_pressed(&mut self, id: u64, cx: &mut Context<Self>) {
        self.remember_strip(cx);
        if let Some(index) = self.page_index_of(id, cx).filter(|&index| index != self.active) {
            self.active = index;
            if matches!(self.pages[index], Page::Document(_)) {
                self.last_document = Some(id);
            }
            self.sync(cx);
        }
    }

    /// The floating window's close button: the guarded close of the document, asked on the main window.
    fn float_close_requested(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        match self.page_index_of(id, cx) {
            Some(index) => self.request_close(index, window, cx),
            None => self.layout_reconcile(cx),
        }
    }

    /// Dock Back for a floating document: close its window and show it in the strip again.
    pub(in crate::application) fn unfloat(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.off_main(window, id, Self::unfloat, cx) {
            return;
        }
        if let Some(media) = self.media_entity(id, cx) {
            self.media_move(id, &media, Target::Strip, window, cx);
            return;
        }
        self.layout.restore(id);
        self.close_float(id, cx);
        if let Some(index) = self.document_index(id) {
            if let Page::Document(doc) = &self.pages[index] {
                let editor = doc.editor.clone();
                self.bind_editor_events(&editor, window, cx);
            }
            self.select(index, window, cx);
        }
    }

    /// Drop the native host of the media page shown in the float window of `id`, before that window may be destroyed. Windows
    /// without a media page succeed at once; a host with unconfirmed edits refuses.
    pub(super) fn release_float_media(&mut self, id: u64, cx: &mut Context<Self>) -> std::io::Result<()> {
        let media = self.bench(cx).and_then(|bench| bench.read(cx).float_media(id));
        match media {
            Some(media) => media.update(cx, crate::media::Media::release_host),
            None => Ok(()),
        }
    }

    pub(super) fn close_float(&mut self, id: u64, cx: &mut Context<Self>) {
        let handle = self.bench(cx).and_then(|bench| bench.update(cx, |bench, _| bench.take_float(id)));
        if let Some(handle) = handle {
            close_window(handle, cx);
        }
    }

    /// Forget placements of closed documents and close their windows. A window whose media host cannot be released keeps its window,
    /// entity and placement and is retried on the next reconcile; nothing is destroyed on a refusal.
    pub(in crate::application) fn layout_reconcile(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<u64> = self.layout.hosted().filter(|&id| self.page_index_of(id, cx).is_none()).collect();
        let (closable, kept) = release::split_released(&gone, |id| self.release_float_media(id, cx));
        let bench = self.bench(cx);
        for id in closable {
            if let Some(bench) = &bench {
                bench.update(cx, |bench, _| bench.release_done(id));
            }
            self.layout.forget(id);
            self.close_float(id, cx);
        }
        for (id, error) in kept {
            let first = bench.as_ref().is_some_and(|bench| bench.update(cx, |bench, _| bench.release_refused(id)));
            if first {
                self.report(format!("A picture window stays open until its page is saved: {error}"), cx);
            }
        }
        self.layout_order(cx);
    }

    fn float_title(&self, index: usize, cx: &Context<Self>) -> String {
        let title = self.main_heading(index, cx).map_or_else(|| "Note++".to_owned(), |heading| heading.title);
        format!("{title} - Note++")
    }

    /// Keep every floating window's title in step with its document (name, modified mark).
    pub(in crate::application) fn float_titles(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        for (id, handle) in bench.read(cx).floats() {
            let Some(index) = self.page_index_of(id, cx) else { continue };
            let title = self.float_title(index, cx);
            let modified = self.main_heading(index, cx).is_some_and(|heading| heading.modified);
            let text = if modified { format!("* {title}") } else { title };
            if !bench.update(cx, |bench, _| bench.title_changed(id, &text)) {
                continue;
            }
            if let Err(error) = handle.update(cx, |_, window, _| window.set_window_title(&text)) {
                eprintln!("Cannot retitle a floating window: {error}");
            }
            if let Some(host) = bench.read(cx).float_host(handle) {
                let header = self.float_header(index, cx);
                host.chrome.update(cx, |chrome, cx| chrome.set_header(Some(header), cx));
            }
        }
    }
}

fn close_window(handle: AnyWindowHandle, cx: &mut App) {
    if let Err(error) = handle.update(cx, |_, window, _| window.remove_window()) {
        eprintln!("Cannot close a floating window: {error}");
    }
}

/// Ask the main window's guarded close flow; deferred so the floating window's close handler is not re-entered.
pub(super) fn request_close(main: AnyWindowHandle, app: WeakEntity<Application>, id: u64, cx: &mut App) {
    cx.defer(move |cx| {
        let result = main.update(cx, |_, window, cx| app.update(cx, |app, cx| app.float_close_requested(id, window, cx)));
        if let Err(error) = result.and_then(|inner| inner) {
            eprintln!("Cannot close the floating document: {error}");
        }
    });
}

/// The Dock Back header button: dock the page back on the main window, deferred out of the chrome's event.
pub(super) fn request_dock_back(main: AnyWindowHandle, app: WeakEntity<Application>, id: u64, cx: &mut App) {
    cx.defer(move |cx| {
        let result = main.update(cx, |_, window, cx| app.update(cx, |app, cx| app.unfloat(id, window, cx)));
        if let Err(error) = result.and_then(|inner| inner) {
            eprintln!("Cannot dock the floating page back: {error}");
        }
    });
}
