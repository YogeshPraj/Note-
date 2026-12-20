//! The system tray: the window's close button sends Note++ there instead of ending it. Its Open menu item, a second
//! launch or a supported double-click brings it back. File > Exit, the tray menu's Exit and an installing update end it.

use std::cell::{Cell, RefCell};

use notepp_core::icon;
use wxdragon::prelude::*;

use crate::app::Shared;

const OPEN: i32 = 1;
const EXIT: i32 = 2;
/// The side of the picture the tray icon is made from (the system scales it to its own size).
const ICON_SIDE: u32 = 32;

struct TrayIcon {
    icon: TaskBarIcon,
    // The native icon borrows this template and copies it each time its popup opens.
    _menu: Menu,
}

thread_local! {
    static ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

/// End the program: the close request that follows is not sent to the tray.
pub fn quit(frame: &Frame) {
    QUITTING.with(|q| q.set(true));
    let frame = *frame;
    crate::widgets::defer::later(&frame, move || {
        if let Err(error) = crate::widgets::contract::window::Window::request_close(&crate::widgets::backend::WxWindow::new(frame), &mut ()) {
            crate::app::trace(0, &format!("Closing the window: {error}"));
        }
    });
}

/// The program is not ending after all (the user declined to lose unsaved text).
pub fn cancel_quit() {
    QUITTING.with(|q| q.set(false));
}

/// Whether the window may go to the tray now: not when the program is being ended on purpose, and not when the system
/// forces the window closed (logging off).
pub fn wanted(can_veto: bool) -> bool {
    can_veto && !QUITTING.with(Cell::get)
}

/// Take the icon out of the tray (it would stay there, a dead icon, after the program ends).
pub fn remove_icon() {
    ICON.with(|i| {
        if let Some(icon) = i.borrow().as_ref() {
            icon.icon.remove_icon();
        }
    });
}

pub(crate) fn shutdown() {
    ICON.with(|slot| {
        if let Some(icon) = slot.borrow_mut().take() {
            icon.icon.remove_icon();
            icon.icon.destroy();
        }
    });
}

fn picture() -> Option<Bitmap> {
    let (w, h, rgba) = icon::ico_picture(include_bytes!("../../../../assets/app.ico"), ICON_SIDE)?;
    Bitmap::from_rgba(&rgba, w, h)
}

/// Hide the window and show Note++'s icon in the tray. False (and the window stays) when there is no icon to show.
pub fn hide(app: &Shared, frame: &Frame) -> bool {
    let Some(bitmap) = picture() else { return false };
    let shown = ICON.with(|i| {
        let mut slot = i.borrow_mut();
        let icon = slot.get_or_insert_with(|| make_icon(app));
        icon.icon.set_icon(&bitmap, "Note++")
    });
    if shown {
        frame.show(false);
    }
    shown
}

/// Bring the window back from the tray.
pub fn restore(frame: &Frame) {
    frame.show(true);
    if frame.is_iconized() {
        frame.iconize(false);
    }
    frame.raise();
    remove_icon();
}

fn make_icon(app: &Shared) -> TrayIcon {
    let icon = TaskBarIcon::builder().build();
    let frame = app.borrow().frame;
    crate::platform::wx::bind_tray_restore(&icon, frame);
    let mut menu = Menu::builder().append_item(OPEN, "Open Note++", "").append_separator().append_item(EXIT, "Exit", "").build();
    icon.set_popup_menu(&mut menu);
    icon.on_menu(move |e| match e.get_id() {
        OPEN => restore(&frame),
        EXIT => quit(&frame),
        _ => {}
    });
    TrayIcon { icon, _menu: menu }
}
