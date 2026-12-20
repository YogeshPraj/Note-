//! Durable second-instance requests. Only complete publications are read; failed reads are retained for retry.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    version: u8,
    files: Vec<PathBuf>,
}

/// Publish without exposing a partial request to the receiver.
///
/// # Errors
/// Creating the inbox, serializing, writing or publishing the request failed. Any complete `.part` remains recoverable.
pub fn publish(dir: &Path, files: &[PathBuf]) -> io::Result<PathBuf> {
    publish_with(dir, files, crate::files::atomic_write, |from, to| std::fs::rename(from, to))
}

fn publish_with(
    dir: &Path,
    files: &[PathBuf],
    write: impl FnOnce(&Path, &[u8]) -> io::Result<()>,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let files = files
        .iter()
        .map(|f| std::fs::canonicalize(f).or_else(|_| if f.is_absolute() { Ok(f.clone()) } else { std::env::current_dir().map(|dir| dir.join(f)) }))
        .collect::<io::Result<Vec<_>>>()?;
    let bytes = serde_json::to_vec(&Request { version: 1, files }).map_err(io::Error::other)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let name = format!("{stamp}-{}-{}", std::process::id(), crate::session::ticket());
    let (part, ready) = (dir.join(format!("{name}.part")), dir.join(format!("{name}.json")));
    write(&part, &bytes)?;
    rename(&part, &ready).map_err(|e| io::Error::new(e.kind(), format!("Cannot publish {} (retained for recovery): {e}", part.display())))?;
    Ok(ready)
}

fn read(path: &Path) -> io::Result<Vec<PathBuf>> {
    let text = std::fs::read_to_string(path)?;
    if path.extension().is_some_and(|e| e == "txt") {
        return Ok(text.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect());
    }
    let request: Request = serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if request.version != 1 || request.files.iter().any(|p| !p.is_absolute()) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Unsupported or malformed file-open request"));
    }
    Ok(request.files)
}

#[derive(Debug, Default)]
pub struct Receiver {
    /// Completed requests awaiting a successful deletion must not be delivered twice.
    completed: HashSet<PathBuf>,
}

impl Receiver {
    /// Deliver readable requests and acknowledge only after processing returns.
    /// Unreadable requests are retried; malformed ones are preserved with an `.invalid` suffix.
    ///
    /// # Errors
    /// Inbox enumeration, request reading, quarantine or acknowledgment failed; failed requests are never silently removed.
    pub fn poll(&mut self, dir: &Path, mut process: impl FnMut(&[PathBuf])) -> io::Result<()> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let mut paths = entries.map(|e| e.map(|e| e.path())).collect::<io::Result<Vec<_>>>()?;
        paths.sort();
        let mut failure = None;
        for path in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "json" || e == "txt")) {
            if let Err(e) = self.deliver(&path, &mut process) {
                failure = Some(io::Error::new(e.kind(), format!("File-open request {}: {e}", path.display())));
            }
        }
        match failure {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn deliver(&mut self, path: &Path, process: &mut impl FnMut(&[PathBuf])) -> io::Result<()> {
        if !self.completed.contains(path) {
            let files = match read(path) {
                Ok(files) => files,
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    let quarantine = path.with_extension(format!("invalid.{}", crate::session::ticket()));
                    std::fs::rename(path, &quarantine)?;
                    return Err(io::Error::new(e.kind(), format!("{e}. Original retained at {}", quarantine.display())));
                }
                Err(e) => return Err(e),
            };
            process(&files);
            self.completed.insert(path.into());
        }
        std::fs::remove_file(path)?;
        self.completed.remove(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!("notepp-handoff-{}-{}", std::process::id(), crate::session::ticket()));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn publication_and_acknowledgment_preserve_unicode_and_empty_restore_requests() {
        let dir = directory();
        let file = dir.join("notes with spaces \u{65e5}.txt");
        let request = publish(&dir, std::slice::from_ref(&file)).unwrap();
        let mut receiver = Receiver::default();
        receiver.poll(&dir, |paths| assert_eq!(paths, std::slice::from_ref(&file))).unwrap();
        assert!(!request.exists());
        publish(&dir, &[]).unwrap();
        let mut restore = false;
        receiver
            .poll(&dir, |paths| {
                assert!(paths.is_empty());
                restore = true;
            })
            .unwrap();
        assert!(restore);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_publication_and_reads_are_visible_and_retryable() {
        let dir = directory();
        let blocked = dir.join("not-a-directory");
        std::fs::write(&blocked, b"keep").unwrap();
        assert!(publish(&blocked, &[]).is_err());
        let unreadable = dir.join("request.json");
        std::fs::create_dir(&unreadable).unwrap();
        let mut receiver = Receiver::default();
        assert!(receiver.poll(&dir, |_| panic!("unreadable request delivered")).is_err());
        assert!(unreadable.exists());
        std::fs::remove_dir(&unreadable).unwrap();
        std::fs::write(&unreadable, br#"{"version":1,"files":[]}"#).unwrap();
        let mut deliveries = 0;
        receiver.poll(&dir, |_| deliveries += 1).unwrap();
        assert_eq!(deliveries, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_failure_is_reported_and_failed_rename_retains_the_complete_request() {
        let dir = directory();
        let failure = || io::Error::new(io::ErrorKind::PermissionDenied, "injected publication failure");
        assert!(publish_with(&dir, &[], |_, _| Err(failure()), |_, _| panic!("rename after failed write")).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert!(publish_with(&dir, &[], crate::files::atomic_write, |_, _| Err(failure())).is_err());
        let retained: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].extension().unwrap(), "part");
        let request: Request = serde_json::from_slice(&std::fs::read(&retained[0]).unwrap()).unwrap();
        assert_eq!(request.version, 1);
        let mut receiver = Receiver::default();
        receiver.poll(&dir, |_| panic!("incomplete publication delivered")).unwrap();
        std::fs::rename(&retained[0], retained[0].with_extension("json")).unwrap();
        let mut delivered = false;
        receiver.poll(&dir, |_| delivered = true).unwrap();
        assert!(delivered);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_requests_are_preserved_and_failed_acknowledgments_do_not_redeliver() {
        let dir = directory();
        let request = publish(&dir, &[]).unwrap();
        let mut receiver = Receiver::default();
        receiver
            .poll(&dir, |_| {
                std::fs::remove_file(&request).unwrap();
                std::fs::create_dir(&request).unwrap();
            })
            .unwrap_err();
        std::fs::remove_dir(&request).unwrap();
        std::fs::write(&request, b"already processed").unwrap();
        receiver.poll(&dir, |_| panic!("duplicate delivery")).unwrap();
        std::fs::write(dir.join("broken.json"), b"{bad").unwrap();
        assert!(receiver.poll(&dir, |_| panic!("malformed request delivered")).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
