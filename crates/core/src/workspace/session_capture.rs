//! One bounded document or retained entry per UI turn; encryption and persistence remain worker-owned.

use super::*;
use crate::error::{Error, Result};
use crate::session::capture::{Snapshot, reserve};

/// An incomplete capture cannot be serialized or handed to the recovery writer.
#[derive(Debug)]
pub struct SessionCapture {
    snapshot: Snapshot,
    ids: Vec<u64>,
    next: usize,
    parked: usize,
    kept: usize,
    total: usize,
    main: Option<u64>,
    docked: Option<(u64, crate::session::DockSide, u32)>,
    ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureStatus {
    Pending,
    Ready,
    /// Tab ownership changed. Discard this capture and retry without replacing the previous generation.
    Stale,
}

impl SessionCapture {
    pub fn bytes(&self) -> usize {
        self.total
    }

    pub fn percent(&self) -> usize {
        self.next.saturating_mul(100).checked_div(self.ids.len() + self.parked + self.kept).unwrap_or(100)
    }

    /// Take a complete capture for encryption on a worker.
    ///
    /// # Errors
    /// Capture has not completed; no writable partial session is returned.
    pub fn finish(self) -> Result<Snapshot> {
        if !self.ready {
            return Err(Error::Recovery { tab: "session".into(), reason: "Recovery capture is incomplete".into() });
        }
        Ok(self.snapshot)
    }
}

impl<S: Send> Workspace<S> {
    /// Freeze tab identities and small layout metadata without copying document contents.
    pub fn begin_session_capture(&mut self) -> SessionCapture {
        self.remember_view();
        self.with_docked(Self::remember_view);
        self.remember_floats();
        let session = Session {
            wrap: self.wrap,
            dark: self.theme.dark,
            minimap: self.minimap,
            recent: self.recent.iter().map(|path| path.to_string_lossy().into_owned()).collect(),
            favourites: self.favourites.iter().map(|path| path.to_string_lossy().into_owned()).collect(),
            workspace: self.workspace.as_ref().map(|path| path.to_string_lossy().into_owned()),
            tree_hidden: self.tree_hidden,
            search_engine: self.search_engine,
            symbols: self.symbols,
            date_format: self.date_format.clone(),
            window: self.main_window,
            ..Session::default()
        };
        SessionCapture {
            snapshot: Snapshot { session, protected: Vec::new() },
            ids: self.tabs.iter().map(|tab| tab.id).collect(),
            next: 0,
            parked: self.parked.len(),
            kept: self.kept.len(),
            total: 0,
            main: self.tabs.get(self.main_index()).map(|tab| tab.id),
            docked: self.docked_index().zip(self.dock_side()).map(|(index, side)| (self.tabs[index].id, side, self.dock_share)),
            ready: false,
        }
    }

    /// Copy at most one buffer (8 MiB maximum) or one retained recovery entry.
    /// Text edits do not restart the pass, so sustained typing cannot starve the writer.
    ///
    /// # Errors
    /// A recovery byte budget or locked encryption key prevents preserving a complete buffer.
    pub fn capture_session_step(&self, capture: &mut SessionCapture) -> Result<CaptureStatus> {
        if self.tabs.len() != capture.ids.len() || self.parked.len() != capture.parked || self.kept.len() != capture.kept {
            return Ok(CaptureStatus::Stale);
        }
        let index = capture.next;
        if index < capture.ids.len() {
            if self.tabs[index].id != capture.ids[index] {
                return Ok(CaptureStatus::Stale);
            }
            self.capture_one_tab(capture, index)?;
        } else if let Some(tab) = self.parked.get(index - capture.ids.len()) {
            reserve(&mut capture.total, tab.text.as_ref().map_or(0, String::len), &tab.title)?;
            capture.snapshot.session.tabs.push(tab.clone());
        } else if let Some(entry) = self.kept.get(index - capture.ids.len() - capture.parked) {
            reserve(&mut capture.total, entry.to_string().len(), "unrestored session entry")?;
            capture.snapshot.session.kept.push(entry.clone());
        }
        capture.next += 1;
        if capture.next < capture.ids.len() + capture.parked + capture.kept {
            return Ok(CaptureStatus::Pending);
        }
        if self.tabs.iter().zip(&capture.ids).any(|(tab, id)| tab.id != *id) {
            return Ok(CaptureStatus::Stale);
        }
        capture.ready = true;
        Ok(CaptureStatus::Ready)
    }

    fn capture_one_tab(&self, capture: &mut SessionCapture, index: usize) -> Result<()> {
        let output = capture.snapshot.session.tabs.len();
        let Some(tab) = self.snapshot_tab(index, output, &mut capture.snapshot.protected, &mut capture.total)? else { return Ok(()) };
        let id = self.tabs[index].id;
        let session = &mut capture.snapshot.session;
        if Some(id) == capture.main {
            session.active = output;
        }
        if let Some((docked, side, share)) = capture.docked
            && docked == id
        {
            session.dock = Some(SessionDock { tab: output, side, share });
        }
        if self.is_floating(index)
            && let Some(rect) = self.float_rect(id)
        {
            session.floats.push(SessionFloat { tab: output, rect });
        }
        session.tabs.push(tab);
        Ok(())
    }
}
