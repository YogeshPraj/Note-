//! Handing files to the running instance and receiving them. Requests are the core's versioned, atomically published
//! JSON files in `<profile>/inbox`; a failed publish is retried only when the user says so.

use std::io;
use std::path::{Path, PathBuf};

use notepp_core::handoff::{Receiver, publish};

use super::LaunchError;

/// Where a second launch leaves the files for the running instance.
pub(crate) fn inbox_dir(profile: &Path) -> PathBuf {
    profile.join("inbox")
}

/// Publish `files` for the running instance. `retry` is asked after each failure and says whether to try again.
///
/// # Errors
/// Publishing failed and `retry` declined; the complete `.part` request (if any) stays in the inbox.
pub(crate) fn forward(inbox: &Path, files: &[PathBuf], mut retry: impl FnMut(&io::Error) -> bool) -> Result<(), LaunchError> {
    loop {
        match publish(inbox, files) {
            Ok(_) => return Ok(()),
            Err(error) if retry(&error) => {}
            Err(error) => return Err(LaunchError::Handoff(error)),
        }
    }
}

/// What one look into the inbox found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Delivery {
    /// One entry per request; an empty list means "just bring the window forward".
    pub requests: Vec<Vec<PathBuf>>,
    /// A problem not reported before; each distinct problem is reported once and cleared when the inbox reads cleanly.
    pub problem: Option<String>,
}

/// The running instance's side of the hand-off.
#[derive(Debug, Default)]
pub(crate) struct Inbox {
    receiver: Receiver,
    reported: Option<String>,
}

impl Inbox {
    /// Read the complete requests in `dir`. Call from the interface's timer; requests are acknowledged after delivery.
    pub fn poll(&mut self, dir: &Path) -> Delivery {
        let mut requests = Vec::new();
        let result = self.receiver.poll(dir, |files| requests.push(files.to_vec()));
        let problem = match result {
            Ok(()) => {
                self.reported = None;
                None
            }
            Err(error) => {
                let message = error.to_string();
                let fresh = self.reported.as_ref() != Some(&message);
                self.reported = Some(message.clone());
                fresh.then_some(message)
            }
        };
        Delivery { requests, problem }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("notepp-launch-{name}-{}-{}", std::process::id(), notepp_core::session::ticket()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn forwarded_files_arrive_once_in_order() {
        let dir = scratch("deliver");
        let inbox = inbox_dir(&dir);
        let (a, b) = (dir.join("one.txt"), dir.join("two \u{e9}.txt"));
        forward(&inbox, std::slice::from_ref(&a), |_| false).unwrap();
        forward(&inbox, std::slice::from_ref(&b), |_| false).unwrap();
        let mut receiver = Inbox::default();
        let first = receiver.poll(&inbox);
        assert_eq!(first.requests, [vec![a], vec![b]]);
        assert!(first.problem.is_none());
        assert_eq!(receiver.poll(&inbox).requests.len(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failures_ask_for_a_retry_and_succeed_when_the_cause_is_gone() {
        let dir = scratch("retry");
        let blocked = dir.join("inbox");
        std::fs::write(&blocked, b"a file where the inbox should be").unwrap();
        let mut asked = 0;
        let result = forward(&blocked, &[], |_| {
            asked += 1;
            if asked == 2 {
                std::fs::remove_file(&blocked).unwrap();
            }
            true
        });
        assert!(result.is_ok());
        assert_eq!(asked, 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn declining_the_retry_reports_the_error_and_a_problem_is_reported_once() {
        let dir = scratch("decline");
        let blocked = dir.join("inbox");
        std::fs::write(&blocked, b"x").unwrap();
        assert!(matches!(forward(&blocked, &[], |_| false), Err(LaunchError::Handoff(_))));
        std::fs::remove_file(&blocked).unwrap();
        let inbox = dir.join("real");
        std::fs::create_dir(&inbox).unwrap();
        std::fs::write(inbox.join("broken.json"), b"{bad").unwrap();
        let mut receiver = Inbox::default();
        assert!(receiver.poll(&inbox).problem.is_some());
        std::fs::write(inbox.join("broken2.json"), b"{bad").unwrap();
        let second = receiver.poll(&inbox);
        assert_eq!(second.requests.len(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
