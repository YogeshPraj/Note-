//! The application window on Linux, by its X11 id: hidden (unmapped) to the tray and brought back, through a
//! connection of its own (`x11rb`), so it may be used from any thread.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, MapState, StackMode, Window};
use x11rb::rust_connection::RustConnection;

use super::NativeError;
use super::portable::{Activation, ScreenRect};

fn failed(error: impl std::fmt::Display) -> NativeError {
    NativeError::Io(std::io::Error::other(error.to_string()))
}

fn connect() -> Result<(RustConnection, Window), NativeError> {
    let (connection, screen) = x11rb::connect(None).map_err(failed)?;
    let root = connection.setup().roots.get(screen).map(|s| s.root).ok_or(NativeError::InvalidInput("no X11 screen"))?;
    Ok((connection, root))
}

fn atom(connection: &RustConnection, name: &[u8]) -> Result<u32, NativeError> {
    Ok(connection.intern_atom(false, name).map_err(failed)?.reply().map_err(failed)?.atom)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeWindow(Window);

impl NativeWindow {
    /// # Errors
    /// The id is not that of an existing window.
    pub fn from_raw(raw: isize) -> Result<Self, NativeError> {
        let id = u32::try_from(raw).ok().filter(|id| *id != 0).ok_or(NativeError::InvalidWindow)?;
        let (connection, _) = connect()?;
        connection.get_window_attributes(id).map_err(failed)?.reply().map_err(|_| NativeError::InvalidWindow)?;
        Ok(Self(id))
    }

    #[cfg(test)]
    pub fn unchecked_for_tests(raw: isize) -> Self {
        Self(u32::try_from(raw).unwrap_or(1))
    }

    pub fn is_visible(self) -> bool {
        let attributes = || connect().ok()?.0.get_window_attributes(self.0).ok()?.reply().ok();
        attributes().is_none_or(|a| a.map_state == MapState::VIEWABLE)
    }

    pub fn is_foreground(self) -> bool {
        let active = || -> Option<u32> {
            let (connection, root) = connect().ok()?;
            let net_active = atom(&connection, b"_NET_ACTIVE_WINDOW").ok()?;
            let reply = connection.get_property(false, root, net_active, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
            reply.value32()?.next()
        };
        active() == Some(self.0)
    }

    /// # Errors
    /// The X server refused.
    pub fn hide(self) -> Result<(), NativeError> {
        let (connection, _) = connect()?;
        connection.unmap_window(self.0).map_err(failed)?;
        connection.flush().map_err(failed)
    }

    /// Show the window again on top, and ask the window manager to give it the keyboard.
    ///
    /// # Errors
    /// The X server refused.
    pub fn restore(self, _how: Activation) -> Result<(), NativeError> {
        let (connection, root) = connect()?;
        connection.map_window(self.0).map_err(failed)?;
        connection.configure_window(self.0, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)).map_err(failed)?;
        let net_active = atom(&connection, b"_NET_ACTIVE_WINDOW")?;
        // Source 1: an ordinary application asking for its own window.
        let request = ClientMessageEvent::new(32, self.0, net_active, [1, 0, 0, 0, 0]);
        connection.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, request).map_err(failed)?;
        connection.flush().map_err(failed)
    }

    /// # Errors
    /// No screen could be measured.
    pub fn display_bounds(self) -> Result<ScreenRect, NativeError> {
        super::capture_unix::main_screen()
    }
}
