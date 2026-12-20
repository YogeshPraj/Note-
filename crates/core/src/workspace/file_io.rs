//! Reading, writing and watching files: save, reload, rename, encryption and external changes.

use super::*;

impl<S: Send> Workspace<S> {
    /// The active tab as it goes to `path`: encrypted when the tab is protected (asking for the
    /// password first if the profile is locked). None when that was declined or failed.
    fn save_job(&mut self, ui: &dyn Ui, path: &Path) -> Option<crate::save_job::SaveJob> {
        if !self.allow_document_save(ui) {
            return None;
        }
        use crate::save_job::{Content, SaveJob};
        if self.is_image() {
            return Some(SaveJob { path: path.into(), content: Content::Image(self.tabs[self.active].content.clone()) });
        }
        if self.is_whiteboard() {
            return Some(SaveJob { path: path.into(), content: Content::Whiteboard(self.tabs[self.active].content.clone()) });
        }
        let word = crate::docx::is_docx_path(path);
        if word && self.tabs[self.active].encrypted {
            ui.error("This pad is encrypted, so it cannot be saved as a Word file.\n\nDecrypt it first.");
            return None;
        }
        if word {
            return Some(SaveJob { path: path.into(), content: Content::Word(zeroize::Zeroizing::new(sci::get_text(&self.sci))) });
        }
        let protected = self.tabs[self.active].encrypted;
        let title = self.tabs[self.active].title.clone();
        if protected && !self.vault.unlocked() && !ui.unlock(&mut self.vault, &title) {
            ui.error(&format!("\"{title}\" is encrypted, so it was not saved.\n\nUnlock encryption to save it."));
            return None;
        }
        let key = if protected {
            let Some(key) = self.vault.dek.clone() else {
                ui.error(&format!("Cannot save \"{title}\": encryption is still locked."));
                return None;
            };
            Some(key)
        } else {
            None
        };
        let text = zeroize::Zeroizing::new(sci::get_text(&self.sci));
        Some(SaveJob { path: path.into(), content: Content::Text { text, encoding: self.tabs[self.active].enc, key } })
    }

    fn run_save(&mut self, ui: &dyn Ui, path: &Path) -> bool {
        let Some(job) = self.save_job(ui, path) else { return false };
        match ui.write_file(job) {
            Ok(()) => true,
            Err(crate::error::Error::Cancelled) => false,
            Err(e) => {
                ui.error(&format!("Cannot save {}\n\n{e}", path.display()));
                false
            }
        }
    }

    pub(super) fn write_to(&mut self, ui: &dyn Ui, path: &Path) -> bool {
        let whiteboard = self.is_page();
        if self.run_save(ui, path) {
            if !whiteboard {
                self.send(sci::SCI_SETSAVEPOINT, 0, 0);
            }
            let t = &mut self.tabs[self.active];
            t.dirty = false;
            t.forced_dirty = false;
            t.disk = stamp_of(path);
            true
        } else {
            false
        }
    }

    pub fn save(&mut self, ui: &dyn Ui) -> bool {
        // A picture nobody has changed is already what is on disk: writing it again would only re-encode it.
        if self.is_image() && !self.is_dirty(self.active) && self.tabs[self.active].path.as_deref().is_some_and(Path::exists) {
            return true;
        }
        match self.tabs[self.active].path.clone() {
            Some(p) => {
                // Another program wrote the file since it was loaded or last saved: do not overwrite that unasked.
                let now = stamp_of(&p);
                if now.is_some() && now != self.tabs[self.active].disk {
                    let msg = format!(
                        "{}\n\nThis file has been modified by another program since you opened or saved it.\nSave anyway and replace those changes?",
                        p.display()
                    );
                    if !ui.ask_yes_no(&msg) {
                        return false;
                    }
                }
                self.write_to(ui, &p)
            }
            None => self.save_as(ui),
        }
    }

    /// Write the active tab to another file, leaving the tab itself untouched.
    pub fn save_copy_as(&mut self, ui: &dyn Ui) -> Option<PathBuf> {
        if !self.allow_document_save(ui) {
            return None;
        }
        let t = &self.tabs[self.active];
        let mut p = if t.kind == TabKind::Image {
            ui.pick_save_image(&t.path.as_ref().map_or_else(|| t.title.clone(), |p| p.to_string_lossy().into_owned()))?
        } else {
            ui.pick_save(&t.title)?
        };
        if self.is_image() {
            p = crate::image::png_path(&p);
        }
        self.export_to(ui, &p)
    }

    /// Write the active tab to p as it would be saved there, leaving the tab itself untouched.
    pub(super) fn export_to(&mut self, ui: &dyn Ui, p: &Path) -> Option<PathBuf> {
        self.run_save(ui, p).then(|| p.to_path_buf())
    }

