//! The tray icon on macOS and Linux (`tray-icon`: the menu bar on macOS, a D-Bus StatusNotifier item on Linux), with the
//! same Open and Exit menu as on Windows. Created on the interface thread, hidden until the window goes to the tray.

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::NativeError;
use super::portable::{TrayEvent, TrayImage};

fn failed(error: impl std::fmt::Display) -> NativeError {
    NativeError::Io(std::io::Error::other(error.to_string()))
}

pub(crate) struct Tray {
    icon: TrayIcon,
    open: MenuId,
    exit: MenuId,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

impl Tray {
    /// The icon and its menu, not yet shown.
    ///
    /// # Errors
    /// The picture is not a valid icon, or the system has no tray.
    pub fn start(image: &TrayImage, tooltip: &str) -> Result<Self, NativeError> {
        let (open, exit) = (MenuItem::new("Open Note++", true, None), MenuItem::new("Exit", true, None));
        let menu = Menu::new();
        menu.append_items(&[&open, &PredefinedMenuItem::separator(), &exit]).map_err(failed)?;
        let picture = Icon::from_rgba(image.rgba.clone(), image.width, image.height).map_err(failed)?;
        let icon = TrayIconBuilder::new().with_menu(Box::new(menu)).with_icon(picture).with_tooltip(tooltip).build().map_err(failed)?;
        icon.set_visible(false).map_err(failed)?;
        Ok(Self { icon, open: open.id().clone(), exit: exit.id().clone() })
    }

    /// # Errors
    /// The system refused.
    pub fn show(&self) -> Result<(), NativeError> {
        self.icon.set_visible(true).map_err(failed)
    }

    /// # Errors
    /// The system refused.
    pub fn hide(&self) -> Result<(), NativeError> {
        self.icon.set_visible(false).map_err(failed)
    }

    /// What the user chose since the last call: a menu item, or a left click on the icon (Open).
    pub fn drain(&self) -> Vec<TrayEvent> {
        let menu = MenuEvent::receiver().try_iter().filter_map(|e| {
            if e.id == self.open {
                Some(TrayEvent::Open)
            } else if e.id == self.exit {
                Some(TrayEvent::Exit)
            } else {
                None
            }
        });
        let clicks = TrayIconEvent::receiver().try_iter().filter_map(|e| match e {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { .. } => {
                Some(TrayEvent::Open)
            }
            _ => None,
        });
        menu.collect::<Vec<_>>().into_iter().chain(clicks).collect()
    }
}
