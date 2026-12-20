//! Key lifecycle flows behind the encryption forms: creating a profile, changing the password, recovery keys and import.
//! Slow key derivation runs on a worker; a profile is persisted only after the user confirms the recovery key was saved.
use super::{Application, documents_protect::Secret};
use gpui_kit::{Context, Window};
use notepp_core::crypto::{self, Dek, Profile};
use notepp_ui_gpui::contract::dialog::{FileFilter, FileRequest, Request, Response};
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};
use std::{io, rc::Rc};

const TEXT: usize = 17;
const COPY: usize = 18;
const SAVE: usize = 19;
const SAVED: usize = 16;
const PROFILE_LIMIT: u64 = 1024 * 1024;

/// What the recovery-key dialog commits once the user confirms.
#[derive(Clone)]
enum Commit {
    New(Profile, Dek),
    Replace(Profile, Dek),
    Regenerate(Profile),
}

impl Commit {
    fn profile(&self) -> &Profile {
        match self {
            Self::New(profile, _) | Self::Replace(profile, _) | Self::Regenerate(profile) => profile,
        }
    }
}

impl Application {
    pub(super) fn create_profile(&mut self, password: Secret, window: &mut Window, cx: &mut Context<Self>) {
        let replace = self.documents.keys.has_profile();
        self.report("Creating the encryption profile...", cx);
        self.spawn_job(
            move || crypto::create_profile(password.expose()),
            move |app, result, window, cx| match result {
                Ok((profile, dek, key)) => {
                    let commit = if replace { Commit::Replace(profile, dek) } else { Commit::New(profile, dek) };
                    app.recovery_form(commit, Rc::new(Secret::new(key)), window, cx);
                }
                Err(error) => app.report(format!("Cannot set up encryption: {error}"), cx),
            },
            window,
            cx,
        );
    }

