//! System-wide capture keys. A worker thread owns the registrations and their message queue; presses come back through
//! a channel that the interface polls, so a capture always starts on the interface thread.
//!
//! A key another program already owns is reported as [`Registration::Conflict`] and that command simply keeps no
//! system-wide key. Keys that would take over ordinary typing are refused ([`chord_allowed`]).

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use notepp_core::shortcuts::Chord;

use super::NativeError;
use super::ffi::{GetCurrentThreadId, Msg, PeekMessageW, WM_APP, last_error, os_error};

/// How many commands can hold a system-wide key: Capture Screen, then Capture Region.
pub(crate) const SLOTS: usize = 2;

const WM_HOTKEY: u32 = 0x0312;
const MOD_ALT: u32 = 0x1;
const MOD_CONTROL: u32 = 0x2;
const MOD_SHIFT: u32 = 0x4;
const MOD_NOREPEAT: u32 = 0x4000;
const WAIT: Duration = Duration::from_secs(3);

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
    fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
}

/// What became of one requested key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Registration {
    /// No key wanted.
    Unset,
    Registered,
    /// Another program owns the key (Windows error code).
    Conflict(u32),
    /// Refused because the key would intercept typing.
    Rejected,
}

/// Function keys, Print Screen, Pause, and other keys that type nothing may stand alone or with Shift; any other key
/// needs Ctrl or Alt so that no program-wide hotkey can swallow what the user types.
pub(crate) fn chord_allowed(chord: &Chord) -> bool {
    let non_printing = matches!(chord.vk, 0x13 | 0x2C | 0x2D | 0x2F | 0x70..=0x87);
    chord.vk != 0 && (chord.ctrl || chord.alt || non_printing)
}

fn modifiers(chord: &Chord) -> u32 {
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    flag(chord.ctrl, MOD_CONTROL) | flag(chord.alt, MOD_ALT) | flag(chord.shift, MOD_SHIFT) | MOD_NOREPEAT
}

enum Command {
    Set([Option<Chord>; SLOTS], Sender<[Registration; SLOTS]>),
    Stop,
}

/// The listening thread. Dropping it unregisters every key and joins the thread.
#[derive(Debug)]
pub(crate) struct HotkeyService {
    thread: u32,
    commands: Sender<Command>,
    presses: Receiver<usize>,
    worker: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if matches!(self, Self::Set(..)) { "Set" } else { "Stop" })
    }
}

impl HotkeyService {
    /// Start the thread; no key is registered yet.
    ///
    /// # Errors
    /// The thread could not start or did not report ready.
    pub fn start() -> Result<Self, NativeError> {
        let (commands, command_rx) = mpsc::channel();
        let (press_tx, presses) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker = std::thread::Builder::new().name("capture-keys".into()).spawn(move || listen(&command_rx, &press_tx, &ready_tx))?;
        match ready_rx.recv_timeout(WAIT) {
            Ok(thread) => Ok(Self { thread, commands, presses, worker: Some(worker) }),
            Err(_) => Err(NativeError::TimedOut("The capture-key worker")),
        }
    }

    /// Replace the registered keys: slot 0 is Capture Screen, slot 1 Capture Region. Call again whenever the key map changes.
    ///
    /// # Errors
    /// The worker has ended or did not answer.
    pub fn set(&self, chords: [Option<Chord>; SLOTS]) -> Result<[Registration; SLOTS], NativeError> {
        let (reply, answer) = mpsc::channel();
        self.commands.send(Command::Set(chords, reply)).map_err(|_| NativeError::Stopped)?;
        self.wake()?;
        answer.recv_timeout(WAIT).map_err(|_| NativeError::TimedOut("The capture-key worker"))
    }

    /// The slots pressed since the last call.
    pub fn drain(&self) -> Vec<usize> {
        self.presses.try_iter().collect()
    }

    fn wake(&self) -> Result<(), NativeError> {
        // SAFETY: a plain call with values only; the thread id belongs to the worker that was started.
        if unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) } == 0 { Err(os_error("PostThreadMessageW")) } else { Ok(()) }
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        let asked = self.commands.send(Command::Stop).is_ok() && self.wake().is_ok();
        if let Some(worker) = self.worker.take()
            && asked
        {
            // A panicked worker has nothing left to release; its registrations die with the thread.
            drop(worker.join());
        }
    }
}

fn register(slot: usize, chord: Option<Chord>) -> Registration {
    let id = i32::try_from(slot + 1).unwrap_or(1);
    // SAFETY: plain calls with values only; the registration belongs to the calling (worker) thread.
    unsafe { UnregisterHotKey(0, id) };
    let Some(chord) = chord else { return Registration::Unset };
    if !chord_allowed(&chord) {
        return Registration::Rejected;
    }
    // SAFETY: as above.
    if unsafe { RegisterHotKey(0, id, modifiers(&chord), u32::from(chord.vk)) } == 0 { Registration::Conflict(last_error()) } else { Registration::Registered }
}

fn listen(commands: &Receiver<Command>, presses: &Sender<usize>, ready: &Sender<u32>) {
    let mut msg = Msg::default();
    // SAFETY: peeking without removing creates the thread's message queue so that it can be posted to.
    unsafe { PeekMessageW(&raw mut msg, 0, 0, 0, 0) };
    // SAFETY: a plain call without arguments.
    if ready.send(unsafe { GetCurrentThreadId() }).is_err() {
        return;
    }
    // SAFETY: `msg` is a valid out pointer; a result of 0 or -1 ends the loop (quit or error).
    while unsafe { super::ffi::GetMessageW(&raw mut msg, 0, 0, 0) } > 0 {
        if msg.message == WM_HOTKEY {
            if (1..=SLOTS).contains(&msg.wparam) && presses.send(msg.wparam - 1).is_err() {
                break;
            }
        } else if msg.message == WM_APP && !serve(commands) {
            break;
        }
    }
    for slot in 0..SLOTS {
        register(slot, None);
    }
}

/// Handle queued commands; false when told to stop (or the owner is gone).
fn serve(commands: &Receiver<Command>) -> bool {
    loop {
        match commands.try_recv() {
            Ok(Command::Set(chords, reply)) => {
                let result = std::array::from_fn(|slot| register(slot, chords[slot]));
                // The caller may have given up waiting; the keys stay registered as requested.
                let _ = reply.send(result); // the caller stopped waiting
            }
            Ok(Command::Stop) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(ctrl: bool, alt: bool, shift: bool, vk: u16) -> Chord {
        Chord { ctrl, alt, shift, vk }
    }

    #[test]
    fn global_keys_may_not_take_over_typing() {
        assert!(chord_allowed(&chord(false, false, false, 0x2C)), "Print Screen");
        assert!(chord_allowed(&chord(false, false, true, 0x2C)), "Shift+Print Screen");
        assert!(chord_allowed(&chord(false, false, false, 0x7B)), "F12");
        assert!(chord_allowed(&chord(true, false, false, u16::from(b'K'))));
        assert!(!chord_allowed(&chord(false, false, false, u16::from(b'A'))));
        assert!(!chord_allowed(&chord(false, false, true, u16::from(b'A'))), "Shift+A is typing");
        assert!(!chord_allowed(&chord(true, true, true, 0)));
    }

    #[test]
    fn the_worker_starts_rejects_unsafe_keys_and_stops_without_registering_anything() {
        let service = HotkeyService::start().unwrap();
        let result = service.set([Some(chord(false, false, false, u16::from(b'A'))), None]).unwrap();
        assert_eq!(result, [Registration::Rejected, Registration::Unset]);
        assert_eq!(service.drain().len(), 0);
        drop(service);
    }
}
