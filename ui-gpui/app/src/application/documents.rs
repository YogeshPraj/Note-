//! Document lifecycle policy that needs no UI: command mapping, close sets, tab order, file lists and EOL conversion.
use super::documents_protect::Keys;
use crate::storage::Lists as Stored;
use notepp_core::{
    commands as id,
    doc::{CHARSETS, Enc, Eol},
    tables::ENCODE_IN,
    workspace::{CloseOp, MAX_CLOSED, MAX_RECENT, TAB_COLORS, close_targets, push_recent},
};
use std::{io, path::PathBuf};

const LINE_LIMIT: usize = 64 * 1024;
const TEXT_LIMIT: usize = 8 * 1024 * 1024;

/// One recognized document-lifecycle command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Action {
    SaveCopy,
    Reload,
    Close(CloseOp),
    RestoreClosed,
    OpenAllRecent,
    ClearRecent,
    Recent(usize),
    Favourite(usize),
    ToggleFavourite,
    Pin,
    Colour(usize),
    ColourNone,
    ColourCustom,
    MoveTab(isize),
    Encrypt,
    Decrypt,
    ToggleEncryption,
    LockEncryption,
    EncryptionSettings,
    Recycle,
    /// Reopen the file with this encoding (original "Encode in" and character sets).
    Reopen(Enc),
    /// Convert the text to this encoding (original "Convert to").
    Convert(Enc),
    Eol(Eol),
    /// Clear the OS read-only attribute of the saved file (original "Clear read-only flag").
    ClearReadOnly,
}

/// Map a core command ID, or `None` when this module does not own it.
pub(super) fn action(command: usize) -> Option<Action> {
    let family = |base: usize, count: usize| command.checked_sub(base).filter(|index| *index < count);
    Some(match command {
        id::ID_SAVE_COPY => Action::SaveCopy,
        id::ID_RELOAD => Action::Reload,
        id::ID_CLOSE_ALL => Action::Close(CloseOp::All),
        id::ID_CLOSE_OTHERS => Action::Close(CloseOp::AllButActive),
        id::ID_CLOSE_LEFT => Action::Close(CloseOp::ToTheLeft),
        id::ID_CLOSE_RIGHT => Action::Close(CloseOp::ToTheRight),
        id::ID_CLOSE_UNCHANGED => Action::Close(CloseOp::Unchanged),
        id::ID_RESTORE_CLOSED => Action::RestoreClosed,
        id::ID_OPEN_ALL_RECENT => Action::OpenAllRecent,
        id::ID_RECENT_CLEAR => Action::ClearRecent,
        id::ID_FAV_TOGGLE => Action::ToggleFavourite,
        id::ID_TAB_PIN => Action::Pin,
        id::ID_TAB_COLOR_NONE => Action::ColourNone,
        id::ID_TAB_COLOR_CUSTOM => Action::ColourCustom,
        id::ID_MOVE_TAB_FWD => Action::MoveTab(1),
        id::ID_MOVE_TAB_BACK => Action::MoveTab(-1),
        id::ID_ENCRYPT => Action::Encrypt,
        id::ID_DECRYPT => Action::Decrypt,
        id::ID_ENC_TOGGLE => Action::ToggleEncryption,
        id::ID_ENC_LOCK => Action::LockEncryption,
        id::ID_ENC_SETTINGS => Action::EncryptionSettings,
        id::ID_RECYCLE => Action::Recycle,
        id::ID_CLEAR_RO => Action::ClearReadOnly,
        id::ID_EOL_CRLF => Action::Eol(Eol::Crlf),
        id::ID_EOL_LF => Action::Eol(Eol::Lf),
        id::ID_EOL_CR => Action::Eol(Eol::Cr),
        _ => {
            if let Some(index) = family(id::ID_RECENT_BASE, MAX_RECENT) {
                Action::Recent(index)
            } else if let Some(index) = family(id::ID_FAV_BASE, 100) {
                Action::Favourite(index)
            } else if let Some(index) = family(id::ID_TAB_COLOR_BASE, TAB_COLORS.len()) {
                Action::Colour(index)
            } else if let Some(index) = family(id::ID_ENCODE_BASE, ENCODE_IN.len()) {
                Action::Reopen(ENCODE_IN[index])
            } else if let Some(index) = family(id::ID_CONVERT_BASE, ENCODE_IN.len()) {
                Action::Convert(ENCODE_IN[index])
            } else {
                let index = family(id::ID_CHARSET_BASE, CHARSETS.len() + 1)?;
                Action::Reopen(charset(index))
            }
        }
    })
}

/// The last character-set index stands for Windows-1252, the app's ANSI.
fn charset(index: usize) -> Enc {
    u8::try_from(index).ok().filter(|_| index < CHARSETS.len()).map_or(Enc::Ansi, Enc::Cs)
}

