//! The periodic jobs of the window.

use super::*;

/// One owned timer for every periodic job, and saving the session when the window closes.
pub(super) fn wire_timers(app: &Shared, frame: Frame) {
    super::dpi::wire(app, frame);
    super::recovery::wire(app, frame);
    // One timer drives every periodic job; the schedule says how often each runs.
    #[derive(Clone, Copy, PartialEq)]
    enum Job {
        /// Followed logs, HTTP responses, the update check, files dropped by a second launch.
        Stream,
        /// Clipboard History records what is copied, whichever program copies it; a copied password is cleared.
        Clipboard,
        /// Keep the session file current (a crash or power cut then loses at most a few seconds).
        Autosave,
    }
    let schedule = Schedule::new(500).every(Job::Stream, 500).every(Job::Clipboard, 1000).every(Job::Autosave, 10_000);
    let a = Rc::downgrade(app);
    let beat = std::cell::Cell::new(0u64);
    let ticker = crate::widgets::clock::Clock::new(frame, std::time::Duration::from_millis(u64::from(schedule.base_ms())), move || {
        let Some(a) = a.upgrade() else { return };
        beat.set(beat.get() + 1);
        let Ok(mut app) = a.try_borrow_mut() else { return };
        if app.lifecycle.closing {
            return;
        }
        for job in schedule.due(beat.get()) {
            match job {
                Job::Stream => {
                    app.poll_dpi();
                    app.poll_session_write();
                    app.update_poll();
                    app.mcp_retry();
                    app.check_inbox();
                    app.monitor_tick();
                    app.stream_tick();
                    app.in_files_poll();
                    app.file_index.poll();
                    app.poll_library();
                    crate::tree_reader::poll(&app.panels.tree);
                }
                Job::Clipboard => {
                    app.clip_tick();
                    app.poll_clipboard();
                }
                Job::Autosave => app.autosave_session(),
            }
        }
    })
    .and_then(|ticker| {
        ticker.start()?;
        Ok(ticker)
    });
    match ticker {
        Ok(ticker) => app.borrow_mut().lifecycle.clocks.push(ticker),
        Err(error) => app.borrow().ui.error(&format!("Cannot start periodic background work: {error}")),
    }
    wire_close(app, frame);
}

fn wire_close(app: &Shared, frame: Frame) {
    // The close button sends the window to the tray (the session is saved first: if the program is then ended from
    // outside, nothing is lost). Ending it for real saves the session too; unsaved text comes back next time.
    let a = app.clone();
    let pending = Rc::new(std::cell::Cell::new(None));
    frame.on_close(move |e| {
        let WindowEventData::General(ev) = &e else {
            e.skip(true);
            return;
        };
        if ev.can_veto() {
            ev.veto();
        }
        super::lifecycle::request_close(&a, frame, !ev.can_veto(), &pending);
    });
}
