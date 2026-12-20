use super::{Application, Page, preferences};
use crate::storage;
use gpui_kit::{AppContext as _, AsyncWindowContext, Context, WeakEntity, Window};
use std::{collections::HashSet, io, path::PathBuf, time::Duration};

#[derive(Default)]
pub(super) struct Recovery {
    pub changed: bool,
    writing: bool,
    pub phase: Phase,
    pub last_error: Option<String>,
    timer: Option<gpui_kit::Task<()>>,
}

#[derive(Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Unavailable,
    Active,
    Stopping,
}

impl Application {
    pub(super) fn startup(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let (profile, session) = (self.profile.clone(), self.session_dir.clone());
        self.run_job(
            "Restoring the GPUI workspace...",
            false,
            window,
            cx,
            move |_| {
                let configuration = preferences::load(&profile)?;
                let primary = storage::restore(&session)?;
                // Crashed children are only claimed once the primary recovery has been read successfully.
                let (claimed, mut notes) = storage::claim_stale(&profile, &session);
                let merged = storage::merge_stale(primary, claimed);
                notes.extend(merged.notes);
                Ok((configuration, merged.snapshot, super::documents_protect::Keys::load(&profile), merged.leases, notes))
            },
            move |app, (configuration, snapshot, keys, leases, notes), window, cx| {
                app.documents.stale = leases;
                for note in notes {
                    app.report(note, cx);
                }
                let damage = keys.damage().map(str::to_owned);
                app.documents.keys = keys;
                if let Err(error) = app.apply_configuration(configuration, cx) {
                    app.report(error, cx);
                    return;
                }
                if let Some(snapshot) = snapshot {
                    app.restore_snapshot(snapshot, window, cx);
                }
                if app.pages.is_empty() {
                    app.new_document("", None, window, cx);
                }
                app.recovery.phase = Phase::Active;
                app.start_recovery(window, cx);
                app.message = "Ready. GPUI application; isolated profile.".into();
                app.configure_chrome(cx);
                app.bind_commands(cx);
                app.layout_restore(window, cx);
                if let Some(error) = damage {
                    app.report(format!("The encryption profile cannot be read and was left untouched: {error}"), cx);
                }
                if !paths.is_empty() {
                    app.open_paths(paths, window, cx);
                }
                app.sync(cx);
            },
        );
    }

    /// Recreate the recovered tabs under their stored identities; sealed (protected) documents wait for the key.
    fn restore_snapshot(&mut self, snapshot: storage::Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let active = snapshot.active;
        self.next_id = self.next_id.max(snapshot.next_identity);
        let stored = snapshot.documents.iter().map(|document| document.identity).chain(snapshot.media_identity.iter().copied()).collect::<Vec<_>>();
        let mut ids = self.open_identities(stored, cx);
        let identities = snapshot.media_identity;
        let media = snapshot.media.into_iter().enumerate().map(|(index, recovery)| (identities.get(index).copied().unwrap_or(0), recovery)).collect();
        self.documents.lists = super::documents::Lists::from_stored(&snapshot.lists);
        // Protected documents stay sealed until encryption is unlocked; they are never shown or decrypted here.
        let (sealed, plain): (Vec<_>, Vec<_>) = snapshot.documents.into_iter().partition(|document| document.meta.protected);
        self.documents.locked = sealed;
        for document in plain {
            self.next_id = ids.claim(document.identity).unwrap_or(self.next_id);
            self.new_document(&document.text, document.path, window, cx);
            if let Some(Page::Document(doc)) = self.pages.get_mut(self.active) {
                doc.encoding = notepp_core::doc::Enc::from_key(&document.encoding);
                doc.baseline = document.baseline;
                doc.meta = document.meta;
                if document.dirty {
                    doc.editor.update(cx, |editor, _| editor.model.mark_unsaved());
                }
            }
        }
        self.restore_media_list(media, &mut ids, window, cx);
        if active < self.pages.len() {
            self.select(active, window, cx);
        }
    }

