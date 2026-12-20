//! The vault dialog's actions: search, insert at the cursor (no clipboard), copy (hidden from history, cleared after 30 s
//! if unchanged), sync and lock.
use super::{ACTIONS, ADD, FIND, LIST, LOCK, QUERY, SYNC, Secret, Use};
use crate::application::{
    Application,
    services::{
        dialog::{FormHost, Target},
        error::ServiceError,
    },
};
use gpui_kit::{Context, Window};
use notepp_core::bitwarden::{self, Item};
use std::{cell::RefCell, rc::Rc};

type Items = Rc<RefCell<Vec<Item>>>;

impl Application {
    pub(super) fn vault_event(&mut self, id: usize, host: &FormHost, items: &Items, stamp: Option<(u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        if id == QUERY || id == FIND {
            self.vault_search(host, items, window, cx);
        } else if id == SYNC {
            self.report("Syncing the vault...", cx);
            self.spawn_job(
                bitwarden::sync,
                |app, result, _, cx| app.report(result.map_or_else(|error| format!("Sync failed: {error}"), |()| "Vault synced".into()), cx),
                window,
                cx,
            );
        } else if id == ADD {
            self.vault_add_form(window, cx);
        } else if id == LOCK {
            host.close(self, window, cx);
            self.passwords_lock(cx);
        } else if let Some((_, _, field, usage)) = ACTIONS.iter().find(|action| action.0 == id) {
            self.vault_use(host, items, (*field, *usage), stamp, window, cx);
        }
    }

    pub(super) fn vault_search(&mut self, host: &FormHost, items: &Items, window: &mut Window, cx: &mut Context<Self>) {
        let query = host.form.read(cx).text(QUERY, cx).unwrap_or_default();
        let (host, items) = (host.clone(), items.clone());
        self.spawn_job(
            move || bitwarden::list(&query),
            move |app, result, _, cx| match result {
                Ok(found) => {
                    let rows = found.iter().map(|item| vec![item.title.clone(), item.username.clone(), item.url.clone()]).collect();
                    let columns = ["Title".to_string(), "Username".to_string(), "URL".to_string()];
                    host.form.update(cx, |form, cx| form.list_fill(LIST, &columns, rows, cx)).ok();
                    *items.borrow_mut() = found;
                }
                Err(error) => app.report(format!("The vault could not be read: {error}"), cx),
            },
            window,
            cx,
        );
    }

    fn vault_use(&mut self, host: &FormHost, items: &Items, what: (&'static str, Use), stamp: Option<(u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = host.form.read(cx).list_selected_all(LIST).ok().and_then(|rows| rows.first().copied());
        let Some(item) = picked.and_then(|row| items.borrow().get(row).map(|item| item.id.clone())) else {
            self.report(ServiceError::Missing("Choose an item first."), cx);
            return;
        };
        let (field, usage) = what;
        self.spawn_job(
            move || bitwarden::get_field(&item, field).map(Secret::new),
            move |app, result, window, cx| match result {
                Ok(secret) => match usage {
                    Use::Insert => app.vault_insert(&secret, stamp, window, cx),
                    Use::Copy => app.vault_copy(&secret, window, cx),
                },
                Err(error) => app.report(format!("Cannot read the item: {error}"), cx),
            },
            window,
            cx,
        );
    }

    fn vault_insert(&mut self, secret: &Secret, stamp: Option<(u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, revision)) = stamp else {
            self.report(ServiceError::Missing("Open a document to insert into."), cx);
            return;
        };
        match self.replace_in(Target { id, revision: Some(revision), range: None }, secret.expose(), window, cx) {
            Ok(()) => self.report("Inserted at the cursor (the clipboard was not used)", cx),
            Err(error) => self.report(format!("Nothing was inserted: {error}"), cx),
        }
    }

    fn vault_copy(&mut self, secret: &Secret, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_hidden(secret.expose(), "Copied - the clipboard is cleared in 30 seconds", window, cx);
    }
}