    /// Re-read the active file from disk, discarding unsaved changes after asking.
    /// Returns false if there is nothing to reload or the user declined.
    pub fn reload_from_disk(&mut self, ui: &dyn Ui) -> bool {
        if self.tabs[self.active].path.is_none() {
            return false;
        }
        if self.is_dirty(self.active)
            && !ui.ask_yes_no(&format!("\"{}\" has unsaved changes.\n\nReload from disk and lose them?", self.tabs[self.active].title))
        {
            return false;
        }
        self.reload_now(ui)
    }

    /// Re-read the active file without asking.
    pub(super) fn reload_now(&mut self, ui: &dyn Ui) -> bool {
        let Some(path) = self.tabs[self.active].path.clone() else { return false };
        let bytes = match ui.read_file(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return false, // the user cancelled the read
            Err(e) => {
                ui.error(&format!("Cannot read {}\n\n{e}", path.display()));
                return false;
            }
        };
        let title = self.tabs[self.active].title.clone();
        if self.is_image() {
            let t = &mut self.tabs[self.active];
            t.content = crate::image::to_content(&crate::image::for_page(&bytes).unwrap_or(bytes));
            t.disk = stamp_of(&path);
            t.dirty = false;
            return true;
        }
        let Some((text, enc, eol, encrypted)) = self.read_text(ui, &bytes, &title) else { return false };
        self.tabs[self.active].disk = stamp_of(&path);
        if self.is_page() {
            let t = &mut self.tabs[self.active];
            t.content = text;
            t.dirty = false;
            return true;
        }
        let (caret, top) = (self.tabs[self.active].caret, self.top_doc_line());
        self.send(sci::SCI_SETEOLMODE, eol.sci_mode(), 0);
        let was_read_only = self.is_read_only();
        self.set_read_only(false);
        sci::set_text(&self.sci, &text);
        self.set_read_only(was_read_only);
        self.send(sci::SCI_SETSAVEPOINT, 0, 0);
        self.send(sci::SCI_EMPTYUNDOBUFFER, 0, 0);
        let t = &mut self.tabs[self.active];
        t.enc = enc;
        t.eol = eol;
        t.encrypted = encrypted;
        t.forced_dirty = false;
        t.dirty = false;
        let len = crate::num::to_usize(sci::length(&self.sci).max(0));
        self.send(sci::SCI_GOTOPOS, caret.min(len), 0);
        self.set_top_doc_line(top);
        true
    }

    /// A file's text, decrypting it when it is an encrypted file. None when the user backed out
    /// or it could not be decrypted. The last value tells whether the file was encrypted.
    pub(super) fn read_text(&mut self, ui: &dyn Ui, bytes: &[u8], name: &str) -> Option<(String, Enc, Eol, bool)> {
        if let Some(env) = crypto::parse_envelope(bytes) {
            let plain = self.decrypt_for(ui, &env, name)?;
            let (text, _, eol) = doc::decode(plain.as_bytes());
            Some((text, Enc::Utf8, eol, true))
        } else {
            let (text, enc, eol) = doc::decode(bytes);
            Some((text, enc, eol, false))
        }
    }

    /// Protect the active file: from now on it is saved encrypted. Returns a message for the user.
    pub fn encrypt_active(&mut self, ui: &dyn Ui) -> Option<String> {
        if self.is_page() {
            return Some("Whiteboards cannot be encrypted".into());
        }
        if self.tabs[self.active].encrypted {
            return Some("This file is already encrypted".into());
        }
        let name = self.tabs[self.active].title.clone();
        if self.vault.profile.is_none() {
            self.vault = crypto::Vault::load();
        }
        if self.vault.profile.is_none() {
            if !ui.setup_encryption(&mut self.vault) {
                return None;
            }
        } else if !self.vault.unlocked() && !ui.unlock(&mut self.vault, &name) {
            return None;
        }
        if !ui.ask_yes_no(&format!("Encrypt \"{name}\" with your Note++ encryption profile?\n\nIt is saved encrypted the next time you save.")) {
            return None;
        }
        let t = &mut self.tabs[self.active];
        t.encrypted = true;
        t.forced_dirty = true;
        Some(format!("\"{name}\" will be saved encrypted"))
    }

    /// Stop protecting the active file: the next save writes plain text.
    pub fn decrypt_active(&mut self, ui: &dyn Ui) -> Option<String> {
        if !self.tabs[self.active].encrypted {
            return Some("This file is not encrypted".into());
        }
        let name = self.tabs[self.active].title.clone();
        if !ui.ask_yes_no(&format!("Remove the encryption from \"{name}\"?\n\nThe next save writes it as plain, readable text.")) {
            return None;
        }
        let t = &mut self.tabs[self.active];
        t.encrypted = false;
        t.forced_dirty = true;
        Some(format!("\"{name}\" will be saved as plain text"))
    }

    /// Lock encryption. Refused while a protected tab has unsaved changes: the session only ever holds those encrypted,
    /// so with the key gone they could not be kept and would be lost at exit.
    ///
    /// # Errors
    /// [`crate::error::Error::UnsavedProtected`] naming those tabs.
    pub fn lock_encryption(&mut self) -> Result<(), crate::error::Error> {
        let names: Vec<String> =
            (0..self.tabs.len()).filter(|&i| self.tabs[i].encrypted && self.is_dirty(i)).map(|i| format!("\"{}\"", self.tabs[i].title)).collect();
        if !names.is_empty() {
            return Err(crate::error::Error::UnsavedProtected(names.join(", ")));
        }
        self.vault.lock();
        Ok(())
    }

