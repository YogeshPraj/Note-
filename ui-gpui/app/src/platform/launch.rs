//! Startup and system launch: command line, the single-instance claim with a versioned file hand-off, a second copy
//! and the per-user start-with-system entry. Nothing here touches the real profile, registry or network until called.
//!
//! Startup order for `main`: parse, [`begin`], then (when [`Launch::Run`]) open the window and poll the inbox.

mod args;
mod autostart;
mod handoff;
mod instance;
mod private;
mod spawn;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::platform::native::NativeError;

pub(crate) use args::LaunchArgs;
pub(crate) use autostart::{DEFAULT_ENTRY, sync_current};
pub(crate) use handoff::{Inbox, forward, inbox_dir};
pub(crate) use instance::{PrimaryGuard, Role, claim};
pub(crate) use private::{PrivateDir, adopt, recoverable};
pub(crate) use spawn::spawn_new_instance;

/// Why launching, handing off or the start-with-system entry failed.
#[derive(Debug)]
pub(crate) enum LaunchError {
    Native(NativeError),
    /// The file-open request could not be published; any complete `.part` stays in the inbox.
    Handoff(io::Error),
    Executable(io::Error),
    /// The working directory is unknown, so relative file names cannot be made absolute.
    CurrentDir(io::Error),
    Spawn(io::Error),
    /// The program's path cannot be stored in a Run entry.
    InvalidExecutablePath(PathBuf),
    /// The entry name belongs to the shipping wx build.
    ReservedEntry(String),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native(error) => write!(f, "{error}"),
            Self::Handoff(error) => write!(f, "The file-open request could not be sent to the running window: {error}"),
            Self::CurrentDir(error) => write!(f, "The current folder is unknown, so relative file names cannot be opened: {error}"),
            Self::Executable(error) => write!(f, "The program's own path is unknown: {error}"),
            Self::Spawn(error) => write!(f, "The new instance could not start: {error}"),
            Self::InvalidExecutablePath(path) => write!(f, "{} cannot be used in a start-up entry", path.display()),
            Self::ReservedEntry(name) => write!(f, "The start-up entry {name} belongs to another build of Note++ and is left alone"),
        }
    }
}

impl std::error::Error for LaunchError {}

impl From<NativeError> for LaunchError {
    fn from(error: NativeError) -> Self {
        Self::Native(error)
    }
}

/// The decision for this process.
#[derive(Debug)]
pub(crate) enum Launch {
    /// Run the application; keep the value alive until it ends.
    Run(Running),
    /// The files went to the running instance; exit successfully without opening a window.
    HandedOff,
}

/// This process is the application.
#[derive(Debug)]
pub(crate) struct Running {
    pub args: LaunchArgs,
    /// Where to poll for hand-offs from later launches ([`Inbox::poll`]).
    pub inbox: PathBuf,
    /// Where this instance keeps its session, checkpoints and browser state: the profile itself for the first instance,
    /// a private folder under <profile>/instances for a --new-instance. Preferences stay in the shared profile.
    pub session_dir: PathBuf,
    _guard: PrimaryGuard,
    _private: Option<PrivateDir>,
}

/// Claim the profile or hand the files to its running instance. `profile` is the profile chosen for this run (the
/// packaged per-user profile, or the review profile), never a fixed path. `retry` is asked after a failed hand-off
/// and says whether to try again (for example by showing a Retry/Cancel box).
///
/// Relative files are made absolute against this process's folder before anything is published or opened.
///
/// # Errors
/// The claim failed, the current folder is unknown, or the hand-off failed and `retry` declined.
pub(crate) fn begin(args: LaunchArgs, profile: &Path, retry: impl FnMut(&io::Error) -> bool) -> Result<Launch, LaunchError> {
    if args.new_instance {
        // A standalone instance neither restores nor overwrites the saved session.
        notepp_core::session::set_standalone();
    }
    start(args, profile, retry)
}

/// [`begin`] without the process-wide standalone switch.
fn start(mut args: LaunchArgs, profile: &Path, retry: impl FnMut(&io::Error) -> bool) -> Result<Launch, LaunchError> {
    if args.files.iter().any(|file| !file.is_absolute()) {
        let cwd = std::env::current_dir().map_err(LaunchError::CurrentDir)?;
        args = args.resolved_against(&cwd);
    }
    let inbox = inbox_dir(profile);
    match claim(profile, &args)? {
        Role::Primary(guard) => {
            let private = if args.new_instance { Some(private::create(profile)?) } else { None };
            let session_dir = private.as_ref().map_or_else(|| profile.to_path_buf(), |p| p.dir.clone());
            Ok(Launch::Run(Running { args, inbox, session_dir, _guard: guard, _private: private }))
        }
        Role::Secondary => {
            forward(&inbox, &args.files, retry)?;
            Ok(Launch::HandedOff)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_launch_runs_and_the_second_hands_its_files_over() {
        let profile = std::env::temp_dir().join(format!("notepp-launch-begin-{}", std::process::id()));
        let first = begin(LaunchArgs::default(), &profile, |_| false).unwrap();
        let Launch::Run(running) = first else { panic!("first launch must run") };
        let file = profile.join("note.txt");
        let second = begin(LaunchArgs { files: vec![file.clone()], ..LaunchArgs::default() }, &profile, |_| false).unwrap();
        assert!(matches!(second, Launch::HandedOff));
        let delivery = Inbox::default().poll(&running.inbox);
        assert_eq!(delivery.requests, [vec![file]]);
        std::fs::remove_dir_all(profile).unwrap();
    }

    fn running(launch: Launch) -> Running {
        match launch {
            Launch::Run(running) => running,
            Launch::HandedOff => unreachable!("a claim was expected"),
        }
    }

    #[test]
    fn a_held_primary_and_two_children_keep_their_session_and_browser_folders_apart() {
        let profile = std::env::temp_dir().join(format!("notepp-launch-children-{}", std::process::id()));
        let child_args = || LaunchArgs { new_instance: true, ..LaunchArgs::default() };
        let primary = running(start(LaunchArgs::default(), &profile, |_| false).unwrap());
        let first = running(start(child_args(), &profile, |_| false).unwrap());
        let second = running(start(child_args(), &profile, |_| false).unwrap());
        assert_eq!(primary.session_dir, profile);
        let dirs = [first.session_dir.clone(), second.session_dir.clone()];
        assert_ne!(dirs[0], dirs[1]);
        for dir in &dirs {
            assert_eq!(dir.parent(), Some(profile.join("instances").as_path()));
            std::fs::write(dir.join("gpui-session.json"), b"{}").unwrap();
        }
        assert!(!profile.join("gpui-session.json").exists(), "a child never writes the primary's session");
        assert!(recoverable(&profile).unwrap().is_empty(), "live children are not offered for recovery");
        assert!(matches!(start(LaunchArgs::default(), &profile, |_| false).unwrap(), Launch::HandedOff), "the held primary still owns the profile");
        drop(first);
        assert_eq!(recoverable(&profile).unwrap(), [dirs[0].clone()], "only the closed child's folder is recoverable");
        assert!(adopt(&dirs[0]).unwrap().is_some());
        drop((primary, second));
        std::fs::remove_dir_all(profile).unwrap();
    }
}
