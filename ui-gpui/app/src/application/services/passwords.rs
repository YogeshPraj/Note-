//! Passwords: the Bitwarden vault through its command-line tool. Secrets live only in `Secret` values, never in logs, the
//! settings or the clipboard history, and are cleared from the clipboard after 30 seconds if still there.
use super::Application;
use gpui_kit::{Context, Window};
use notepp_core::bitwarden::{self, AuthState, Item};
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};
use std::{cell::RefCell, rc::Rc};

const EMAIL: usize = 201;
const PASSWORD: usize = 202;
const QUERY: usize = 210;
const FIND: usize = 211;
const LIST: usize = 212;
const SHOW: usize = 233;
const TOKEN: usize = 234;
const TOKEN_FIELD: usize = 236;

/// A secret value: redacted when printed and overwritten when dropped.
pub(super) struct Secret(String);

impl Secret {
    pub(super) fn new(text: String) -> Self {
        Self(text)
    }

    pub(super) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Insert,
    Copy,
}

/// Buttons of the vault dialog: id, label, field, use.
const ACTIONS: [(usize, &str, &str, Use); 5] = [
    (220, "Insert password", "password", Use::Insert),
    (221, "Insert username", "username", Use::Insert),
    (222, "Copy password", "password", Use::Copy),
    (223, "Copy username", "username", Use::Copy),
    (224, "Copy one-time code", "totp", Use::Copy),
];
const SYNC: usize = 225;
const LOCK: usize = 226;
const ADD: usize = 227;

impl Application {
    pub(super) fn passwords_lock(&mut self, cx: &mut Context<Self>) {
        bitwarden::lock();
        self.report("Passwords locked", cx);
    }

