//! Registered command actions and the shared key-map translation for GPUI.
use gpui_kit::{Action, App, KeyBinding};
use notepp_core::shortcuts;

#[derive(Action, Clone, Debug, PartialEq)]
#[action(no_json)]
pub(crate) struct CoreCommand(pub(crate) usize);

pub(crate) fn replace_bindings(cx: &mut App, bindings: Vec<KeyBinding>) {
    let retained = cx.key_bindings().borrow().bindings().filter(|binding| !binding.action().as_any().is::<CoreCommand>()).cloned().collect::<Vec<_>>();
    cx.clear_key_bindings();
    cx.bind_keys(retained.into_iter().chain(bindings));
}

/// GPUI reads a numpad digit as the digit, so Ctrl+Num 1 is Ctrl+1: a numpad chord whose digit chord another command
/// has does not work here.
pub(crate) fn shadowed(keys: &notepp_core::keymap::KeyMap, chord: shortcuts::Chord) -> bool {
    (0x60..=0x69).contains(&chord.vk) && keys.command_for(&shortcuts::Chord { vk: chord.vk - 0x30, ..chord }).is_some()
}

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

    #[gpui_kit::test]
    fn shortcut_changes_replace_old_commands_without_removing_control_bindings(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let controls = cx.key_bindings().borrow().bindings().count();
            let id = notepp_core::commands::ID_NEW;
            replace_bindings(cx, vec![KeyBinding::new("ctrl-n", CoreCommand(id), Some("NoteppApp"))]);
            replace_bindings(cx, vec![KeyBinding::new("ctrl-alt-n", CoreCommand(id), Some("NoteppApp"))]);
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            assert_eq!(keymap.bindings().count(), controls + 1);
            let action = CoreCommand(id);
            let bindings = keymap.bindings_for_action(&action).collect::<Vec<_>>();
            assert_eq!(bindings.len(), 1);
            assert_eq!(bindings[0].match_keystrokes(&[gpui_kit::Keystroke::parse("ctrl-n").unwrap()]), None);
            assert_eq!(bindings[0].match_keystrokes(&[gpui_kit::Keystroke::parse("ctrl-alt-n").unwrap()]), Some(false));
        });
    }
}
