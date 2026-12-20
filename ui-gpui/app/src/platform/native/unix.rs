//! macOS and Linux versions of the shell and start-up services, through each system's own commands and files:
//! `open` on macOS, `xdg-open`, `gio` and an XDG autostart entry on Linux. Every target is passed as one argument,
//! never through a shell.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::NativeError;
use super::autostart_file::{self as entry, Kind};

const MAC: bool = cfg!(target_os = "macos");

fn existing_absolute(path: &Path) -> Result<(), NativeError> {
    if path.is_absolute() && std::fs::symlink_metadata(path).is_ok() {
        Ok(())
    } else {
        Err(NativeError::InvalidInput("only an existing absolute path can be used"))
    }
}

/// Open a file or an address with its default program.
///
/// # Errors
/// The opener could not start.
pub(crate) fn open_default(target: &str) -> Result<(), NativeError> {
    Command::new(if MAC { "open" } else { "xdg-open" }).arg(target).spawn()?;
    Ok(())
}

/// Show `path` in the file manager: selected on macOS, its folder opened on Linux.
///
/// # Errors
/// The path is not an existing absolute path, or the file manager could not start.
pub(crate) fn reveal(path: &Path) -> Result<(), NativeError> {
    existing_absolute(path)?;
    if MAC {
        Command::new("open").arg("-R").arg(path).spawn()?;
    } else {
        let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        Command::new("xdg-open").arg(folder).spawn()?;
    }
    Ok(())
}

/// Open `path` with `program` (an application name on macOS, a command on Linux).
///
/// # Errors
/// The path is not an existing absolute path, or the program could not start.
pub(crate) fn open_with(program: &str, path: &Path) -> Result<(), NativeError> {
    existing_absolute(path)?;
    if MAC {
        Command::new("open").arg("-a").arg(program).arg(path).spawn()?;
    } else {
        Command::new(program).arg(path).spawn()?;
    }
    Ok(())
}

/// Open a terminal, in `dir` when given.
///
/// # Errors
/// The folder does not exist, or no terminal could start.
pub(crate) fn open_terminal(dir: Option<&Path>) -> Result<(), NativeError> {
    if let Some(dir) = dir
        && !dir.is_dir()
    {
        return Err(NativeError::InvalidInput("the terminal folder does not exist"));
    }
    if MAC {
        let mut command = Command::new("open");
        command.args(["-a", "Terminal"]);
        if let Some(dir) = dir {
            command.arg(dir);
        }
        command.spawn()?;
    } else {
        // Debian's alternatives name; the desktop's own terminal otherwise.
        let mut command = Command::new("x-terminal-emulator");
        if let Some(dir) = dir {
            command.current_dir(dir);
        }
        if command.spawn().is_err() {
            let mut fallback = Command::new("gnome-terminal");
            if let Some(dir) = dir {
                fallback.current_dir(dir);
            }
            fallback.spawn()?;
        }
    }
    Ok(())
}

/// Move an existing file to the Trash: Finder's on macOS, `gio trash` (the desktop's) on Linux.
///
/// # Errors
/// The path is not an existing absolute path, the helper could not run, or it refused (its message is kept).
pub(crate) fn recycle(path: &Path) -> Result<(), NativeError> {
    existing_absolute(path)?;
    let output = if MAC {
        // The path travels in the environment, so no quoting of it inside the script is needed.
        Command::new("osascript")
            .args(["-e", "tell application \"Finder\" to delete (POSIX file (system attribute \"NOTEPP_RECYCLE\") as alias)"])
            .env("NOTEPP_RECYCLE", path)
            .output()?
    } else {
        Command::new("gio").args(["trash", "--"]).arg(path).output()?
    };
    if output.status.success() { Ok(()) } else { Err(NativeError::Io(std::io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()))) }
}

/// Ask Retry or Cancel in the system's own dialog: `osascript` on macOS, `zenity` on Linux. True for Retry.
///
/// # Errors
/// The dialog program is missing or could not run.
pub(crate) fn ask_retry(title: &str, text: &str) -> Result<bool, NativeError> {
    let status = if MAC {
        // The texts travel in the environment, so no quoting of them inside the script is needed.
        Command::new("osascript")
            .args(["-e", "display dialog (system attribute \"NOTEPP_TEXT\") with title (system attribute \"NOTEPP_TITLE\") buttons {\"Cancel\", \"Retry\"} default button \"Retry\""])
            .env("NOTEPP_TEXT", text)
            .env("NOTEPP_TITLE", title)
            .status()?
    } else {
        Command::new("zenity").args(["--question", "--ok-label=Retry", "--cancel-label=Cancel", "--title"]).arg(title).arg("--text").arg(text).status()?
    };
    // Both answer Cancel (or a closed dialog) with a non-zero exit.
    Ok(status.success())
}

/// The local date and time from the system's `date`, which knows the time zone. None when it cannot run.
pub(crate) fn local_time() -> Option<notepp_core::edit::DateTime> {
    let output = Command::new("date").arg("+%Y %m %d %w %H %M %S").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let n: Vec<u32> = text.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
    let [year, month, day, weekday, hour, minute, second] = n[..] else { return None };
    Some(notepp_core::edit::DateTime { year: i32::try_from(year).ok()?, month, day, weekday, hour, minute, second })
}

fn entry_file(name: &str) -> Result<(Kind, PathBuf), NativeError> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).ok_or(NativeError::InvalidInput("the home folder is unknown"))?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let kind = if MAC { Kind::LaunchAgent } else { Kind::Desktop };
    Ok((kind, entry::path(kind, &home, xdg.as_deref(), name)))
}

/// The command line of the start-up entry `name`, if there is one.
///
/// # Errors
/// The entry exists but cannot be read.
pub(crate) fn read_run_value(name: &str) -> Result<Option<String>, NativeError> {
    let (kind, path) = entry_file(name)?;
    match std::fs::read_to_string(&path) {
        // An entry in a form this program did not write is reported as empty, so the next sync rewrites it.
        Ok(text) => Ok(Some(entry::parse(kind, &text).unwrap_or_default())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Write the start-up entry `name` for the command line `value`, replacing the file in one step.
///
/// # Errors
/// The command line cannot be written safely, or the file cannot be written.
pub(crate) fn write_run_value(name: &str, value: &str) -> Result<(), NativeError> {
    let (kind, path) = entry_file(name)?;
    let text = entry::render(kind, name, value).ok_or(NativeError::InvalidInput("the program's path cannot be written in a start-up entry"))?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension("partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, &path)?;
    Ok(())
}

/// Remove the start-up entry `name`. False when there was none.
///
/// # Errors
/// The entry exists but cannot be removed.
pub(crate) fn delete_run_value(name: &str) -> Result<bool, NativeError> {
    let (_, path) = entry_file(name)?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}
