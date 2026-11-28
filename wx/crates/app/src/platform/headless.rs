//! An installed Chromium browser, used with a private profile only for selectable-text PDF exports.

use std::path::PathBuf;
use std::process::Command;

pub(crate) fn browser() -> Option<Command> {
    candidates().into_iter().find(|p| p.is_file()).map(|path| {
        let command = Command::new(path);
        #[cfg(windows)]
        let command = {
            use std::os::windows::process::CommandExt;
            let mut command = command;
            command.creation_flags(0x0800_0000);
            command
        };
        command
    })
}

fn candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut paths = Vec::new();
        for relative in [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"] {
            for variable in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
                if let Some(root) = std::env::var_os(variable) {
                    paths.push(PathBuf::from(root).join(relative));
                }
            }
        }
        paths
    }
    #[cfg(target_os = "macos")]
    {
        vec![
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
            PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
            PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
        ]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .flat_map(|dir| ["chromium", "chromium-browser", "google-chrome", "microsoft-edge"].map(|exe| dir.join(exe)))
            .collect()
    }
}