    fn start_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recovery.timer = Some(cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let ready = cx.update(|_, cx| {
                    entity.update(cx, |app, _| {
                        if app.recovery.phase != Phase::Active || app.recovery.writing || !app.recovery.changed || app.busy() {
                            return false;
                        }
                        app.recovery.changed = false;
                        app.recovery.writing = true;
                        true
                    })
                });
                match ready {
                    Ok(Ok(true)) => {}
                    Ok(Ok(false)) => continue,
                    _ => break,
                }
                let result = persist(&entity, cx, HashSet::new()).await;
                if cx
                    .update(|_, cx| {
                        entity.update(cx, |app, cx| {
                            app.recovery.writing = false;
                            match result {
                                Ok(()) if app.recovery.last_error.take().is_some() => app.report("Recovery checkpointing resumed.", cx),
                                Ok(()) => {}
                                Err(error) => {
                                    app.recovery.changed = true;
                                    let message = format!("Recovery failed: {error}");
                                    if app.recovery.last_error.as_ref() != Some(&message) {
                                        app.recovery.last_error = Some(message.clone());
                                        app.report(message, cx);
                                    }
                                }
                            }
                        })
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    pub(super) fn checkpoint_exit(&mut self, discard: HashSet<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.recovery.phase == Phase::Unavailable {
            self.exit_without_recovery(window, cx);
            return;
        }
        self.recovery.phase = Phase::Stopping;
        self.editors_busy(true, cx);
        self.message = "Saving the final workspace checkpoint...".into();
        self.sync(cx);
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            loop {
                let writing = cx.update(|_, cx| entity.update(cx, |app, _| app.recovery.writing));
                match writing {
                    Ok(Ok(true)) => cx.background_executor().timer(Duration::from_millis(10)).await,
                    Ok(Ok(false)) => break,
                    _ => return,
                }
            }
            let result = persist(&entity, cx, discard).await;
            let outcome = match result {
                Ok(()) => flush_layout(&entity, cx).await,
                Err(error) => Err(format!("Cannot save the final recovery checkpoint; the window remains open: {error}")),
            };
            if let Err(error) = cx.update(|window, cx| {
                entity.update(cx, |app, cx| match outcome {
                    Ok(()) => app.leave(true, window, cx),
                    Err(message) => {
                        app.recovery.phase = Phase::Active;
                        app.editors_busy(false, cx);
                        app.report(message, cx);
                    }
                })
            }) {
                eprintln!("Cannot finish application shutdown: {error}");
            }
        }));
    }

    /// The final step of an exit: float windows must release their hosts first. A refusal keeps every page and the main window and
    /// resumes normal operation (`checkpointed` exits had entered the stopping phase).
    fn leave(&mut self, checkpointed: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.layout_close_floats_for_exit(cx) {
            Ok(()) => window.remove_window(),
            Err(error) => {
                if checkpointed {
                    self.recovery.phase = Phase::Active;
                    self.recovery.changed = true;
                    self.editors_busy(false, cx);
                }
                self.report(format!("The exit was cancelled; a floating page could not be released safely: {error}"), cx);
            }
        }
    }
}

impl Application {
    /// Leaving without touching recovery still writes the window layout first; a layout failure keeps the window open.
    fn exit_after_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let outcome = flush_layout(&entity, cx).await;
            if let Err(error) = cx.update(|window, cx| {
                entity.update(cx, |app, cx| match outcome {
                    Ok(()) => app.leave(false, window, cx),
                    Err(message) => app.report(message, cx),
                })
            }) {
                eprintln!("Cannot finish application shutdown: {error}");
            }
        }));
    }

    fn exit_without_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Reply, Request, Response};
        self.present(
            Request::Message(Message {
                title: "Recovery was not loaded".into(),
                text: "The previous recovery could not be loaded and will not be overwritten. Exit without updating recovery?".into(),
                icon: Icon::Warning,
                buttons: Buttons::YesNo { safe_no: true },
            }),
            |app, response, window, cx| match response {
                Ok(Response::Message(Reply::Yes)) => app.exit_after_layout(window, cx),
                Ok(Response::Message(_)) => {}
                other => app.report(format!("Cannot confirm exit without recovery: {other:?}"), cx),
            },
            window,
            cx,
        );
    }
}

