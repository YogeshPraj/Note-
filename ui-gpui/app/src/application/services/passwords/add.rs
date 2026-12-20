//! Adding a login to the vault, with the password generator (Bitwarden's own, so there is no generator of our own to get wrong).
use super::Secret;
use crate::application::{Application, services::dialog::FormHost};
use gpui_kit::{Context, Window};
use notepp_core::bitwarden::{self, GenOpts, NewItem};
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};

const TITLE: usize = 240;
const USERNAME: usize = 241;
const PASSWORD: usize = 242;
const URL: usize = 243;
const NOTES: usize = 244;
const LENGTH: usize = 245;
const UPPER: usize = 246;
const LOWER: usize = 247;
const DIGITS: usize = 248;
const SYMBOLS: usize = 249;
pub(super) const GENERATE: usize = 250;
const SHOW: usize = 251;

/// The generator options typed into the form; an unreadable length falls back to the default.
fn options(length: &str, flags: [bool; 4]) -> GenOpts {
    let [upper, lower, digits, symbols] = flags;
    GenOpts { length: length.trim().parse().unwrap_or(GenOpts::default().length), upper, lower, digits, symbols }
}

impl Application {
    pub(super) fn vault_add_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut ctls = Vec::new();
        for (index, (label, id)) in [("Title:", TITLE), ("Username:", USERNAME), ("Password:", PASSWORD), ("Address (URL):", URL)].into_iter().enumerate() {
            let y = i32::try_from(index).map_or(0, |index| 10 + index * 52);
            ctls.push(ctl(300 + id, Kind::Label, label, 12, y, 300, 18));
            let kind = if id == PASSWORD { Kind::Password } else { Kind::Edit };
            ctls.push(ctl(id, kind, "", 12, y + 20, if id == PASSWORD { 380 } else { 560 }, 26));
        }
        ctls.push(ctl(GENERATE, Kind::Button, "Generate", 400, 134, 172, 26));
        ctls.push(ctl(SHOW, Kind::Check, "Show password", 400, 162, 172, 22));
        ctls.push(ctl(LENGTH, Kind::Edit, "20", 12, 224, 50, 26));
        for (id, label, x) in [(UPPER, "A-Z", 72), (LOWER, "a-z", 132), (DIGITS, "0-9", 192), (SYMBOLS, "!@#", 252)] {
            ctls.push(ctl(id, Kind::Check, label, x, 226, 56, 22));
        }
        ctls.push(ctl(300 + NOTES, Kind::Label, "Notes:", 12, 262, 300, 18));
        ctls.push(ctl(NOTES, Kind::MultiEdit(false), "", 12, 282, 560, 80));
        let spec = Spec { title: "Add to vault", size: (590, 430), ctls, ok: "Add", buttons: None, on_change: None, on_apply: None };
        let host = self.open_form(
            spec,
            None,
            |app, host, event, window, cx| match event {
                FormEvent::Changed(id) if *id == GENERATE => app.vault_generate(host, window, cx),
                FormEvent::Changed(id) if *id == SHOW => {
                    let shown = host.form.update(cx, |form, cx| form.checked(SHOW).and_then(|shown| form.set_masked(PASSWORD, !shown, window, cx)));
                    if let Err(error) = shown {
                        app.report(format!("The password field could not be changed: {error}"), cx);
                    }
                }
                FormEvent::Changed(_) => {}
                FormEvent::Applied(values) => {
                    let item = NewItem {
                        title: values.text(TITLE).to_owned(),
                        username: values.text(USERNAME).to_owned(),
                        password: values.text(PASSWORD).to_owned(),
                        url: values.text(URL).to_owned(),
                        notes: values.text(NOTES).to_owned(),
                    };
                    app.vault_add(host, item, window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
            },
            window,
            cx,
        );
        if let Some(host) = host {
            host.form.update(cx, |form, cx| [UPPER, LOWER, DIGITS].iter().for_each(|id| drop(form.set_checked(*id, true, cx))));
        }
    }

    fn vault_generate(&mut self, host: &FormHost, window: &mut Window, cx: &mut Context<Self>) {
        let form = host.form.read(cx);
        let flags = [UPPER, LOWER, DIGITS, SYMBOLS].map(|id| form.checked(id).unwrap_or(false));
        let wanted = options(&form.text(LENGTH, cx).unwrap_or_default(), flags);
        if !flags.contains(&true) {
            self.report("Pick at least one kind of character", cx);
            return;
        }
        let host = host.clone();
        self.spawn_job(
            move || bitwarden::generate(&wanted).map(Secret::new),
            move |app, result, window, cx| match result {
                Ok(secret) => {
                    host.form.update(cx, |form, cx| form.set_text(PASSWORD, secret.expose(), window, cx)).ok();
                }
                Err(error) => app.report(format!("No password was generated: {error}"), cx),
            },
            window,
            cx,
        );
    }

    fn vault_add(&mut self, host: &FormHost, item: NewItem, window: &mut Window, cx: &mut Context<Self>) {
        if item.title.trim().is_empty() {
            self.report("Give the item a title", cx);
            return;
        }
        host.close(self, window, cx);
        self.report("Adding to the vault...", cx);
        self.spawn_job(
            move || bitwarden::create_item(&item),
            |app, result, _, cx| app.report(result.map_or_else(|error| format!("The item was not added: {error}"), |()| "Added to the vault".into()), cx),
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_length_falls_back_to_the_default_when_unreadable() {
        assert_eq!(options("abc", [true; 4]).length, GenOpts::default().length);
        assert_eq!(options(" 32 ", [true, false, false, false]).length, 32);
    }
}
