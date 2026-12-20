//! Requests from later launches that were accepted but not opened yet. The inbox acknowledges a request when it is read,
//! so everything read lands here at once; the queue then hands out one request per call, only when the application can
//! take it (recovery finished, no file job, no close in progress). Nothing is dropped silently.
use std::collections::VecDeque;
use std::path::PathBuf;

/// How many requests may wait; the inbox is not read while the queue is full, so later launches stay in the inbox.
pub(super) const MAX_PENDING: usize = 64;

/// What the application is doing right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct State {
    /// Startup recovery finished.
    pub recovered: bool,
    /// A file job (open, save, export) is running.
    pub busy: bool,
    /// A close or exit is in progress: nothing new is accepted, so a later launch can retry the next primary.
    pub closing: bool,
}

impl State {
    /// Whether the inbox may be read: reading acknowledges, which must not happen while the program is ending.
    pub(super) fn accepting(self, queued: usize) -> bool {
        !self.closing && queued < MAX_PENDING
    }

    /// Whether a queued request may be opened now.
    pub(super) fn ready(self) -> bool {
        self.recovered && !self.busy && !self.closing
    }
}

/// Accepted requests in arrival order.
#[derive(Debug, Default)]
pub(super) struct Queue {
    pending: VecDeque<Vec<PathBuf>>,
}

/// What accepting a batch of requests needs the user to know.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Accepted {
    /// The window should come forward (every request asks for that, with or without files).
    pub show: bool,
    pub notes: Vec<String>,
}

impl Queue {
    pub(super) fn len(&self) -> usize {
        self.pending.len()
    }

    /// Take ownership of freshly read requests. Files already waiting (or repeated inside a request) are kept once.
    pub(super) fn accept(&mut self, requests: Vec<Vec<PathBuf>>) -> Accepted {
        let accepted = Accepted { show: !requests.is_empty(), notes: Vec::new() };
        for request in requests {
            let mut files: Vec<PathBuf> = Vec::new();
            for file in request {
                if self.pending.iter().flatten().chain(files.iter()).any(|known| *known == file) {
                    continue;
                }
                files.push(file);
            }
            if !files.is_empty() {
                self.pending.push_back(files);
            }
        }
        accepted
    }

    /// The next request when the application is ready for it.
    pub(super) fn next(&mut self, state: State) -> Option<Vec<PathBuf>> {
        state.ready().then(|| self.pending.pop_front()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: State = State { recovered: true, busy: false, closing: false };

    fn files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn requests_wait_for_recovery_and_idle_and_come_out_one_at_a_time_in_order() {
        let mut queue = Queue::default();
        let accepted = queue.accept(vec![files(&["a", "b"]), files(&["c"])]);
        assert!(accepted.show);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.next(State { recovered: false, ..READY }), None);
        assert_eq!(queue.next(State { busy: true, ..READY }), None);
        assert_eq!(queue.next(READY), Some(files(&["a", "b"])));
        assert_eq!(queue.next(State { busy: true, ..READY }), None, "the first open made the application busy");
        assert_eq!(queue.next(READY), Some(files(&["c"])));
        assert_eq!(queue.next(READY), None);
    }

    #[test]
    fn nothing_is_opened_or_read_while_closing() {
        let mut queue = Queue::default();
        queue.accept(vec![files(&["a"])]);
        let closing = State { closing: true, ..READY };
        assert_eq!(queue.next(closing), None);
        assert!(!closing.accepting(0));
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn a_full_queue_stops_reading_the_inbox() {
        assert!(READY.accepting(MAX_PENDING - 1));
        assert!(!READY.accepting(MAX_PENDING));
    }

    #[test]
    fn duplicates_are_kept_once_and_empty_requests_only_show_the_window() {
        let mut queue = Queue::default();
        let accepted = queue.accept(vec![files(&["a", "a", "b"]), files(&["b", "a"]), Vec::new()]);
        assert!(accepted.show && accepted.notes.is_empty());
        assert_eq!(queue.next(READY), Some(files(&["a", "b"])));
        assert_eq!(queue.next(READY), None);
    }

    #[test]
    fn a_large_request_is_kept_whole_in_order() {
        let mut queue = Queue::default();
        let many: Vec<PathBuf> = (0..2000).map(|n| PathBuf::from(n.to_string())).collect();
        let accepted = queue.accept(vec![many.clone()]);
        assert_eq!(accepted.notes, Vec::<String>::new());
        assert_eq!(queue.next(READY), Some(many));
    }
}
