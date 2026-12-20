//! The start-with-the-system entry as a file, for macOS (a launch agent) and Linux (an XDG autostart entry). The entry
//! holds the same command line Windows keeps in its Run key, so [`super::super::launch::autostart`] compares and
//! rewrites it the same way. Pure text work, compiled everywhere so that its tests run on every system.

use std::path::{Path, PathBuf};

/// Characters a desktop entry's `Exec` key would treat specially inside quotes; a path holding one is refused.
const EXEC_SPECIAL: [char; 4] = ['\\', '$', '`', '"'];

/// Which kind of entry the system reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    LaunchAgent,
    Desktop,
}

/// The entry's file name for `name`: letters and digits kept, anything else turned into `-`.
fn slug(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}

/// Where the entry for `name` lives: `~/Library/LaunchAgents/com.notepp.<slug>.plist` or
/// `<config>/autostart/notepp-<slug>.desktop`, `config` being `$XDG_CONFIG_HOME` or `~/.config`.
pub(crate) fn path(kind: Kind, home: &Path, xdg_config: Option<&Path>, name: &str) -> PathBuf {
    match kind {
        Kind::LaunchAgent => home.join("Library").join("LaunchAgents").join(format!("com.notepp.{}.plist", slug(name))),
        Kind::Desktop => xdg_config.map_or_else(|| home.join(".config"), Path::to_path_buf).join("autostart").join(format!("notepp-{}.desktop", slug(name))),
    }
}

/// The program and its arguments in a `"<program>" <args>` command line. None when it is not in that form.
fn split(value: &str) -> Option<(&str, Vec<&str>)> {
    let rest = value.strip_prefix('"')?;
    let (program, args) = rest.split_once('"')?;
    Some((program, args.split_whitespace().collect()))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The file text for the command line `value`. None when `value` cannot be written safely.
pub(crate) fn render(kind: Kind, name: &str, value: &str) -> Option<String> {
    let (program, args) = split(value)?;
    match kind {
        Kind::LaunchAgent => {
            let strings = std::iter::once(program).chain(args).fold(String::new(), |mut out, a| {
                out.push_str("    <string>");
                out.push_str(&xml_escape(a));
                out.push_str("</string>\n");
                out
            });
            Some(format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>com.notepp.{}</string>\n  <key>ProgramArguments</key>\n  <array>\n{strings}  </array>\n\
                 <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n",
                slug(name)
            ))
        }
        Kind::Desktop => {
            if program.contains(EXEC_SPECIAL) || args.iter().any(|a| a.contains(EXEC_SPECIAL)) {
                return None;
            }
            Some(format!("[Desktop Entry]\nType=Application\nName={name}\nExec={value}\nX-GNOME-Autostart-enabled=true\n"))
        }
    }
}

/// The command line an entry's text holds, in the `"<program>" <args>` form [`render`] took.
pub(crate) fn parse(kind: Kind, text: &str) -> Option<String> {
    match kind {
        Kind::Desktop => text.lines().find_map(|l| l.strip_prefix("Exec=")).map(str::to_owned),
        Kind::LaunchAgent => {
            let array = text.split_once("<key>ProgramArguments</key>")?.1.split_once("<array>")?.1.split_once("</array>")?.0;
            let mut args = array.split("<string>").skip(1).filter_map(|s| s.split_once("</string>")).map(|(a, _)| xml_unescape(a));
            let program = args.next()?;
            Some(std::iter::once(format!("\"{program}\"")).chain(args).collect::<Vec<_>>().join(" "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUE: &str = "\"/Applications/Note++ GPUI.app/Contents/MacOS/notepp-gpui\" --tray";

    #[test]
    fn each_system_reads_back_the_command_line_it_was_given() {
        for kind in [Kind::LaunchAgent, Kind::Desktop] {
            let text = render(kind, "Note++ GPUI", VALUE).unwrap();
            assert_eq!(parse(kind, &text).as_deref(), Some(VALUE), "{text}");
        }
    }

    #[test]
    fn the_entry_lives_where_the_system_looks() {
        let home = Path::new("/home/u");
        assert_eq!(path(Kind::Desktop, home, None, "Note++ GPUI"), home.join(".config").join("autostart").join("notepp-note---gpui.desktop"));
        let xdg = Path::new("/x");
        assert_eq!(path(Kind::Desktop, home, Some(xdg), "a"), xdg.join("autostart").join("notepp-a.desktop"));
        assert_eq!(path(Kind::LaunchAgent, home, None, "a"), home.join("Library").join("LaunchAgents").join("com.notepp.a.plist"));
    }

    #[test]
    fn unsafe_paths_and_odd_values_are_refused_and_xml_is_escaped() {
        assert_eq!(render(Kind::Desktop, "a", "\"/tmp/$HOME/x\" --tray"), None);
        assert_eq!(render(Kind::Desktop, "a", "no quotes"), None);
        let text = render(Kind::LaunchAgent, "a", "\"/a&b<c\" --tray").unwrap();
        assert!(text.contains("<string>/a&amp;b&lt;c</string>"), "{text}");
        assert_eq!(parse(Kind::LaunchAgent, &text).as_deref(), Some("\"/a&b<c\" --tray"));
    }
}
