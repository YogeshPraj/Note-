//! Registered command actions and the shared key-map translation for GPUI.
use gpui_kit::Action;
use notepp_core::shortcuts;

#[derive(Action, Clone, Debug, PartialEq)]
#[action(no_json)]
pub(crate) struct CoreCommand(pub(crate) usize);

pub(crate) fn kit_chord(chord: shortcuts::Chord) -> String {
    let plain = shortcuts::Chord { ctrl: false, alt: false, shift: false, ..chord };
    let key = shortcuts::format(&plain).to_ascii_lowercase();
    let key = match key.as_str() {
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "esc" => "escape",
        "del" => "delete",
        "ins" => "insert",
        "print screen" => "printscreen",
        other => other.strip_prefix("num ").unwrap_or(other),
    };
    let mut result = String::new();
    for (enabled, modifier) in [(chord.ctrl, "ctrl-"), (chord.alt, "alt-"), (chord.shift, "shift-")] {
        if enabled {
            result.push_str(modifier);
        }
    }
    result.push_str(key);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_shortcuts_parse_on_the_gpui_backend() {
        let keys = notepp_core::keymap::KeyMap::build(&[(notepp_core::commands::ID_NEW.to_string(), "Ctrl+Alt+Shift+PgDn".into())].into());
        assert_eq!(kit_chord(keys.chord(notepp_core::commands::ID_NEW).unwrap()), "ctrl-alt-shift-pagedown");
        for chord in notepp_core::registry::SPECS.iter().filter_map(|spec| keys.chord(spec.id)) {
            assert!(gpui_kit::Keystroke::parse_with_os(&kit_chord(chord), gpui_kit::OperatingSystem::Windows).is_ok());
        }
    }
}
