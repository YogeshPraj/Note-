//! The command line: `--new-instance`, `--tray`, `--` and files.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Start without sharing the running instance's session or inbox (View > Open in New Instance).
pub(crate) const NEW_INSTANCE_FLAG: &str = "--new-instance";
/// Start hidden in the system tray (what the start-with-system entry passes).
pub(crate) const TRAY_FLAG: &str = "--tray";

/// What the program was asked to do at launch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LaunchArgs {
    pub files: Vec<PathBuf>,
    pub new_instance: bool,
    pub tray: bool,
}

impl LaunchArgs {
    /// Parse the arguments after the program name. Everything that is not a known flag is a file, so a file called
    /// `--tray` is reachable after `--`. File names that are not valid Unicode are kept exactly.
    pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Self {
        let mut parsed = Self::default();
        let mut options_ended = false;
        for arg in args {
            if options_ended {
                parsed.files.push(PathBuf::from(arg));
            } else if arg == "--" {
                options_ended = true;
            } else if arg == NEW_INSTANCE_FLAG {
                parsed.new_instance = true;
            } else if arg == TRAY_FLAG {
                parsed.tray = true;
            } else {
                parsed.files.push(PathBuf::from(arg));
            }
        }
        parsed
    }

    /// Make every relative file absolute against cwd (the sender's directory) by joining only: the exact spelling is kept and no
    /// file has to exist.
    pub fn resolved_against(mut self, cwd: &Path) -> Self {
        for file in &mut self.files {
            if !file.is_absolute() {
                *file = cwd.join(&*file);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> LaunchArgs {
        LaunchArgs::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn flags_and_files_are_separated_in_any_order() {
        let args = parse(&["a.txt", "--tray", "b c.txt", "--new-instance"]);
        assert_eq!(args, LaunchArgs { files: vec!["a.txt".into(), "b c.txt".into()], new_instance: true, tray: true });
        assert_eq!(parse(&[]), LaunchArgs::default());
    }

    #[test]
    fn double_dash_makes_flag_like_names_files() {
        let args = parse(&["--", "--tray", "--new-instance"]);
        assert_eq!(args.files, [PathBuf::from("--tray"), PathBuf::from("--new-instance")]);
        assert!(!args.tray && !args.new_instance);
    }

    #[test]
    fn relative_files_join_the_senders_directory_and_absolute_ones_stay() {
        let cwd = std::env::temp_dir().join("work \u{e9}\u{4e2d} dir");
        let absolute = cwd.join("keep.txt");
        let args = LaunchArgs { files: vec!["new \u{e9}.txt".into(), "..\\up.txt".into(), absolute.clone()], ..LaunchArgs::default() }.resolved_against(&cwd);
        assert_eq!(args.files, [cwd.join("new \u{e9}.txt"), cwd.join("..\\up.txt"), absolute]);
    }

    // Windows names are UTF-16 and can hold unpaired surrogates; Unix names are bytes and need no such test.
    #[cfg(windows)]
    #[test]
    fn non_unicode_names_survive() {
        use std::os::windows::ffi::OsStringExt;
        let odd = OsString::from_wide(&[0x61, 0xD800, 0x62]);
        assert_eq!(LaunchArgs::parse([odd.clone()]).files, [PathBuf::from(odd)]);
    }
}
