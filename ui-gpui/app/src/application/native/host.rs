//! Hosting the native shell inside the application: one owned poll timer, close-to-tray, captures and the
//! start-with-system entry. The shell and the launch claim live exactly as long as the `Application`.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Task, Window};
use notepp_core::keymap::KeyMap;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::queue::{Queue, State};
use super::{CloseOutcome, NativeShell, ShellEvent};
use crate::application::Application;
use crate::application::recovery::Phase;
use crate::platform::capture::encode_png;
use crate::platform::launch::{DEFAULT_ENTRY, Inbox, Running, recoverable, sync_current};

const POLL: Duration = Duration::from_millis(100);

/// What `Application::native` holds. Dropping it stops the timer, joins the workers, removes the tray icon and releases
/// the single-instance claim.
#[derive(Debug)]
pub(crate) struct Hosted {
    pub(super) shell: Option<NativeShell>,
    timer: Option<Task<()>>,
    /// Later launches publish their files here; polled whether or not the tray and capture services exist.
    inbox: Inbox,
    queue: Queue,
    inbox_dir: PathBuf,
    /// Keeps the single-instance claim for the life of the application.
    running: Running,
    /// The last custom date format, offered again by the next dialog.
    pub(super) date_format: String,
    /// The start-with-system setting last written to the Run entry; None until the first poll.
    autostart: Option<bool>,
    /// The search engine of Search on Internet (an index into `SEARCH_ENGINES`).
    pub(super) search_engine: usize,
}

/// The window's native handle through the checked `HasWindowHandle` path: the Win32 window, the macOS `NSView`, or the
/// X11 window id.
fn window_hwnd(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        RawWindowHandle::AppKit(handle) => isize::try_from(handle.ns_view.as_ptr().addr()).ok(),
        RawWindowHandle::Xlib(handle) => isize::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => isize::try_from(handle.window.get()).ok(),
        _ => None,
    }
}

impl Application {
    /// Start the native services for this window and take ownership of the launch claim. Never fails the application:
    /// a service that cannot start is reported and the others still work.
    pub(crate) fn native_start(&mut self, running: Running, window: &mut Window, cx: &mut Context<Self>) {
        let tray_start = running.args.tray;
        let inbox: PathBuf = running.inbox.clone();
        let keymap = KeyMap::build(&self.settings.shortcuts);
        let mut hosted = Hosted {
            shell: None,
            timer: None,
            inbox: Inbox::default(),
            queue: Queue::default(),
            inbox_dir: inbox,
            running,
            date_format: String::new(),
            autostart: None,
            search_engine: 0,
        };
        // A window without a native handle (an unknown backend) has no tray or capture keys; the inbox still works.
        if let Some(hwnd) = window_hwnd(window) {
            match NativeShell::start(hwnd, &keymap) {
                Ok(shell) => hosted.shell = Some(shell),
                Err(error) => self.report(format!("Tray and capture keys are unavailable: {error}"), cx),
            }
        }
        self.native_report_crashed(&hosted, cx);
        let in_tray = tray_start && hosted.shell.as_mut().is_some_and(|shell| shell.enter_tray().is_ok());
        hosted.timer = Some(Self::native_timer(window, cx));
        cx.on_app_quit(|app, _| {
            if let Some(shell) = app.native.as_mut().and_then(|hosted| hosted.shell.as_mut()) {
                shell.shutdown();
            }
            async {}
        })
        .detach();
        self.native = Some(hosted);
        if tray_start && !in_tray {
            self.report("Started with --tray, but the tray is unavailable: the window stays visible.", cx);
        }
    }

    /// Say once at startup that crashed instances left sessions behind; they stay on disk until recovery adopts them.
    fn native_report_crashed(&mut self, hosted: &Hosted, cx: &mut Context<Self>) {
        if hosted.running.args.new_instance {
            return;
        }
        match recoverable(&self.profile) {
            Ok(found) if found.is_empty() => {}
            Ok(found) => self.report(
                format!("{} unfinished session(s) of a closed extra instance remain in {}.", found.len(), self.profile.join("instances").display()),
                cx,
            ),
            Err(error) => self.report(format!("Extra-instance sessions could not be checked: {error}"), cx),
        }
    }

