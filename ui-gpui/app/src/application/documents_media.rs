//! Picture and whiteboard tabs in the document lifecycle: crash recovery and encryption choice. Payloads that cannot be
//! restored yet (sealed while encryption is locked, or rejected) are retained verbatim and written back on every
//! checkpoint, never dropped.
use super::{Application, Page, documents_forms::Then, documents_identity::Identities};
use crate::media::Recovery;
use gpui_kit::{Context, Window};
use std::{collections::HashSet, io};

/// A clean tab larger than this is not copied into recovery: its file on disk is the copy. Dirty tabs are always kept.
const CLEAN_LIMIT: usize = 8 * 1024 * 1024;

impl Application {
    /// Recoveries for the open media tabs (clean ones too, like documents), each read from its own tab so discarded
    /// tabs are excluded without any ordering assumption, followed by retained unrestored payloads. The second list
    /// holds each entry's stable identity, by index.
    /// Protected tabs are sealed here; a locked key is an explicit error, never plaintext.
    pub(super) fn capture_media(&self, cx: &Context<Self>, discard: &HashSet<u64>) -> io::Result<(Vec<Recovery>, Vec<u64>)> {
        let (mut kept, mut identities) = (Vec::new(), Vec::new());
        for (id, mut recovery) in self.media_recoveries(cx).map_err(io::Error::other)? {
            let size = recovery.content.len().saturating_add(recovery.sealed.as_ref().map_or(0, String::len));
            if discard.contains(&id) {
                continue;
            }
            // A large clean tab with a file keeps its path only; dirty or unsaved tabs always keep their content.
            if !recovery.dirty && size > CLEAN_LIMIT && recovery.path.is_some() {
                recovery.content.clear();
                recovery.sealed = None;
            }
            kept.push(recovery);
            identities.push(id);
        }
        for (id, recovery) in &self.documents.locked_media {
            kept.push(recovery.clone());
            identities.push(*id);
        }
        Ok((kept, identities))
    }

    /// Reopen recovered media tabs under their stored identities; anything that cannot be restored now is kept for a
    /// later retry and reported.
    pub(super) fn restore_media_list(&mut self, list: Vec<(u64, Recovery)>, ids: &mut Identities, window: &mut Window, cx: &mut Context<Self>) {
        let mut failures = Vec::new();
        for (identity, recovery) in list {
            let Some(next) = ids.claim(identity) else {
                failures.push("Tab identity exhausted".to_owned());
                self.documents.locked_media.push((identity, recovery));
                continue;
            };
            self.next_id = next;
            if crate::storage::is_path_reference(&recovery) {
                if let Some(path) = recovery.path.clone().filter(|path| path.is_file()) {
                    let kept = recovery.clone();
                    let meta = recovery.meta.clone();
                    self.open_media_path_with_id(
                        path,
                        Some(identity),
                        meta,
                        move |app, error, cx| {
                            app.documents.locked_media.push((identity, kept));
                            app.recovery.changed = true;
                            app.report(format!("A large saved tab could not be reopened and is kept for later: {error}"), cx);
                        },
                        window,
                        cx,
                    );
                    continue;
                }
                failures.push("The file of a large saved tab is missing".to_owned());
                self.documents.locked_media.push((identity, recovery));
                continue;
            }
            if let Err(error) = self.restore_media(&recovery, window, cx) {
                failures.push(error.to_string());
                self.documents.locked_media.push((identity, recovery));
            }
        }
        self.next_id = ids.ceiling().max(self.next_id);
        if let Some(first) = failures.first() {
            self.report(format!("{} recovered picture or whiteboard tab(s) are kept for later: {first}", failures.len()), cx);
        }
    }

    /// After the key becomes available, try the retained media payloads again.
    pub(super) fn retry_locked_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = std::mem::take(&mut self.documents.locked_media);
        if !pending.is_empty() {
            let mut ids = self.open_identities(pending.iter().map(|(id, _)| *id), cx);
            self.restore_media_list(pending, &mut ids, window, cx);
        }
    }

    /// Identity allocator seeded with the open tabs, for recreating recovered ones.
    pub(super) fn open_identities(&self, stored: impl IntoIterator<Item = u64>, cx: &Context<Self>) -> Identities {
        let documents = self.pages.iter().filter_map(|page| if let Page::Document(doc) = page { Some(doc.id) } else { None });
        let media = self.media_pages().into_iter().map(|media| media.read(cx).id());
        Identities::new(self.next_id, documents.chain(media).collect::<Vec<_>>(), stored)
    }
    /// Encrypt or decrypt the active picture/whiteboard on its next save. Encrypting needs a profile that is set up
    /// and unlocked; the choice is confirmed and bound to the tab that was active.
    pub(super) fn set_media_protection(&mut self, protected: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(media) = self.active_media() else {
            return;
        };
        if media.read(cx).protected() == protected {
            return self.report(if protected { "This tab is already encrypted." } else { "This tab is not encrypted." }, cx);
        }
        if protected {
            if !self.encryption_ready(cx) {
                return;
            }
            if !self.documents.keys.has_profile() {
                return self.setup_form("", window, cx);
            }
            if !self.documents.keys.unlocked() {
                return self.unlock_form(Then::Encrypt, "", window, cx);
            }
        }
        let id = media.read(cx).id();
        let text = if protected {
            "Encrypt this picture or whiteboard? It is saved encrypted the next time you save."
        } else {
            "Save this picture or whiteboard unencrypted from now on?"
        };
        self.ask_discard(if protected { "Encrypt this file" } else { "Decrypt this file" }, text, window, cx, move |app, _, cx| {
            if app.active_media().is_some_and(|media| media.read(cx).id() == id) {
                app.set_media_protected(protected, cx);
                app.recovery.changed = true;
            } else {
                app.report("The tab changed while confirming; nothing changed.", cx);
            }
        });
    }
}
