//! The native child webview of one media tab: lifecycle, page binding and a bounded queue of scripts awaiting page readiness.
use super::protocol::Binding;
use super::state::Kind;
use crate::platform::webview::{Event, Native, assets::Surface};
use gpui_kit::{BackgroundExecutor, Bounds, Pixels, Window};
use std::{io, path::PathBuf, rc::Rc};

const MAX_QUEUED_SCRIPTS: usize = 4096;
const MAX_QUEUED_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Pending,
    Ready,
    Failed,
}

pub(crate) struct Host {
    native: Option<Native>,
    phase: Phase,
    binding: Option<Binding>,
    generation: u64,
    queue: Vec<String>,
    queued_bytes: usize,
    profile: PathBuf,
    pub(super) receive: Option<Rc<dyn Fn(Event)>>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("phase", &self.phase).field("binding", &self.binding).field("queued", &self.queue.len()).finish_non_exhaustive()
    }
}

impl Host {
    pub(crate) fn new(profile: PathBuf) -> Self {
        Self { native: None, phase: Phase::Pending, binding: None, generation: 0, queue: Vec::new(), queued_bytes: 0, profile, receive: None }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn binding(&self) -> Option<Binding> {
        self.binding
    }

    pub(crate) fn fail(&mut self) {
        self.phase = Phase::Failed;
    }

    /// Create the child view on first paint, then follow the layout bounds.
    pub(crate) fn attach(&mut self, kind: Kind, window: &Window, executor: &BackgroundExecutor, bounds: Bounds<Pixels>) -> io::Result<()> {
        if self.native.is_none() && self.phase != Phase::Failed {
            let receive = self.receive.clone().ok_or_else(|| io::Error::other("Media callback was not installed."))?;
            let surface = if kind == Kind::Image { Surface::Image } else { Surface::Whiteboard };
            self.native = Some(Native::open(surface, window, &self.profile, executor.clone(), false, receive)?);
        }
        self.native.as_ref().map_or(Ok(()), |native| native.bounds(bounds))
    }

    pub(crate) fn show(&self, visible: bool) -> io::Result<()> {
        self.native.as_ref().map_or(Ok(()), |native| native.visible(visible && self.phase == Phase::Ready))
    }

    /// The page announced itself: a new generation invalidates every message from the previous page instance.
    pub(crate) fn ready(&mut self, document: u64) -> Binding {
        self.generation += 1;
        let binding = Binding { document, revision: self.generation };
        self.binding = Some(binding);
        self.phase = Phase::Ready;
        binding
    }

    /// Evaluate in order now, or queue until the page is ready.
    pub(crate) fn send(&mut self, scripts: Vec<String>) -> io::Result<()> {
        if self.phase == Phase::Ready {
            let native = self.native.as_ref().ok_or_else(|| io::Error::other("Media page is not initialized."))?;
            return scripts.iter().try_for_each(|script| native.eval(script));
        }
        let bytes: usize = scripts.iter().map(String::len).sum();
        if self.phase == Phase::Failed || self.queue.len() + scripts.len() > MAX_QUEUED_SCRIPTS || self.queued_bytes + bytes > MAX_QUEUED_BYTES {
            return Err(io::Error::other("The media page is unavailable; the request was not queued."));
        }
        self.queued_bytes += bytes;
        self.queue.extend(scripts);
        Ok(())
    }

    pub(crate) fn drain(&mut self) -> io::Result<()> {
        self.queued_bytes = 0;
        let queued = std::mem::take(&mut self.queue);
        self.send(queued)
    }

    /// Drop the native page (a window move or close). The queue is dropped too: the next page loads the canonical scene on its own ready.
    pub(crate) fn release(&mut self) {
        self.native = None;
        self.phase = Phase::Pending;
        self.binding = None;
        self.queue.clear();
        self.queued_bytes = 0;
    }

    /// Point the next native page at another window's isolated profile and event callback.
    pub(crate) fn rebind(&mut self, profile: PathBuf, receive: Rc<dyn Fn(Event)>) {
        self.profile = profile;
        self.receive = Some(receive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_queue_until_ready_with_a_bound_and_each_ready_changes_the_binding() {
        let mut host = Host::new(PathBuf::new());
        assert!(host.send(vec!["a".into()]).is_ok());
        assert!(host.send(vec!["x".repeat(MAX_QUEUED_BYTES)]).is_err());
        let first = host.ready(7);
        let second = host.ready(7);
        assert_ne!(first, second);
        assert_eq!(host.binding(), Some(second));
        host.release();
        assert_eq!(host.binding(), None);
        host.fail();
        assert!(host.send(vec!["a".into()]).is_err());
    }
}
