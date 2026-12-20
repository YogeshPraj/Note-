//! Saving the session and bringing it back.

use super::*;

impl<S: Send> Workspace<S> {
    /// Capture and encrypt the session synchronously. Hosts should finish `capture_session` on a worker.
    ///
    /// # Errors
    /// A recovery budget, locked-key or encryption failure; no partial replacement is returned.
    pub fn snapshot(&mut self) -> crate::error::Result<Session> {
        self.capture_session()?.finish()
    }

    /// Capture editor-owned text within the recovery byte budget, deferring encryption to a worker.
    ///
    /// # Errors
    /// A buffer cannot be preserved in full. The caller must retain the previous recovery generation.
    pub fn capture_session(&mut self) -> crate::error::Result<crate::session::capture::Snapshot> {
        let mut capture = self.begin_session_capture();
        loop {
            match self.capture_session_step(&mut capture)? {
                CaptureStatus::Pending => {}
                CaptureStatus::Ready => return capture.finish(),
                CaptureStatus::Stale => {
                    return Err(crate::error::Error::Recovery {
                        tab: "session".into(),
                        reason: "Tabs changed while capturing recovery; retry the save".into(),
                    });
                }
            }
        }
    }

    /// One tab as saved in the session; `None` for an untitled tab with nothing in it (unless it is the only one).
    pub(super) fn snapshot_tab(
        &self,
        i: usize,
        index: usize,
        protected: &mut Vec<crate::session::capture::Protected>,
        total: &mut usize,
    ) -> crate::error::Result<Option<SessionTab>> {
        let t = &self.tabs[i];
        if t.kind == TabKind::Library {
            return Ok(None);
        }
        let untitled = t.path.is_none();
        let mut text = None;
        if t.kind == TabKind::Image {
            // A picture is kept in the session until it is saved to a file of its own.
            if t.dirty || untitled {
                crate::session::capture::reserve(total, t.content.len(), &t.title)?;
                text = Some(t.content.clone());
            }
        } else if t.kind == TabKind::Whiteboard {
            if t.dirty || untitled {
                crate::session::capture::reserve(total, t.content.len(), &t.title)?;
                text = Some(t.content.clone());
            }
            if untitled && crate::whiteboard::is_empty_scene(&t.content) && self.tabs.len() > 1 {
                return Ok(None);
            }
        } else {
            if t.dirty || t.forced_dirty || untitled {
                let len = if i == self.active { sci::length(&self.sci) } else { self.with_doc(t.doc, sci::length) };
                crate::session::capture::reserve(total, crate::num::to_usize(len.max(0)), &t.title)?;
                let plain = if i == self.active { sci::get_text(&self.sci) } else { self.with_doc(t.doc, |s| sci::get_text(s)) };
                // Unsaved text of a protected file never reaches the session file as plain text.
                if t.encrypted {
                    let plain = zeroize::Zeroizing::new(plain);
                    let key =
                        self.vault.dek.clone().ok_or_else(|| crate::error::Error::Recovery { tab: t.title.clone(), reason: "Encryption is locked".into() })?;
                    protected.push(crate::session::capture::Protected { index, plain, key });
                } else {
                    text = Some(plain);
                }
            }
            if untitled && text.as_deref() == Some("") && self.tabs.len() > 1 {
                return Ok(None);
            }
        }
        let has_text = text.is_some() || protected.last().is_some_and(|p| p.index == index);
        Ok(Some(SessionTab {
            title: t.title.clone(),
            path: t.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            text,
            caret: t.caret,
            top: t.top,
            enc: t.enc.key().into(),
            eol: t.eol.key().into(),
            encrypted: t.encrypted && has_text,
            pinned: t.pinned,
            favourite: t.favourite,
            color: t.color,
            kind: match t.kind {
                TabKind::Whiteboard => "whiteboard".into(),
                TabKind::Image => "image".into(),
                TabKind::Text => "text".into(),
                TabKind::Library => "library".into(),
            },
            lang: (t.path.is_none() && t.kind == TabKind::Text && t.lang != "null").then(|| t.lang_label.to_string()),
        }))
    }