    pub(super) fn passwords_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !bitwarden::is_installed() {
            self.passwords_install(window, cx);
        } else if bitwarden::is_unlocked() {
            self.vault_form(window, cx);
        } else {
            self.spawn_job(
                bitwarden::auth_status,
                |app, auth, window, cx| app.vault_unlock_form(auth.state == AuthState::Unauthenticated, "", window, cx),
                window,
                cx,
            );
        }
    }

    fn passwords_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = format!("Passwords uses the Bitwarden command-line tool (version {}), which is not installed. Download it now?", bitwarden::BW_VERSION);
        self.confirm(
            "Passwords",
            &text,
            |app, window, cx| {
                app.report("Downloading the Bitwarden command-line tool...", cx);
                app.spawn_job(
                    || bitwarden::download(&mut |_, _| {}),
                    |app, result, window, cx| match result {
                        Ok(()) => app.passwords_open(window, cx),
                        Err(error) => app.report(format!("The download failed: {error}"), cx),
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn vault_unlock_form(&mut self, sign_in: bool, problem: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut ctls = vec![ctl(230, Kind::Label, if problem.is_empty() { "Your master password stays on this computer." } else { problem }, 12, 10, 396, 36)];
        if sign_in {
            ctls.push(ctl(231, Kind::Label, "Email:", 12, 54, 396, 18));
            ctls.push(ctl(EMAIL, Kind::Edit, "", 12, 74, 396, 26));
        }
        ctls.push(ctl(232, Kind::Label, "Master password:", 12, 108, 396, 18));
        ctls.push(ctl(PASSWORD, Kind::Password, "", 12, 128, 396, 26));
        ctls.push(ctl(SHOW, Kind::Check, "Show password", 12, 160, 190, 22));
        ctls.push(ctl(TOKEN, Kind::Button, "Use a session token...", 212, 158, 196, 26));
        let spec =
            Spec { title: "Passwords", size: (420, 260), ctls, ok: if sign_in { "Sign in" } else { "Unlock" }, buttons: None, on_change: None, on_apply: None };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let (email, password) = (values.text(EMAIL).to_owned(), Secret::new(values.text(PASSWORD).to_owned()));
                    host.close(app, window, cx);
                    app.report("Unlocking...", cx);
                    let work = move || if sign_in { bitwarden::login(&email, password.expose()) } else { bitwarden::unlock(password.expose()) };
                    app.spawn_job(work, move |app, result, window, cx| app.unlocked(sign_in, result, window, cx), window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(SHOW) => {
                    let shown = host.form.update(cx, |form, cx| form.checked(SHOW).and_then(|shown| form.set_masked(PASSWORD, !shown, window, cx)));
                    if let Err(error) = shown {
                        app.report(format!("The password field could not be changed: {error}"), cx);
                    }
                }
                FormEvent::Changed(TOKEN) => {
                    host.close(app, window, cx);
                    app.vault_token_form(sign_in, window, cx);
                }
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    /// Sign in with a session token the user made themselves (`bw unlock --raw`), so the master password never reaches Note++.
    fn vault_token_form(&mut self, sign_in: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ctls = vec![
            ctl(
                235,
                Kind::Label,
                "Paste the session token from `bw unlock --raw`. It is passed to the tool in its environment, never on a command line.",
                12,
                10,
                396,
                54,
            ),
            ctl(TOKEN_FIELD, Kind::Password, "", 12, 72, 396, 26),
        ];
        let spec = Spec { title: "Passwords: session token", size: (420, 170), ctls, ok: "Use token", buttons: None, on_change: None, on_apply: None };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let token = Secret::new(values.text(TOKEN_FIELD).to_owned());
                    host.close(app, window, cx);
                    app.report("Checking the session token...", cx);
                    let work = move || bitwarden::use_session_token(token.expose());
                    app.spawn_job(work, move |app, result, window, cx| app.unlocked(sign_in, result, window, cx), window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    fn unlocked(&mut self, sign_in: bool, result: Result<(), notepp_core::error::Error>, window: &mut Window, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.vault_form(window, cx),
            Err(error) => self.vault_unlock_form(sign_in, &format!("{error}"), window, cx),
        }
    }

    fn vault_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut ctls =
            vec![ctl(QUERY, Kind::Edit, "", 12, 10, 500, 26), ctl(FIND, Kind::Button, "Search", 520, 10, 88, 26), ctl(LIST, Kind::List, "", 12, 44, 596, 240)];
        for (index, (id, label, _, _)) in ACTIONS.iter().enumerate() {
            let x = i32::try_from(index).map_or(0, |index| 12 + (index % 4) * 150);
            ctls.push(ctl(*id, Kind::Button, label, x, if index < 4 { 292 } else { 322 }, 144, 26));
        }
        ctls.push(ctl(SYNC, Kind::Button, "Sync", 162, 322, 144, 26));
        ctls.push(ctl(LOCK, Kind::Button, "Lock", 312, 322, 144, 26));
        ctls.push(ctl(ADD, Kind::Button, "Add item...", 462, 322, 144, 26));
        let spec = Spec { title: "Passwords", size: (620, 390), ctls, ok: "", buttons: None, on_change: None, on_apply: None };
        let items: Rc<RefCell<Vec<Item>>> = Rc::new(RefCell::new(Vec::new()));
        let (stamp, shared) = (self.active_stamp(cx), items.clone());
        let host = self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Changed(id) => app.vault_event(*id, host, &shared, stamp, window, cx),
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Applied(_) => {}
            },
            window,
            cx,
        );
        if let Some(host) = host {
            self.vault_search(&host, &items, window, cx);
        }
    }
}

mod add;
mod idle;
mod vault;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints() {
        let secret = Secret::new("hunter2".into());
        assert!(!format!("{secret:?}").contains("hunter2"));
        assert_eq!(secret.expose(), "hunter2");
    }

    #[test]
    fn every_vault_button_has_its_own_id() {
        let mut ids: Vec<usize> = ACTIONS.iter().map(|action| action.0).collect();
        ids.extend([SYNC, LOCK, ADD]);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ACTIONS.len() + 3);
    }
}
