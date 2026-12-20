//! Image-editor and whiteboard tabs: the retained web engines hosted in a native child webview, with Rust-side authoritative content.
mod board;
mod board_ops;
mod capture;
pub(crate) use capture::blank_bmp;
mod clipboard;
mod commands;
mod history;
mod host;
mod io;
mod migrate;
mod protocol;
mod recovery;
mod state;

pub(crate) use clipboard::{ClipError, picture_bytes, tab_content};
pub(crate) use io::{MediaError, Stamp, open};
pub(crate) use protocol::AgentReply;
pub(crate) use recovery::Recovery;
pub(crate) use state::{Kind, State};

use crate::platform::webview::Event;
use crate::storage::TabMeta;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
    canvas, div,
};
use gpui_kit::{StatefulInteractiveElement as _, component::ActiveTheme as _};
use host::{Host, Phase};
use notepp_core::crypto::Dek;
use notepp_ui_gpui::{GpuiContext, GpuiWindow};
use protocol::{Incoming, ProtocolError};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

/// What a tab tells the application. Dirty/clean transitions, saves and window-level keys are the application's to act on.
#[derive(Debug)]
pub(crate) enum MediaEvent {
    Changed,
    Saved(PathBuf),
    Command(usize),
    Shortcut(String),
    Menu(String),
    Focused,
    /// The page's latest scene reached the canonical state; the host may be replaced now (`host_view`).
    MoveReady,
    /// Pin or colour changed: recovery and tab chrome need refreshing; the document is not dirty.
    MetaChanged,
    /// The page did not confirm its latest scene; the old host and its state are untouched and the move must not proceed.
    MoveFailed(String),
    Agent(Box<AgentReply>),
    /// Decoded pixels for the application to write with the checked native clipboard (it owns the window handle).
    CopyImage {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Notice(String),
    Error(String),
}

/// Where a copy to the clipboard is: waiting for the board's picture, decoding it, or abandoned (its late reply is swallowed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyPhase {
    Idle,
    AwaitingBoard,
    Decoding,
    Abandoned,
}

/// A flush asked of the page; its content reaches `state` before the purpose runs.
#[derive(Debug)]
enum Purpose {
    Write { path: PathBuf, adopt: bool },
    Copy,
    Move,
}

pub(crate) struct Media {
    id: u64,
    title: String,
    path: Option<PathBuf>,
    stamp: Option<Stamp>,
    state: State,
    host: Host,
    dark: bool,
    active: bool,
    flush: Option<Purpose>,
    flush_token: u64,
    saving: Option<Arc<AtomicBool>>,
    copy: CopyPhase,
    /// Invalidates a pending clipboard decode when the work is cancelled.
    clip_token: u64,
    move_ready: bool,
    meta: TabMeta,
    key: Option<Dek>,
    /// The application's event route for the window currently showing the page; replaced on every move.
    route: Option<Subscription>,
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("kind", &self.state.kind())
            .field("dirty", &self.state.dirty())
            .finish_non_exhaustive()
    }
}