pub(super) fn handles(command: usize) -> bool {
    action(command).is_some() || super::documents_tools::handles(command)
}

/// Pinned tabs are never part of a "close many" set; the active tab is also excluded for explicit "Close" only by callers.
pub(super) fn close_set(op: CloseOp, active: usize, dirty: &[bool], pinned: &[bool]) -> Vec<usize> {
    close_targets(op, active, dirty).into_iter().filter(|index| !pinned.get(*index).copied().unwrap_or(false)).collect()
}

/// New index after moving `from` by `delta`, never crossing the pinned/unpinned boundary.
pub(super) fn move_target(pinned: &[bool], from: usize, delta: isize) -> usize {
    let Some(&is_pinned) = pinned.get(from) else {
        return from;
    };
    let pinned_count = pinned.iter().filter(|pin| **pin).count();
    let (low, high) = if is_pinned { (0, pinned_count.saturating_sub(1)) } else { (pinned_count, pinned.len().saturating_sub(1)) };
    from.saturating_add_signed(delta).clamp(low, high.max(low))
}

/// Index a tab takes after its pin flag flips (`pinned` already holds the new value): the pinned group's end, or the
/// first unpinned slot.
pub(super) fn pin_target(pinned: &[bool], index: usize) -> usize {
    let others = pinned.iter().enumerate().filter(|(position, pin)| *position != index && **pin).count();
    others.min(pinned.len().saturating_sub(1))
}

/// File lists, most recent first.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Lists {
    pub(super) recent: Vec<PathBuf>,
    pub(super) favourites: Vec<PathBuf>,
    pub(super) closed: Vec<PathBuf>,
}

impl Lists {
    pub(super) fn note_recent(&mut self, path: &std::path::Path) {
        push_recent(&mut self.recent, path, MAX_RECENT);
    }

    pub(super) fn note_closed(&mut self, path: &std::path::Path) {
        push_recent(&mut self.closed, path, MAX_CLOSED);
    }

    /// Add or remove; returns true when the path is now a favourite.
    pub(super) fn toggle_favourite(&mut self, path: &std::path::Path) -> bool {
        if let Some(position) = self.favourites.iter().position(|known| known == path) {
            self.favourites.remove(position);
            false
        } else {
            self.favourites.push(path.to_path_buf());
            true
        }
    }

    /// The most recently closed file that still exists; vanished entries are dropped.
    pub(super) fn take_closed(&mut self, exists: impl Fn(&std::path::Path) -> bool) -> Option<PathBuf> {
        while !self.closed.is_empty() {
            let path = self.closed.remove(0);
            if exists(&path) {
                return Some(path);
            }
        }
        None
    }

    /// Whether Restore Closed has anything to offer (entries are re-checked for existence when taken).
    pub(super) fn can_restore(&self) -> bool {
        !self.closed.is_empty()
    }

    pub(super) fn stored(&self) -> Stored {
        Stored::from_paths(&self.recent, &self.favourites, &self.closed)
    }

    pub(super) fn from_stored(stored: &Stored) -> Self {
        Self { recent: Stored::paths(&stored.recent), favourites: Stored::paths(&stored.favourites), closed: Stored::paths(&stored.closed) }
    }
}

/// Application-wide document lifecycle state.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(super) lists: Lists,
    pub(super) keys: Keys,
    /// Sealed protected documents restored while encryption is locked. They are re-persisted verbatim and never
    /// shown or decrypted until the key is available.
    pub(super) locked: Vec<crate::storage::Document>,
    /// Document whose external-change prompt is open; guards against stacking prompts.
    pub(super) prompting: Option<u64>,
    /// Leases of crashed extra-instance sessions merged into this one; held until a checkpoint containing them is written.
    pub(super) stale: Vec<crate::platform::launch::PrivateDir>,
    /// Recovered picture/whiteboard payloads (identity, payload) not restored yet (sealed while locked); re-persisted until restored.
    pub(super) locked_media: Vec<(u64, crate::media::Recovery)>,
    /// Media tab whose close waits for the page to confirm its latest scene: (identity, confirmed).
    pub(super) media_flush: Option<(u64, bool)>,
}

/// Re-terminate every line with `eol`, treating CRLF, LF and CR as one break each.
/// # Errors
/// The result would exceed the 8 MiB document or 64 KiB line limits.
pub(super) fn convert_eol(text: &str, eol: Eol) -> io::Result<String> {
    let target = match eol {
        Eol::Crlf => "\r\n",
        Eol::Lf => "\n",
        Eol::Cr => "\r",
    };
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push_str(target);
            }
            '\n' => out.push_str(target),
            other => out.push(other),
        }
    }
    if out.len() > TEXT_LIMIT || out.split(['\n', '\r']).any(|line| line.len() > LINE_LIMIT) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The converted document exceeds the 8 MiB or 64 KiB line limit"));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "documents_tests.rs"]
mod tests;