    fn native_timer(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let alive = cx.update(|window, cx| entity.update(cx, |app, cx| app.native_tick(window, cx)));
                if !matches!(alive, Ok(Ok(true))) {
                    break;
                }
            }
        })
    }

    fn native_state(&self) -> State {
        let stopping = self.recovery.phase == Phase::Stopping;
        State { recovered: self.recovery.phase == Phase::Active, busy: self.busy(), closing: stopping || self.closing.is_some() }
    }

    /// One poll. The inbox is read (which acknowledges its requests) only while the application is not closing and the
    /// queue has room; read requests move into the owned queue at once and open one at a time when the application is
    /// idle. False once the application is gone.
    fn native_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let state = self.native_state();
        let Some(hosted) = self.native.as_mut() else { return false };
        let mut events: Vec<ShellEvent> = Vec::new();
        if state.accepting(hosted.queue.len()) {
            let delivery = hosted.inbox.poll(&hosted.inbox_dir);
            events.extend(delivery.problem.into_iter().map(ShellEvent::Problem));
            let accepted = hosted.queue.accept(delivery.requests);
            events.extend(accepted.notes.into_iter().map(ShellEvent::Problem));
            if accepted.show
                && let Some(shell) = hosted.shell.as_mut()
            {
                events.extend(shell.show_for_launch());
            }
        }
        let next = hosted.queue.next(state);
        if let Some(shell) = hosted.shell.as_mut() {
            if shell.exiting() && !state.closing && !state.busy {
                // The unsaved-text prompt was declined (or nothing could start): close-to-tray resumes.
                shell.cancel_exit();
            }
            events.extend(shell.poll());
        }
        if let Some(files) = next {
            events.push(ShellEvent::OpenFiles(files));
        }
        self.native_sync_autostart(cx);
        for event in events {
            match event {
                ShellEvent::OpenFiles(paths) => self.open_paths(paths, window, cx),
                ShellEvent::WindowRestored => self.sync(cx),
                ShellEvent::ExitRequested => {
                    if let Some(shell) = self.native.as_mut().and_then(|hosted| hosted.shell.as_mut()) {
                        shell.begin_exit();
                    }
                    self.request_exit(window, cx);
                }
                ShellEvent::Captured(shot) => Self::native_open_capture(shot, window, cx),
                ShellEvent::Problem(text) => self.report(text, cx),
            }
        }
        true
    }

    fn native_open_capture(shot: crate::platform::capture::Shot, window: &mut Window, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async move { encode_png(&shot) });
        cx.spawn_in(window, async move |entity, cx| {
            let result = work.await;
            let delivered = cx.update(|window, cx| {
                entity.update(cx, |app, cx| match result {
                    Ok(png) => Application::open_picture_bytes(png, window, cx),
                    Err(error) => app.report(format!("Capture: the picture could not be encoded: {error}"), cx),
                })
            });
            if let Err(error) = delivered {
                eprintln!("Cannot deliver the captured picture: {error}");
            }
        })
        .detach();
    }

    /// The window's close button. True when the window went to the tray and the close must be cancelled; false when the
    /// program should end through the normal Exit path (`request_exit`).
    pub(crate) fn native_close_button(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(shell) = self.native.as_mut().and_then(|hosted| hosted.shell.as_mut()) else { return false };
        match shell.close_requested(true, true) {
            CloseOutcome::Hidden => true,
            CloseOutcome::Proceed => false,
            CloseOutcome::Failed(error) => {
                self.report(format!("Cannot hide to the tray: {error}"), cx);
                true
            }
        }
    }

    /// Re-register the capture keys after the shortcuts changed.
    pub(crate) fn native_sync_keys(&mut self) {
        let keymap = KeyMap::build(&self.settings.shortcuts);
        if let Some(shell) = self.native.as_mut().and_then(|hosted| hosted.shell.as_mut()) {
            shell.sync_keymap(&keymap);
        }
    }

    /// Make the per-user "Note++ GPUI" Run entry match the Start-with-system setting: at the first poll and whenever the
    /// setting changes. The wx build's own entry is never touched.
    fn native_sync_autostart(&mut self, cx: &mut Context<Self>) {
        let wanted = self.settings.start_with_os;
        let Some(hosted) = self.native.as_mut().filter(|hosted| hosted.autostart != Some(wanted)) else { return };
        hosted.autostart = Some(wanted);
        if let Err(error) = sync_current(DEFAULT_ENTRY, wanted) {
            self.report(format!("Start with the system could not be updated: {error}"), cx);
        }
    }
}