impl Drop for Media {
    /// A write already committed stays; one still staging is cancelled and leaves the destination untouched.
    fn drop(&mut self) {
        if let Some(cancel) = &self.saving {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl EventEmitter<MediaEvent> for Media {}

/// Everything a new tab needs besides the window; `id` is the application's document id for the tab.
#[derive(Debug)]
pub(crate) struct Init {
    pub id: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub stamp: Option<Stamp>,
    pub state: State,
    pub dark: bool,
    pub profile: PathBuf,
    pub protected: bool,
    pub meta: TabMeta,
}

impl Media {
    pub(crate) fn mount(owner: &GpuiWindow, init: Init, window: &mut Window, cx: &mut gpui_kit::App) -> std::io::Result<Entity<Self>> {
        let view = cx.new(|_| Self {
            id: init.id,
            title: init.title,
            path: init.path,
            stamp: init.stamp,
            state: init.state,
            host: Host::new(init.profile),
            dark: init.dark,
            active: false,
            flush: None,
            flush_token: 0,
            saving: None,
            copy: CopyPhase::Idle,
            clip_token: 0,
            move_ready: false,
            meta: TabMeta { protected: init.protected, ..init.meta },
            key: None,
            route: None,
        });
        let target = view.downgrade();
        let callback = owner
            .callback(
                &GpuiContext { window, app: cx },
                move |event, context| {
                    target.update(context.app, |view: &mut Self, cx| view.event(event, cx)).map_err(|_| notepp_ui_gpui::contract::error::UiError::Detached)
                },
                Rc::new(|error| eprintln!("Cannot deliver media page event: {error}")),
            )
            .map_err(std::io::Error::other)?;
        view.update(cx, |view, _| view.host.receive = Some(callback));
        Ok(view)
    }

    pub(crate) fn kind(&self) -> Kind {
        self.state.kind()
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn dirty(&self) -> bool {
        self.state.dirty()
    }

    /// A write or a page flush is in flight; closing must wait or ask.
    pub(crate) fn busy(&self) -> bool {
        self.saving.is_some() || self.flush.is_some()
    }

    /// File or clipboard work (save, copy, picture decode) is pending; page moves do not count.
    pub(crate) fn work_active(&self) -> bool {
        self.saving.is_some()
            || matches!(self.copy, CopyPhase::AwaitingBoard | CopyPhase::Decoding)
            || matches!(self.flush, Some(Purpose::Write { .. } | Purpose::Copy))
    }

    pub(crate) fn recovery(&self) -> Recovery {
        Recovery {
            kind: self.kind(),
            title: self.title.clone(),
            path: self.path.clone(),
            content: self.state.content().to_owned(),
            dirty: self.state.dirty(),
            protected: self.meta.protected,
            sealed: None,
            meta: self.meta.clone(),
        }
    }

    pub(crate) fn protected(&self) -> bool {
        self.meta.protected
    }

    pub(crate) fn meta(&self) -> &TabMeta {
        &self.meta
    }

    /// Pin and colour only; they never touch the scene, history or dirty state. Protection has its own setter.
    pub(crate) fn set_meta(&mut self, pinned: bool, color: Option<[u8; 3]>, cx: &mut Context<Self>) {
        if self.meta.pinned != pinned || self.meta.color != color {
            self.meta.pinned = pinned;
            self.meta.color = color;
            cx.emit(MediaEvent::MetaChanged);
            cx.notify();
        }
    }

    /// Choose whether the next save is encrypted. The tab becomes dirty so the change reaches disk.
    pub(crate) fn set_protected(&mut self, protected: bool, cx: &mut Context<Self>) {
        if self.meta.protected != protected {
            self.meta.protected = protected;
            self.state.force_dirty();
            cx.emit(MediaEvent::Changed);
            cx.notify();
        }
    }

    pub(crate) fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active != active {
            self.active = active;
            if let Err(error) = self.host.show(active) {
                cx.emit(MediaEvent::Error(error.to_string()));
            }
            cx.notify();
        }
    }

    pub(crate) fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        if self.dark != dark {
            self.dark = dark;
            self.send(vec![protocol::theme(self.kind(), dark)], cx);
        }
    }

    fn send(&mut self, scripts: Vec<String>, cx: &mut Context<Self>) {
        if let Err(error) = self.host.send(scripts) {
            cx.emit(MediaEvent::Error(error.to_string()));
        }
    }

    fn event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Loaded => {}
            Event::Message(message) => match protocol::parse(&message, self.kind(), self.host.binding()) {
                Ok(incoming) => self.incoming(incoming, cx),
                Err(ProtocolError::Stale) => eprintln!("Ignored a stale media page message."),
                Err(error) => cx.emit(MediaEvent::Error(error.to_string())),
            },
            Event::Error(error) => cx.emit(MediaEvent::Error(error)),
        }
        cx.notify();
    }

    fn incoming(&mut self, incoming: Incoming, cx: &mut Context<Self>) {
        match incoming {
            Incoming::Ready => self.page_ready(cx),
            Incoming::State { edited, content } => self.adopt(content, edited, cx),
            Incoming::Data(content) => {
                self.adopt(content, true, cx);
                self.flushed(cx);
            }
            Incoming::Flushed => self.flushed(cx),
            Incoming::Save => cx.emit(MediaEvent::Command(notepp_core::commands::ID_SAVE)),
            Incoming::Paste => self.paste(cx),
            Incoming::Copy => self.copy(cx),
            Incoming::Focus => cx.emit(MediaEvent::Focused),
            Incoming::Shortcut(chord) => cx.emit(MediaEvent::Shortcut(chord)),
            Incoming::Tab(forward) => {
                cx.emit(MediaEvent::Command(if forward { notepp_core::commands::ID_NEXT_TAB } else { notepp_core::commands::ID_PREV_TAB }));
            }
            Incoming::Menu(key) => cx.emit(MediaEvent::Menu(key)),
            Incoming::Agent(reply) => {
                if !self.board_reply(&reply, cx) {
                    cx.emit(MediaEvent::Agent(reply));
                }
            }
        }
    }

    fn adopt(&mut self, content: String, edited: bool, cx: &mut Context<Self>) {
        if self.state.report(content, edited) {
            self.move_ready = false;
            cx.emit(MediaEvent::Changed);
        }
    }

    fn page_ready(&mut self, cx: &mut Context<Self>) {
        let binding = self.host.ready(self.id);
        let kind = self.kind();
        let mime = notepp_core::image::content_mime(self.state.content());
        let mut scripts = vec![protocol::bind(binding)];
        scripts.extend(protocol::load(kind, mime, self.state.content()));
        scripts.push(protocol::theme(kind, self.dark));
        self.send(scripts, cx);
        if let Err(error) = self.host.drain().and_then(|()| self.host.show(self.active)) {
            cx.emit(MediaEvent::Error(error.to_string()));
        }
    }
}

impl Render for Media {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = cx.entity();
        div()
            .id("native-media")
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .children((self.host.phase() == Phase::Failed).then(|| {
                div()
                    .id("native-media-error")
                    .role(gpui_kit::Role::Alert)
                    .p_4()
                    .text_color(cx.theme().danger)
                    .child("This page could not start. Close and reopen the tab to retry.")
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        target.update(cx, |view, cx| {
                            let executor = cx.background_executor().clone();
                            if let Err(error) = view.host.attach(view.state.kind(), window, &executor, bounds) {
                                view.host.fail();
                                cx.emit(MediaEvent::Error(format!("Cannot initialize the media page: {error}")));
                                cx.notify();
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            )
    }
}
