//! Masked Kit forms for encryption: the settings hub, set up, unlock (password or recovery key) and password choice.
use super::{Application, documents_protect::Secret};
use gpui_kit::{Context, Window};
use notepp_core::crypto;
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};
use std::rc::Rc;

const INTRO: usize = 10;
const PASSWORD: usize = 11;
const CONFIRM: usize = 13;
const RECOVERY: usize = 14;
const SETUP: usize = 30;
const LOCKING: usize = 31;
const CHANGE: usize = 32;
const NEW_KEY: usize = 33;
const IMPORT: usize = 34;
const MIN_PASSWORD: usize = 8;

/// What continues after a successful unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    Nothing,
    Encrypt,
}

type Chosen = Rc<dyn Fn(&mut Application, Secret, &mut Window, &mut Context<Application>)>;

impl Application {
    /// The encryption settings hub (original Settings > Security).
    pub(super) fn encryption_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.encryption_ready(cx) {
            return;
        }
        let keys = &self.documents.keys;
        let status = match (keys.fingerprint(), keys.unlocked()) {
            (None, _) => "Encryption is not set up. One password protects all your encrypted files.".to_owned(),
            (Some(print), unlocked) => format!("Profile {print}: {}.", if unlocked { "unlocked" } else { "locked" }),
        };
        let lock = if keys.unlocked() { "Lock" } else { "Unlock..." };
        let ctls = vec![
            ctl(INTRO, Kind::Label, &status, 12, 10, 416, 40),
            ctl(SETUP, Kind::Button, "Set up encryption...", 12, 60, 200, 26),
            ctl(LOCKING, Kind::Button, lock, 220, 60, 200, 26),
            ctl(CHANGE, Kind::Button, "Change password...", 12, 96, 200, 26),
            ctl(NEW_KEY, Kind::Button, "New recovery key...", 220, 96, 200, 26),
            ctl(IMPORT, Kind::Button, "Import profile...", 12, 132, 200, 26),
        ];
        let spec = Spec { title: "Encryption", size: (440, 230), ctls, ok: "Close", buttons: None, on_change: None, on_apply: None };
        self.open_form(
            spec,
            None,
            |app, host, event, window, cx| match event {
                FormEvent::Changed(id) => {
                    let id = *id;
                    host.close(app, window, cx);
                    app.hub_action(id, window, cx);
                }
                FormEvent::Applied(_) | FormEvent::Cancelled => host.close(app, window, cx),
            },
            window,
            cx,
        );
    }

    /// False (with an explicit report) while the profile is still loading or unreadable.
    pub(super) fn encryption_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.documents.keys.loaded() {
            self.report("The encryption profile is still loading.", cx);
        } else if let Some(damage) = self.documents.keys.damage() {
            let message = format!("The encryption profile cannot be read and was left untouched: {damage}");
            self.report(message, cx);
        } else {
            return true;
        }
        false
    }

    /// A Settings > Security button (`enc_*` rows). Same flows and guards as the Encryption hub, so the effect is real.
    pub(super) fn encryption_action(&mut self, action: notepp_core::settings_pages::EncryptionAction, window: &mut Window, cx: &mut Context<Self>) {
        use notepp_core::settings_pages::EncryptionAction as A;
        if !self.encryption_ready(cx) {
            return;
        }
        let id = match action {
            A::Setup => SETUP,
            A::Lock => LOCKING,
            A::Password => CHANGE,
            A::Recovery => NEW_KEY,
            A::Import => IMPORT,
        };
        self.hub_action(id, window, cx);
    }

    fn hub_action(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (has, unlocked) = (self.documents.keys.has_profile(), self.documents.keys.unlocked());
        match id {
            SETUP if has => self.ask_discard(
                "Replace the encryption profile?",
                "Files protected by the current profile can no longer be opened unless you restore it. Only continue if you have no encrypted files or keep a copy of the old profile.",
                window,
                cx,
                |app, window, cx| app.setup_form("", window, cx),
            ),
            SETUP => self.setup_form("", window, cx),
            LOCKING if unlocked => self.lock_encryption(cx),
            LOCKING | CHANGE | NEW_KEY if !has => self.report("Encryption is not set up yet. Set it up or import a profile first.", cx),
            LOCKING => self.unlock_form(Then::Nothing, "", window, cx),
            CHANGE | NEW_KEY if !unlocked => self.unlock_form(Then::Nothing, "Unlock encryption first, then repeat the action.", window, cx),
            CHANGE => self.change_password_form("", window, cx),
            NEW_KEY => self.regenerate_recovery(window, cx),
            IMPORT => self.import_profile(window, cx),
            _ => {}
        }
    }

    pub(super) fn setup_form(&mut self, problem: &str, window: &mut Window, cx: &mut Context<Self>) {
        let intro = "Choose a password for your encrypted files. If you forget it AND lose your recovery key they are gone for good; there is no backdoor.";
        let chosen: Chosen = Rc::new(Application::create_profile);
        self.password_form("Set up encryption", intro, problem, &chosen, window, cx);
    }

    fn change_password_form(&mut self, problem: &str, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Chosen = Rc::new(Application::apply_new_password);
        self.password_form(
            "Change password",
            "Choose a new password. Encrypted files are not touched; only the key's wrapping changes.",
            problem,
            &chosen,
            window,
            cx,
        );
    }

    /// Ask twice for a new password (at least 8 characters); on a mistake the form returns with the problem named.
    pub(super) fn password_form(&mut self, title: &'static str, intro: &str, problem: &str, chosen: &Chosen, window: &mut Window, cx: &mut Context<Self>) {
        let text = if problem.is_empty() { intro.to_owned() } else { format!("{problem}\n{intro}") };
        let ctls = vec![
            ctl(INTRO, Kind::Label, &text, 12, 10, 416, 70),
            ctl(12, Kind::Label, "Password:", 12, 88, 90, 18),
            ctl(PASSWORD, Kind::Password, "", 110, 84, 318, 26),
            ctl(15, Kind::Label, "Confirm:", 12, 122, 90, 18),
            ctl(CONFIRM, Kind::Password, "", 110, 118, 318, 26),
        ];
        let spec = Spec { title, size: (440, 220), ctls, ok: "OK", buttons: None, on_change: None, on_apply: None };
        let retry = (title, intro.to_owned(), chosen.clone());
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let (first, second) = (Secret::new(values.text(PASSWORD)), values.text(CONFIRM).to_owned());
                    host.close(app, window, cx);
                    match password_problem(first.expose(), &second) {
                        Some(problem) => app.password_form(retry.0, &retry.1, problem, &retry.2, window, cx),
                        None => (retry.2)(app, first, window, cx),
                    }
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    /// Ask for the password, or the recovery key; a wrong answer reopens the form so the user can retry.
    pub(super) fn unlock_form(&mut self, then: Then, problem: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.encryption_ready(cx) {
            return;
        }
        if !self.documents.keys.has_profile() {
            return self.setup_form("", window, cx);
        }
        let intro = if problem.is_empty() { "Enter your encryption password." } else { problem };
        let ctls = vec![
            ctl(INTRO, Kind::Label, intro, 12, 10, 416, 40),
            ctl(PASSWORD, Kind::Password, "", 12, 56, 416, 26),
            ctl(RECOVERY, Kind::Check, "I forgot my password: use my recovery key", 12, 92, 416, 22),
        ];
        let spec = Spec { title: "Unlock encryption", size: (440, 190), ctls, ok: "Unlock", buttons: None, on_change: None, on_apply: None };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let (typed, recovery) = (Secret::new(values.text(PASSWORD)), values.checked(RECOVERY));
                    host.close(app, window, cx);
                    app.try_unlock(typed, recovery, then, window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    fn try_unlock(&mut self, typed: Secret, recovery: bool, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.documents.keys.profile().cloned() else {
            return self.report("Encryption is not set up.", cx);
        };
        self.report("Unlocking...", cx);
        let work = move || {
            if recovery {
                let key = crypto::recovery_key_from_file(typed.expose()).unwrap_or_else(|| typed.expose().to_owned());
                crypto::unlock_with_recovery(&profile, &key)
            } else {
                crypto::unlock_with_password(&profile, typed.expose())
            }
        };
        self.spawn_job(
            work,
            move |app, result, window, cx| match result {
                Ok(dek) => {
                    app.documents.keys.adopt_unlocked(dek);
                    app.report("Encryption unlocked.", cx);
                    app.restore_locked(window, cx);
                    if recovery {
                        let chosen: Chosen = Rc::new(Application::apply_new_password);
                        app.password_form("Choose a new password", "You unlocked with your recovery key. Choose a new password now.", "", &chosen, window, cx);
                    } else if then == Then::Encrypt {
                        app.set_protected(true, window, cx);
                    }
                }
                Err(error) => app.unlock_form(then, &error.to_string(), window, cx),
            },
            window,
            cx,
        );
    }
}

fn password_problem(first: &str, second: &str) -> Option<&'static str> {
    if first.chars().count() < MIN_PASSWORD {
        Some("The password must have at least 8 characters.")
    } else if first != second {
        Some("The two passwords are not the same.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::password_problem;

    #[test]
    fn passwords_need_length_and_a_matching_confirmation() {
        assert!(password_problem("short", "short").is_some());
        assert!(password_problem("long enough", "different one").is_some());
        assert!(password_problem("long enough", "long enough").is_none());
    }
}
