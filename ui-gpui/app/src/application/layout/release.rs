//! Which floating windows may be destroyed once their pages are gone: only those whose native host released cleanly.
use crate::application::Application;
use gpui_kit::Context;
use std::io;

impl Application {
    /// Exit step: release every floating media host, and only when all of them released close all float windows. The layout itself is
    /// left as saved so the windows come back at the next start. Nothing is closed when any release is refused.
    ///
    /// # Errors
    /// `WouldBlock` naming how many windows could not release their page; the caller must keep the main window, pages and models
    /// and resume the application.
    pub(in crate::application) fn layout_close_floats_for_exit(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        let ids: Vec<u64> = self.bench(cx).map(|bench| bench.read(cx).floats().into_iter().map(|(id, _)| id).collect()).unwrap_or_default();
        let (closable, kept) = split_released(&ids, |id| self.release_float_media(id, cx));
        if !kept.is_empty() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} floating window(s) cannot release their page yet", kept.len())));
        }
        for id in closable {
            self.close_float(id, cx);
        }
        Ok(())
    }
}

/// Run `release` for every id. The first list holds the ids whose window may now be closed; the second the ids that must keep their
/// window and entity (with the reason), to be retried on the next reconcile. A refusal is never turned into a close.
pub(super) fn split_released(ids: &[u64], mut release: impl FnMut(u64) -> io::Result<()>) -> (Vec<u64>, Vec<(u64, io::Error)>) {
    let (mut closable, mut kept) = (Vec::new(), Vec::new());
    for &id in ids {
        match release(id) {
            Ok(()) => closable.push(id),
            Err(error) => kept.push((id, error)),
        }
    }
    (closable, kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_release_keeps_that_window_and_only_that_one() {
        let (closable, kept) =
            split_released(&[1, 2, 3], |id| if id == 2 { Err(io::Error::new(io::ErrorKind::WouldBlock, "unconfirmed edits")) } else { Ok(()) });
        assert_eq!(closable, [1, 3]);
        assert_eq!(kept.iter().map(|(id, error)| (*id, error.kind())).collect::<Vec<_>>(), [(2, io::ErrorKind::WouldBlock)]);
    }
}
