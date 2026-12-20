use super::backend;
use crate::contract::{
    error::{Result, UiError},
    window::State,
};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle, RawWindowHandle};
use std::marker::PhantomData;
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, MapState, PropMode},
    wrapper::ConnectionExt as _,
    xcb_ffi::XCBConnection,
};

pub(super) struct NativeWindow<'a> {
    connection: XCBConnection,
    window: u32,
    _owner: PhantomData<&'a gpui::Window>,
}

impl<'a> NativeWindow<'a> {
    pub(super) fn new(handle: RawWindowHandle, owner: &'a gpui::Window) -> Result<Self> {
        let window = match handle {
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            RawWindowHandle::Wayland(_) => return Err(wayland()),
            _ => return Err(UiError::Unsupported("GPUI Kit X11 capabilities require its XCB window handle")),
        };
        let display = owner.display_handle().map_err(|error| backend("Read X11 display handle", error))?;
        let RawDisplayHandle::Xcb(display) = display.as_raw() else {
            return Err(UiError::Unsupported("GPUI Kit X11 capabilities require its XCB display connection"));
        };
        let pointer = display.connection.ok_or(UiError::Detached)?;
        // SAFETY: GPUI lends its live XCB connection on the UI thread. The wrapper
        // cannot outlive owner and must never disconnect or poll GPUI's events.
        let connection = unsafe { XCBConnection::from_raw_xcb_connection(pointer.as_ptr(), false) }.map_err(|error| backend("Borrow X11 connection", error))?;
        Ok(Self { connection, window, _owner: PhantomData })
    }

    fn atom(&self, name: &[u8]) -> Result<Atom> {
        self.connection
            .intern_atom(false, name)
            .map_err(|error| backend("Intern X11 window property", error))?
            .reply()
            .map(|reply| reply.atom)
            .map_err(|error| backend("Intern X11 window property", error))
    }

    fn property(&self, name: &[u8], kind: Atom) -> Result<Vec<u32>> {
        self.property_at(self.window, name, kind)
    }

    fn property_at(&self, window: u32, name: &[u8], kind: Atom) -> Result<Vec<u32>> {
        let atom = self.atom(name)?;
        let reply = self
            .connection
            .get_property(false, window, atom, kind, 0, 1024)
            .map_err(|error| backend("Read X11 window property", error))?
            .reply()
            .map_err(|error| backend("Read X11 window property", error))?;
        if reply.type_ == u32::from(AtomEnum::NONE) {
            return Ok(Vec::new());
        }
        if reply.type_ != kind || reply.format != 32 || reply.bytes_after != 0 {
            return Err(backend("Read X11 window property", "Malformed or oversized window-manager property"));
        }
        Ok(reply.value32().ok_or_else(|| backend("Read X11 window property", "Expected 32-bit property values"))?.collect())
    }

    pub(super) fn state(&self) -> Result<State> {
        let attributes = self
            .connection
            .get_window_attributes(self.window)
            .map_err(|error| backend("Read X11 window attributes", error))?
            .reply()
            .map_err(|error| backend("Read X11 window attributes", error))?;
        let wm_state = self.atom(b"WM_STATE")?;
        let iconic = self.property(b"WM_STATE", wm_state)?.first() == Some(&3);
        let state = self.property(b"_NET_WM_STATE", AtomEnum::ATOM.into())?;
        let maximized = state.contains(&self.atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?) && state.contains(&self.atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?);
        Ok(State { visible: attributes.map_state != MapState::UNMAPPED, minimized: iconic, maximized })
    }

    pub(super) fn set_visible(&self, visible: bool) -> Result<()> {
        if visible {
            // EWMH: timestamp zero explicitly asks the WM not to focus this map.
            let user_time = self.atom(b"_NET_WM_USER_TIME")?;
            self.check_nonactivating_map(user_time)?;
            self.connection
                .change_property32(PropMode::REPLACE, self.window, user_time, AtomEnum::CARDINAL, &[0])
                .map_err(|error| backend("Prevent X11 map activation", error))?
                .check()
                .map_err(|error| backend("Prevent X11 map activation", error))?;
            self.connection
                .map_window(self.window)
                .map_err(|error| backend("Show X11 window", error))?
                .check()
                .map_err(|error| backend("Show X11 window", error))?;
        } else {
            self.connection
                .unmap_window(self.window)
                .map_err(|error| backend("Hide X11 window", error))?
                .check()
                .map_err(|error| backend("Hide X11 window", error))?;
        }
        self.connection.flush().map_err(|error| backend("Flush X11 window visibility", error))
    }

    fn check_nonactivating_map(&self, user_time: Atom) -> Result<()> {
        let attributes = self
            .connection
            .get_window_attributes(self.window)
            .map_err(|error| backend("Read X11 mapping policy", error))?
            .reply()
            .map_err(|error| backend("Read X11 mapping policy", error))?;
        if attributes.override_redirect {
            return Ok(());
        }
        let geometry = self
            .connection
            .get_geometry(self.window)
            .map_err(|error| backend("Read X11 root window", error))?
            .reply()
            .map_err(|error| backend("Read X11 root window", error))?;
        if !self.property_at(geometry.root, b"_NET_SUPPORTED", AtomEnum::ATOM.into())?.contains(&user_time) {
            return Err(UiError::Unsupported("the X11 window manager does not advertise _NET_WM_USER_TIME; a non-activating map cannot be guaranteed"));
        }
        Ok(())
    }

    pub(super) fn set_title(&self, title: &str) -> Result<()> {
        let property = self.atom(b"_NET_WM_NAME")?;
        let utf8 = self.atom(b"UTF8_STRING")?;
        self.connection
            .change_property8(PropMode::REPLACE, self.window, property, utf8, title.as_bytes())
            .map_err(|error| backend("Set X11 window title", error))?
            .check()
            .map_err(|error| backend("Set X11 window title", error))?;
        self.connection.flush().map_err(|error| backend("Flush X11 window title", error))
    }
}

fn wayland() -> UiError {
    UiError::Unsupported(
        "Wayland xdg-shell exposes neither a toplevel visibility query/hide request nor a minimized-state notification; set_minimized is only a compositor hint",
    )
}