/// Writes the final window layout off the UI thread; the exit waits for it and a failure keeps the window open.
async fn flush_layout(entity: &WeakEntity<Application>, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let task = cx.update(|_, cx| entity.update(cx, Application::layout_flush)).map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
    match task {
        Some(task) => task.await.map_err(|error| format!("Cannot save the window layout; the window remains open: {error}")),
        None => Ok(()),
    }
}

async fn persist(entity: &WeakEntity<Application>, cx: &mut AsyncWindowContext, discard: HashSet<u64>) -> io::Result<()> {
    let snapshot = capture(entity, cx, &discard).await?;
    let (configuration, profile, session, enabled, dek) = cx
        .update(|_, cx| {
            entity.update(cx, |app, _| {
                (app.configuration(), app.profile.clone(), app.session_dir.clone(), app.recovery.phase != Phase::Unavailable, app.documents.keys.dek().cloned())
            })
        })
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    if !enabled {
        return Err(io::Error::other("Recovery did not load successfully; refusing to replace the previous checkpoint."));
    }
    cx.background_spawn(async move {
        let mut snapshot = snapshot;
        storage::seal(&mut snapshot, dek.as_ref())?;
        storage::checkpoint(&session, &snapshot)?;
        preferences::save(&profile, &configuration)
    })
    .await?;
    finish_stale(entity, cx).await
}

/// Once a checkpoint that contains the recovered children is on disk, their session files are removed and their leases released.
async fn finish_stale(entity: &WeakEntity<Application>, cx: &mut AsyncWindowContext) -> io::Result<()> {
    let leases =
        cx.update(|_, cx| entity.update(cx, |app, _| std::mem::take(&mut app.documents.stale))).map_err(io::Error::other)?.map_err(io::Error::other)?;
    if leases.is_empty() {
        return Ok(());
    }
    let dirs = leases.iter().map(|lease| lease.dir.clone()).collect::<Vec<_>>();
    let notes = cx.background_spawn(async move { storage::discard_stale(&dirs) }).await;
    drop(leases);
    if notes.is_empty() { Ok(()) } else { Err(io::Error::other(notes.join("; "))) }
}

async fn capture(entity: &WeakEntity<Application>, cx: &mut AsyncWindowContext, discard: &HashSet<u64>) -> io::Result<storage::Snapshot> {
    let (ids, selected) = cx
        .update(|_, cx| {
            entity.update(cx, |app, _| {
                let ids = app
                    .pages
                    .iter()
                    .filter_map(|page| match page {
                        Page::Document(doc) if !discard.contains(&doc.id) => Some(doc.id),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let selected = app.document().map(|doc| doc.id).or(app.last_document);
                (ids, selected)
            })
        })
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    let mut documents = Vec::new();
    let mut active = 0;
    for id in ids {
        cx.background_executor().timer(Duration::from_millis(1)).await;
        let document = cx
            .update(|_, cx| {
                entity.update(cx, |app, cx| {
                    app.document_index(id).and_then(|index| match &app.pages[index] {
                        Page::Document(doc) => Some(storage::Document {
                            path: doc.path.clone(),
                            text: doc.editor.read(cx).model.text(),
                            encoding: doc.encoding.key().into(),
                            dirty: doc.editor.read(cx).model.is_dirty(),
                            baseline: doc.baseline.clone(),
                            meta: doc.meta.clone(),
                            identity: doc.id,
                        }),
                        _ => None,
                    })
                })
            })
            .map_err(io::Error::other)?
            .map_err(io::Error::other)?;
        if let Some(document) = document {
            if selected == Some(id) {
                active = documents.len();
            }
            documents.push(document);
        }
    }
    let (lists, locked) = cx
        .update(|_, cx| entity.update(cx, |app, _| (app.documents.lists.stored(), app.documents.locked.clone())))
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    // Documents restored while locked stay sealed and are written back untouched.
    documents.extend(locked);
    let (media, media_identity) =
        cx.update(|_, cx| entity.update(cx, |app, cx| app.capture_media(cx, discard))).map_err(io::Error::other)?.map_err(io::Error::other)??;
    let next_identity = cx.update(|_, cx| entity.update(cx, |app, _| app.next_id)).map_err(io::Error::other)?.map_err(io::Error::other)?;
    Ok(storage::Snapshot { documents, active, lists, media, media_identity, next_identity })
}