    pub(super) fn apply_new_password(&mut self, password: Secret, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(profile), Some(dek)) = (self.documents.keys.profile().cloned(), self.documents.keys.dek().cloned()) else {
            return self.report("Unlock encryption before changing the password.", cx);
        };
        let work = move || {
            let mut profile = profile;
            crypto::set_password(&mut profile, &dek, password.expose()).map(|()| profile)
        };
        self.spawn_job(
            work,
            |app, result, _, cx| match result.map_err(|error| error.to_string()).and_then(|profile| app.save_profile(profile)) {
                Ok(()) => app.report("The encryption password was changed.", cx),
                Err(error) => app.report(format!("Cannot change the password: {error}"), cx),
            },
            window,
            cx,
        );
    }

    fn save_profile(&mut self, profile: Profile) -> Result<(), String> {
        self.documents.keys.adopt_profile(&self.profile, profile).map_err(|error| error.to_string())
    }

    pub(super) fn regenerate_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_discard("Create a new recovery key?", "The old recovery key stops working.", window, cx, |app, window, cx| {
            let (Some(profile), Some(dek)) = (app.documents.keys.profile().cloned(), app.documents.keys.dek().cloned()) else {
                return app.report("Unlock encryption first.", cx);
            };
            let work = move || {
                let mut profile = profile;
                crypto::regenerate_recovery(&mut profile, &dek).map(|key| (profile, key))
            };
            app.spawn_job(
                work,
                |app, result, window, cx| match result {
                    Ok((profile, key)) => app.recovery_form(Commit::Regenerate(profile), Rc::new(Secret::new(key)), window, cx),
                    Err(error) => app.report(format!("Cannot create a recovery key: {error}"), cx),
                },
                window,
                cx,
            );
        });
    }

    /// Show the recovery key once; the profile is saved only after "I have saved my recovery key" is ticked.
    fn recovery_form(&mut self, commit: Commit, key: Rc<Secret>, window: &mut Window, cx: &mut Context<Self>) {
        let print = commit.profile().fingerprint.clone();
        let rule = "=".repeat(41);
        let text = format!(
            "Note++ Recovery Key\nProfile fingerprint: {}\n{rule}\n{}\n{rule}\n\nAnyone with this code can decrypt your protected notes. Store it in a password manager or a safe place.",
            crypto::display_fingerprint(&print),
            key.expose()
        );
        let ctls = vec![
            ctl(TEXT, Kind::MultiEdit(true), &text, 12, 10, 496, 150),
            ctl(COPY, Kind::Button, "Copy key", 12, 170, 110, 26),
            ctl(SAVE, Kind::Button, "Save recovery.json...", 130, 170, 170, 26),
            ctl(SAVED, Kind::Check, "I have saved my recovery key", 12, 208, 496, 22),
        ];
        let spec = Spec { title: "Your recovery key", size: (520, 290), ctls, ok: "Done", buttons: None, on_change: None, on_apply: None };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Changed(id) => app.recovery_button(*id, &print, &key, window, cx),
                FormEvent::Applied(values) if !values.checked(SAVED) => {
                    app.report("Tick \"I have saved my recovery key\" first; nothing is stored until then.", cx);
                }
                FormEvent::Applied(_) => {
                    host.close(app, window, cx);
                    app.commit_profile(commit.clone(), window, cx);
                }
                FormEvent::Cancelled => {
                    host.close(app, window, cx);
                    app.report("Cancelled; the encryption profile was not changed.", cx);
                }
            },
            window,
            cx,
        );
    }

    fn recovery_button(&mut self, id: usize, print: &str, key: &Secret, window: &mut Window, cx: &mut Context<Self>) {
        if id == COPY {
            let copied = crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, key.expose()));
            match copied {
                Ok(()) => self.report("Recovery key copied.", cx),
                Err(error) => self.report(format!("The clipboard could not be written: {error}"), cx),
            }
        } else if id == SAVE {
            let contents = crypto::recovery_file(print, key.expose());
            let mut request = FileRequest::new("Save recovery key", vec![FileFilter::new("JSON", &["*.json"])]);
            request.name = "recovery.json".into();
            self.present(
                Request::Save(request),
                move |app, result, window, cx| match result {
                    Ok(Response::Saved(Some(selection))) => {
                        let (path, contents) = (selection.path, contents.clone());
                        app.spawn_job(
                            move || std::fs::write(&path, contents),
                            |app, result, _, cx| match result {
                                Ok(()) => app.report("Recovery key saved.", cx),
                                Err(error) => app.report(format!("Cannot save the recovery key: {error}"), cx),
                            },
                            window,
                            cx,
                        );
                    }
                    Ok(_) => {}
                    Err(error) => app.report(error, cx),
                },
                window,
                cx,
            );
        }
    }

    fn commit_profile(&mut self, commit: Commit, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.profile.clone();
        let keys = &mut self.documents.keys;
        let result = match commit {
            Commit::New(profile, dek) => keys.adopt_new(&dir, profile, dek),
            Commit::Replace(profile, dek) => keys.adopt_replacement(&dir, profile, dek),
            Commit::Regenerate(profile) => keys.adopt_profile(&dir, profile),
        };
        match result {
            Ok(()) => {
                self.report("The encryption profile was saved.", cx);
                self.restore_locked(window, cx);
            }
            Err(error) => self.report(format!("Cannot save the encryption profile: {error}"), cx),
        }
    }

    pub(super) fn import_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut request =
            FileRequest::new("Import encryption profile", vec![FileFilter::new("Encryption profile", &["*.json"]), FileFilter::new("All files", &["*"])]);
        request.multiple = false;
        self.present(
            Request::Open(request),
            |app, result, window, cx| match result {
                Ok(Response::Files(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => app.read_profile(path, window, cx),
                    None => app.report("No profile was selected.", cx),
                },
                Ok(Response::Files(None)) => {}
                Ok(_) => app.report("Unexpected response from the Open dialog.", cx),
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn read_profile(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let work = move || -> io::Result<Profile> {
            if std::fs::metadata(&path)?.len() > PROFILE_LIMIT {
                return Err(io::Error::other("That file is too large to be an encryption profile."));
            }
            let text = std::fs::read_to_string(&path)?;
            Profile::parse(&text).ok_or_else(|| io::Error::other("That file is not a Note++ encryption profile."))
        };
        self.spawn_job(
            work,
            |app, result, window, cx| match result {
                Ok(profile) if app.documents.keys.has_profile() => {
                    let profile = Rc::new(profile);
                    app.ask_discard(
                        "Replace the encryption profile?",
                        "Replace the current encryption profile with the imported one?",
                        window,
                        cx,
                        move |app, window, cx| app.finish_import((*profile).clone(), window, cx),
                    );
                }
                Ok(profile) => app.finish_import(profile, window, cx),
                Err(error) => app.report(format!("Cannot import the profile: {error}"), cx),
            },
            window,
            cx,
        );
    }

    fn finish_import(&mut self, profile: Profile, window: &mut Window, cx: &mut Context<Self>) {
        match self.documents.keys.adopt_imported(&self.profile, profile) {
            Ok(()) => {
                self.report("Profile imported; unlock it with its password or recovery key.", cx);
                self.unlock_form(super::documents_forms::Then::Nothing, "", window, cx);
            }
            Err(error) => self.report(format!("Cannot import the profile: {error}"), cx),
        }
    }
}
