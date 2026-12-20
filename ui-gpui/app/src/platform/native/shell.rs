//! File-manager integration: reveal in Explorer, a terminal in a folder and the Recycle Bin.
//!
//! Programs are named by full system paths. File names travel as data (an environment variable for the Recycle Bin
//! script, one raw argument for Explorer), never as code. These calls block until the program starts or finishes; run
//! [`recycle`] off the UI thread.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use notepp_core::files::system_program;

use super::NativeError;

const CREATE_NEW_CONSOLE: u32 = 0x10;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RECYCLE_VAR: &str = "NOTEPP_RECYCLE_PATH";
const RECYCLE_SCRIPT: &str = "Add-Type -AssemblyName Microsoft.VisualBasic; \
    [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($env:NOTEPP_RECYCLE_PATH, 'OnlyErrorDialogs', 'SendToRecycleBin')";

/// Show `path` selected in Explorer.
///
/// # Errors
/// The path does not exist or Explorer could not start.
pub(crate) fn reveal(path: &Path) -> Result<(), NativeError> {
    if std::fs::symlink_metadata(path).is_err() {
        return Err(NativeError::InvalidInput("the file to reveal does not exist"));
    }
    // Explorer wants `/select,"path"` as one argument with its own quotes.
    Command::new(system_program("explorer.exe")).raw_arg(format!("/select,\"{}\"", path.display())).spawn()?;
    Ok(())
}

/// Open a console window, in `dir` when given.
///
/// # Errors
/// `dir` is not a folder or the console could not start.
pub(crate) fn open_terminal(dir: Option<&Path>) -> Result<(), NativeError> {
    let mut command = Command::new(system_program("System32\\cmd.exe"));
    command.arg("/K");
    if let Some(dir) = dir {
        if !dir.is_dir() {
            return Err(NativeError::InvalidInput("the terminal folder does not exist"));
        }
        command.current_dir(dir);
    }
    command.creation_flags(CREATE_NEW_CONSOLE).spawn()?;
    Ok(())
}

/// Open a file or an address with its default program. The target is one argument, never parsed as a command line.
///
/// # Errors
/// The handler could not start.
pub(crate) fn open_default(target: &str) -> Result<(), NativeError> {
    Command::new(system_program("System32\\rundll32.exe")).arg("url.dll,FileProtocolHandler").arg(target).spawn()?;
    Ok(())
}

/// Move an existing file to the Recycle Bin with the shell's own "send to Recycle Bin".
///
/// # Errors
/// The path is relative or missing, PowerShell could not run, or the shell refused (its message is kept).
pub(crate) fn recycle(path: &Path) -> Result<(), NativeError> {
    if !path.is_absolute() || std::fs::symlink_metadata(path).is_err() {
        return Err(NativeError::InvalidInput("only an existing absolute path can be recycled"));
    }
    let output = Command::new(system_program("System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", RECYCLE_SCRIPT])
        .env(RECYCLE_VAR, path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if output.status.success() { Ok(()) } else { Err(NativeError::Io(std::io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_targets_are_refused_before_anything_runs() {
        assert!(matches!(reveal(Path::new("Z:\\no\\such\\file")), Err(NativeError::InvalidInput(_))));
        assert!(matches!(open_terminal(Some(Path::new("Z:\\no\\such\\folder"))), Err(NativeError::InvalidInput(_))));
        assert!(matches!(recycle(Path::new("relative.txt")), Err(NativeError::InvalidInput(_))));
        assert!(matches!(recycle(Path::new("Z:\\no\\such\\file")), Err(NativeError::InvalidInput(_))));
    }
}