    /// Titles of the tabs whose unsaved text would be lost if the program ended now: all of them when the session file
    /// cannot be written (`session_kept` false), otherwise only protected tabs while encryption is locked (their text
    /// can only be kept encrypted, and the key is gone).
    pub fn unrecoverable(&self, session_kept: bool) -> Vec<String> {
        let locked = !self.vault.unlocked();
        (0..self.tabs.len())
            .filter(|&i| self.is_dirty(i) && (!session_kept || (self.tabs[i].encrypted && locked)))
            .map(|i| self.tabs[i].title.clone())
            .collect()
    }

    /// Restore the whole saved state (startup): settings, workspace and tabs.
    pub fn restore(&mut self, ui: &dyn Ui, s: &Session) {
        self.minimap = s.minimap;
        self.search_engine = s.search_engine;
        self.set_symbols(s.symbols);
        if !s.date_format.is_empty() {
            self.date_format.clone_from(&s.date_format);
        }
        self.kept.clone_from(&s.kept);
        self.saved_dock = s.dock;
        self.saved_floats.clone_from(&s.floats);
        self.main_window = s.window;
        self.favourites = s.favourites.iter().map(PathBuf::from).take(crate::registry::FAV_SLOTS).collect();
        self.recent = s.recent.iter().map(PathBuf::from).filter(|p| p.exists()).take(MAX_RECENT).collect();
        self.workspace = s.workspace.as_ref().map(PathBuf::from).filter(|p| p.is_dir());
        self.tree_hidden = s.tree_hidden;
        if s.dark {
            self.set_theme(Theme::dark());
        }
        self.set_wrap(s.wrap);
        self.restore_tabs(ui, s);
        if self.tabs.is_empty() {
            self.new_tab();
        } else {
            let want = s.active.min(self.tabs.len() - 1);
            if want != self.active {
                self.activate(want);
            } else if !self.is_page() {
                self.apply_view();
            }
        }
    }

    /// Open the document of one saved tab (from its file, or empty when it was never saved); `None` skips the tab.
    #[allow(clippy::too_many_arguments, reason = "the pieces of one saved tab; a struct would only rename them")]
    pub(super) fn restore_doc(
        &mut self,
        ui: &dyn Ui,
        st: &crate::session::SessionTab,
        path: Option<&Path>,
        has_saved_text: bool,
        enc: Enc,
        eol: Eol,
        declined: &mut bool,
        encrypted: &mut bool,
    ) -> Option<usize> {
        let idx = if let Some(path) = path {
            match ui.read_file(path) {
                Ok(bytes) => {
                    let is_env = crypto::parse_envelope(&bytes).is_some();
                    if is_env && *declined {
                        return None;
                    }
                    // A character set chosen with "Encode in" must survive a restart.
                    let (text, enc, eol) = if is_env {
                        if let Some((t, e, l, _)) = self.read_text(ui, &bytes, &file_title(path)) {
                            (t, e, l)
                        } else {
                            *declined = true;
                            return None;
                        }
                    } else if matches!(enc, Enc::Cs(_)) {
                        let (t, e) = doc::decode_with(&bytes, enc);
                        (t, enc, e)
                    } else {
                        doc::decode(&bytes)
                    };
                    *encrypted |= is_env;
                    self.open_doc(file_title(path), Some(path.to_path_buf()), &text, enc, eol, lang_for(path))
                }
                Err(_) if has_saved_text => self.open_doc(file_title(path), Some(path.to_path_buf()), "", enc, eol, lang_for(path)),
                Err(e) => {
                    if e.kind() != std::io::ErrorKind::Interrupted {
                        ui.error(&format!("Cannot restore \"{}\": {e}. Its recovery entry has been retained.", st.title));
                    }
                    return None;
                }
            }
        } else {
            let entry = st.lang.as_deref().and_then(|l| lang::LANGUAGES.iter().find(|(n, _)| *n == l));
            let idx = self.open_doc(st.title.clone(), None, "", enc, eol, entry.map_or("null", |e| e.1));
            if let Some(e) = entry {
                self.tabs[idx].lang_label = e.0;
            }
            idx
        };
        Some(idx)
    }