    pub fn is_encrypted(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.encrypted)
    }

    /// Notice files changed or deleted by other programs and ask what to do.
    /// Returns true if any tab was reloaded, kept or closed.
    pub fn check_external(&mut self, ui: &dyn Ui) -> bool {
        let ids: Vec<u64> = self.tabs.iter().filter(|t| t.path.is_some()).map(|t| t.id).collect();
        let mut changed = false;
        for id in ids {
            let Some(i) = self.tabs.iter().position(|t| t.id == id) else { continue };
            let Some(path) = self.tabs[i].path.clone() else { continue };
            let now = stamp_of(&path);
            if self.tabs[i].disk == now {
                continue;
            }
            self.tabs[i].disk = now;
            changed = true;
            self.activate(i);
            if now.is_none() {
                let msg = format!("{}\n\nThis file has been deleted by another program.\nKeep this file in the editor?", path.display());
                if ui.ask_yes_no(&msg) {
                    self.tabs[i].forced_dirty = true;
                } else {
                    self.remove_tab(i, false);
                }
            } else {
                let lose = if self.is_dirty(i) { "\n\nYour unsaved changes will be lost." } else { "" };
                let msg = format!("{}\n\nThis file has been modified by another program.\nDo you want to reload it?{lose}", path.display());
                if ui.ask_yes_no(&msg) {
                    self.reload_now(ui);
                }
            }
        }
        changed
    }

    /// Move/rename the active file on disk (or just give an unsaved tab a name).
    pub fn rename(&mut self, ui: &dyn Ui) -> bool {
        let suggested = self.tabs[self.active].title.clone();
        let Some(new) = ui.pick_save(&suggested) else { return false };
        let Some(old) = self.tabs[self.active].path.clone() else {
            // Unsaved: renaming is just Save As.
            return self.write_and_adopt(ui, new);
        };
        if same_path(&old, &new) {
            return false;
        }
        if let Err(e) = std::fs::rename(&old, &new).or_else(|_| std::fs::copy(&old, &new).and_then(|_| std::fs::remove_file(&old))) {
            ui.error(&format!("Cannot rename to {}\n\n{e}", new.display()));
            return false;
        }
        self.recent.retain(|r| !same_path(r, &old));
        for f in &mut self.favourites {
            if same_path(f, &old) {
                f.clone_from(&new);
            }
        }
        self.adopt_path(new);
        true
    }

    pub(super) fn write_and_adopt(&mut self, ui: &dyn Ui, p: PathBuf) -> bool {
        if !self.write_to(ui, &p) {
            return false;
        }
        self.adopt_path(p);
        true
    }

    /// Point the active tab at `p` (title, language, recent list).
    pub(super) fn adopt_path(&mut self, p: PathBuf) {
        self.note_recent(&p);
        let whiteboard = self.is_page();
        let lang = lang_for(&p);
        let label = lang::label_for(lang, Some(&p));
        let changed = !whiteboard && self.tabs[self.active].lang != lang;
        let t = &mut self.tabs[self.active];
        t.title = file_title(&p);
        t.disk = stamp_of(&p);
        // A favourite tab that has just been saved is a favourite file from now on, listed by its file name.
        let was_favourite = std::mem::take(&mut t.favourite);
        t.path = Some(p.clone());
        if !whiteboard {
            t.lang = lang;
            t.lang_label = label;
        }
        if was_favourite && !self.favourites.iter().any(|f| same_path(f, &p)) {
            self.favourites.push(p);
        }
        if changed {
            lang::apply_lexer(&self.sci, lang, &self.theme);
            self.apply_palettes();
        }
    }

    /// Delete the active file (to the Recycle Bin) and close its tab.
    pub fn move_to_recycle_bin(&mut self, ui: &dyn Ui) -> bool {
        let Some(path) = self.tabs[self.active].path.clone() else { return false };
        if !ui.ask_yes_no(&format!("Move \"{}\" to the Recycle Bin?", path.display())) {
            return false;
        }
        if let Err(e) = ui.recycle(&path) {
            ui.error(&format!("Cannot move {} to the Recycle Bin\n\n{e}", path.display()));
            return false;
        }
        self.recent.retain(|r| !same_path(r, &path));
        self.favourites.retain(|r| !same_path(r, &path));
        self.remove_tab(self.active, false);
        true
    }

    pub fn save_all(&mut self, ui: &dyn Ui) {
        let keep = self.tabs[self.active].id;
        for i in 0..self.tabs.len() {
            if self.is_dirty(i) {
                self.activate(i);
                if !self.save(ui) {
                    break;
                }
            }
        }
        if let Some(i) = self.tabs.iter().position(|t| t.id == keep) {
            self.activate(i);
        }
    }
}
