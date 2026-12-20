//! One in-flight session write. Callers capture the latest state only once the writer is available again.

use super::capture::Snapshot;
use crate::error::{Error, Result};
use std::path::PathBuf;

#[derive(Debug, Default)]
pub struct Writer {
    handle: Option<std::thread::JoinHandle<Result<()>>>,
}

impl Writer {
    pub fn busy(&self) -> bool {
        self.handle.is_some()
    }

    /// Start one write without retaining a queue of full snapshots.
    ///
    /// # Errors
    /// A write is already pending or a worker could not be started.
    pub fn start(&mut self, snapshot: Snapshot, path: PathBuf, ticket: u64) -> Result<()> {
        if self.busy() {
            return Err(Error::Io("A recovery write is already pending".into()));
        }
        self.handle = Some(
            std::thread::Builder::new()
                .name("session-writer".into())
                .spawn(move || snapshot.finish()?.save_in_order(&path, ticket).map_err(|e| Error::Io(e.to_string())))
                .map_err(|e| Error::Io(e.to_string()))?,
        );
        Ok(())
    }

    pub fn poll(&mut self) -> Option<Result<()>> {
        if !self.handle.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
            return None;
        }
        Some(self.wait())
    }

    /// Finish any pending write before the final close snapshot.
    ///
    /// # Errors
    /// The worker's capture/write error, or a worker panic.
    pub fn wait(&mut self) -> Result<()> {
        match self.handle.take() {
            Some(handle) => handle.join().map_err(|_| Error::Io("The session writer stopped unexpectedly".into()))?,
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot { session: super::super::Session::default(), protected: Vec::new() }
    }

    #[test]
    fn writer_is_single_flight_and_retries_a_failed_ticket() {
        let root = std::env::temp_dir().join(format!("notepp-writer-{}-{}", std::process::id(), super::super::ticket()));
        let path = root.join("session.json");
        std::fs::create_dir_all(&path).unwrap();
        let ticket = super::super::ticket();
        let mut writer = Writer::default();
        writer.start(snapshot(), path.clone(), ticket).unwrap();
        assert!(writer.busy());
        assert!(writer.start(snapshot(), path.clone(), super::super::ticket()).is_err());
        assert!(writer.wait().is_err());
        assert!(!writer.busy());
        std::fs::remove_dir(&path).unwrap();
        writer.start(snapshot(), path.clone(), ticket).unwrap();
        writer.wait().unwrap();
        assert!(super::super::Session::load(&path).unwrap().is_some());
        std::fs::remove_dir_all(root).unwrap();
    }
}