    /// Restore a page from its complete saved content, or report and retain an unreadable disk-only entry.
    fn restore_page(&mut self, ui: &dyn Ui, st: &SessionTab, path: Option<PathBuf>) {
        let disk = path.as_ref().map(|p| {
            let bytes = ui.read_file(p)?;
            if st.kind == "image" {
                crate::image::for_page(&bytes)
                    .map(|b| crate::image::to_content(&b))
                    .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "The image could not be decoded"))
            } else {
                Ok(doc::decode(&bytes).0)
            }
        });
        let disk = match disk.transpose() {
            Ok(content) => content,
            Err(e) => {
                if st.text.is_none() {
                    if e.kind() != std::io::ErrorKind::Interrupted {
                        ui.error(&format!("Cannot restore \"{}\": {e}. Its recovery entry has been retained.", st.title));
                    }
                    self.parked.push(st.clone());
                    return;
                }
                None
            }
        };
        let Some(content) = st.text.clone().or_else(|| disk.clone()) else {
            ui.error(&format!("Cannot restore \"{}\": no recovery content or readable file. Its entry has been retained.", st.title));
            self.parked.push(st.clone());
            return;
        };
        let valid = if st.kind == "image" {
            crate::textools::base64_decode(&content).is_ok_and(|bytes| crate::image::sniff_mime(&bytes).is_some())
        } else {
            serde_json::from_str::<serde_json::Value>(&content).is_ok_and(|value| value.is_object())
        };
        if !valid {
            ui.error(&format!("Cannot restore \"{}\": its page content is damaged. The original entry has been retained.", st.title));
            self.parked.push(st.clone());
            return;
        }
        let dirty = st.text.is_some() && disk.as_deref() != Some(&content);
        let i = if st.kind == "image" {
            self.open_image(st.title.clone(), path, content, dirty)
        } else {
            self.open_whiteboard(st.title.clone(), path, content, dirty)
        };
        self.tabs[i].pinned = st.pinned;
        self.tabs[i].favourite = st.favourite;
        self.tabs[i].color = st.color;
    }

    /// Open the tabs described by `s` (skipping files that are already open).
    pub(super) fn restore_tabs(&mut self, ui: &dyn Ui, s: &Session) {
        // Once the user declines to unlock, the other protected tabs are skipped without asking again.
        let mut declined = false;
        for st in &s.tabs {
            let path = st.path.as_ref().map(PathBuf::from);
            if let Some(p) = &path
                && self.tabs.iter().any(|t| t.path.as_deref().is_some_and(|q| same_path(q, p)))
            {
                if st.text.is_some() {
                    self.parked.push(st.clone());
                }
                continue;
            }
            if matches!(st.kind.as_str(), "image" | "whiteboard") {
                self.restore_page(ui, st, path);
                continue;
            }
            self.restore_text(ui, st, path.as_deref(), &mut declined);
        }
    }

    fn restore_text(&mut self, ui: &dyn Ui, st: &SessionTab, path: Option<&Path>, declined: &mut bool) {
        let (enc, eol) = (Enc::from_key(&st.enc), Eol::from_key(&st.eol));
        // Unsaved text of a protected tab comes back from its encrypted copy.
        let mut saved_text = st.text.clone();
        let mut encrypted = st.encrypted;
        if st.encrypted {
            saved_text = None;
            if let Some(env) = st.text.as_deref().and_then(|t| crypto::parse_envelope(t.as_bytes())) {
                // Not unlocked: the tab stays closed, and its saved entry (unsaved text and all) is kept.
                saved_text = (!*declined).then(|| self.decrypt_for(ui, &env, &st.title)).flatten();
                if saved_text.is_none() {
                    *declined = true;
                    self.parked.push(st.clone());
                    return;
                }
            } else if st.text.is_some() {
                ui.error(&format!("Cannot restore \"{}\": its encrypted recovery data is damaged. The entry has been retained unchanged.", st.title));
                self.parked.push(st.clone());
                return;
            }
        }
        let Some(idx) = self.restore_doc(ui, st, path, saved_text.is_some(), enc, eol, declined, &mut encrypted) else {
            self.parked.push(st.clone());
            return;
        };
        if let Some(text) = &saved_text {
            // Replacing content after the save point leaves the tab dirty, as it was.
            sci::set_text(&self.sci, text);
        }
        let t = &mut self.tabs[idx];
        t.encrypted = encrypted;
        t.pinned = st.pinned;
        t.favourite = st.favourite;
        t.color = st.color;
        t.caret = st.caret;
        t.top = st.top;
    }
}
