//! The capture commands' system-wide keys on macOS and Linux (`global-hotkey`). A key Note++ cannot name, or one another
//! program holds, is reported per slot, as on Windows.

use std::cell::RefCell;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use notepp_core::shortcuts::Chord;

use super::NativeError;
use super::portable::{Registration, SLOTS};

const LETTERS: [Code; 26] = [
    Code::KeyA,
    Code::KeyB,
    Code::KeyC,
    Code::KeyD,
    Code::KeyE,
    Code::KeyF,
    Code::KeyG,
    Code::KeyH,
    Code::KeyI,
    Code::KeyJ,
    Code::KeyK,
    Code::KeyL,
    Code::KeyM,
    Code::KeyN,
    Code::KeyO,
    Code::KeyP,
    Code::KeyQ,
    Code::KeyR,
    Code::KeyS,
    Code::KeyT,
    Code::KeyU,
    Code::KeyV,
    Code::KeyW,
    Code::KeyX,
    Code::KeyY,
    Code::KeyZ,
];
const DIGITS: [Code; 10] =
    [Code::Digit0, Code::Digit1, Code::Digit2, Code::Digit3, Code::Digit4, Code::Digit5, Code::Digit6, Code::Digit7, Code::Digit8, Code::Digit9];
const FUNCTIONS: [Code; 12] = [Code::F1, Code::F2, Code::F3, Code::F4, Code::F5, Code::F6, Code::F7, Code::F8, Code::F9, Code::F10, Code::F11, Code::F12];

/// The key of a Windows virtual-key code (the form shortcuts are stored in); None for keys not offered here.
fn code_of(vk: u16) -> Option<Code> {
    let index = |base: u16| vk.checked_sub(base).map(usize::from);
    match vk {
        0x41..=0x5A => LETTERS.get(index(0x41)?).copied(),
        0x30..=0x39 => DIGITS.get(index(0x30)?).copied(),
        0x70..=0x7B => FUNCTIONS.get(index(0x70)?).copied(),
        0x2C => Some(Code::PrintScreen),
        0x20 => Some(Code::Space),
        _ => None,
    }
}

fn hotkey_of(chord: Chord) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, chord.ctrl);
    mods.set(Modifiers::ALT, chord.alt);
    mods.set(Modifiers::SHIFT, chord.shift);
    Some(HotKey::new(Some(mods), code_of(chord.vk)?))
}

pub(crate) struct HotkeyService {
    manager: GlobalHotKeyManager,
    slots: RefCell<[Option<HotKey>; SLOTS]>,
}

impl std::fmt::Debug for HotkeyService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotkeyService").field("slots", &self.slots).finish_non_exhaustive()
    }
}

impl HotkeyService {
    /// # Errors
    /// The system offers no system-wide keys (on Linux: no X server).
    pub fn start() -> Result<Self, NativeError> {
        let manager = GlobalHotKeyManager::new().map_err(|e| NativeError::Io(std::io::Error::other(e.to_string())))?;
        Ok(Self { manager, slots: RefCell::new([None; SLOTS]) })
    }

    /// Register `chords`, replacing what was registered before. Each slot says how it went.
    ///
    /// # Errors
    /// Never: a slot that fails says so in its result.
    pub fn set(&self, chords: [Option<Chord>; SLOTS]) -> Result<[Registration; SLOTS], NativeError> {
        let mut slots = self.slots.borrow_mut();
        for old in slots.iter_mut().filter_map(Option::take) {
            // A key that cannot be released is replaced anyway; the next registration reports any conflict.
            drop(self.manager.unregister(old));
        }
        let mut results = [Registration::Unset; SLOTS];
        for (slot, chord) in chords.into_iter().enumerate() {
            let Some(chord) = chord else { continue };
            results[slot] = match hotkey_of(chord) {
                None => Registration::Rejected,
                Some(hotkey) => match self.manager.register(hotkey) {
                    Ok(()) => {
                        slots[slot] = Some(hotkey);
                        Registration::Registered
                    }
                    Err(_) => Registration::Conflict(0),
                },
            };
        }
        Ok(results)
    }

    /// The slots whose keys were pressed since the last call.
    pub fn drain(&self) -> Vec<usize> {
        let slots = self.slots.borrow();
        GlobalHotKeyEvent::receiver()
            .try_iter()
            .filter(|e| e.state == HotKeyState::Pressed)
            .filter_map(|e| slots.iter().position(|s| s.is_some_and(|h| h.id() == e.id)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_windows_key_codes_become_keys() {
        assert_eq!(code_of(0x41), Some(Code::KeyA));
        assert_eq!(code_of(0x5A), Some(Code::KeyZ));
        assert_eq!(code_of(0x39), Some(Code::Digit9));
        assert_eq!(code_of(0x7B), Some(Code::F12));
        assert_eq!(code_of(0x2C), Some(Code::PrintScreen));
        assert_eq!(code_of(0xBA), None, "punctuation differs between layouts and is not offered");
    }
}
