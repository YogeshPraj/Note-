//! The system tray icon. A thread owns a hidden message-only window that receives the icon's messages; clicks come back
//! as [`TrayEvent`]s that the interface polls. Exit only asks: the application decides (see `Lifecycle`).
//!
//! The icon is shown only while the window is in the tray and removed on restore, on [`Tray::hide`], and when the
//! value is dropped, so no dead icon outlives the program. It is re-added when Explorer restarts.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use super::NativeError;
use super::ffi::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, Hwnd, Msg, Point, PostMessageW, PostQuitMessage, SendMessageW,
    SetForegroundWindow, TranslateMessage, WM_APP, WM_NULL, last_error, module_handle, os_error, register_class, wide,
};
use super::gdi::DibSection;

const CLASS: &str = "NoteppTrayWindow";
const WM_TRAY: u32 = WM_APP + 1;
const WM_CONTROL: u32 = WM_APP + 2;
const WM_DESTROY: u32 = 0x0002;
const WM_LBUTTONUP: isize = 0x0202;
const WM_RBUTTONUP: isize = 0x0205;
const WM_CONTEXTMENU: isize = 0x007B;
const CTRL_SHOW: usize = 1;
const CTRL_HIDE: usize = 2;
const CTRL_STOP: usize = 3;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const MF_STRING: u32 = 0;
const MF_SEPARATOR: u32 = 0x800;
const TPM_RIGHTBUTTON: u32 = 2;
const TPM_RETURNCMD: u32 = 0x100;
const MENU_OPEN: usize = 1;
const MENU_EXIT: usize = 2;
const WAIT: Duration = Duration::from_secs(5);

#[repr(C)]
struct NotifyIconData {
    size: u32,
    hwnd: Hwnd,
    id: u32,
    flags: u32,
    callback: u32,
    icon: isize,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    timeout_or_version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon_icon: isize,
}

#[repr(C)]
struct IconInfo {
    is_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    mask: isize,
    color: isize,
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconData) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateIconIndirect(info: *const IconInfo) -> isize;
    fn DestroyIcon(icon: isize) -> i32;
    fn CreatePopupMenu() -> isize;
    fn DestroyMenu(menu: isize) -> i32;
    fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: isize, flags: u32, x: i32, y: i32, reserved: i32, hwnd: Hwnd, area: *const std::ffi::c_void) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateBitmap(width: i32, height: i32, planes: u32, bits_per_pixel: u32, bits: *const std::ffi::c_void) -> isize;
    fn DeleteObject(object: isize) -> i32;
}

/// What the user did with the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayEvent {
    /// Click on the icon or "Open Note++": bring the window back.
    Open,
    /// "Exit": ask the application to end (it may still be declined by the unsaved-text guard).
    Exit,
}

/// The icon's picture: RGBA pixels.
#[derive(Clone, Debug)]
pub(crate) struct TrayImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Icon(isize);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon is owned by this value.
        unsafe { DestroyIcon(self.0) };
    }
}

struct State {
    events: Sender<TrayEvent>,
    icon: Icon,
    tip: [u16; 128],
    shown: bool,
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The tray thread. Dropping it removes the icon and joins the thread.
#[derive(Debug)]
pub(crate) struct Tray {
    hwnd: Hwnd,
    events: Receiver<TrayEvent>,
    worker: Option<JoinHandle<()>>,
}

impl Tray {
    /// Start the thread and create the (still hidden) icon.
    ///
    /// # Errors
    /// The picture is malformed, the thread or its window could not be created.
    pub fn start(image: &TrayImage, tooltip: &str) -> Result<Self, NativeError> {
        let (event_tx, events) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let mut tip = [0u16; 128];
        for (slot, unit) in tip.iter_mut().take(127).zip(tooltip.encode_utf16()) {
            *slot = unit;
        }
        let image = image.clone();
        let worker = std::thread::Builder::new().name("tray".into()).spawn(move || serve(&image, tip, event_tx, &ready_tx))?;
        match ready.recv_timeout(WAIT) {
            Ok(Ok(hwnd)) => Ok(Self { hwnd, events, worker: Some(worker) }),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(NativeError::TimedOut("The tray worker")),
        }
    }

    /// Put the icon in the tray.
    ///
    /// # Errors
    /// The shell refused the icon (the caller must then keep the window visible).
    pub fn show(&self) -> Result<(), NativeError> {
        self.control(CTRL_SHOW)
    }

    /// Take the icon out of the tray (it would stay there, dead, after the program ends).
    ///
    /// # Errors
    /// The shell refused to remove the icon.
    pub fn hide(&self) -> Result<(), NativeError> {
        self.control(CTRL_HIDE)
    }

    /// The clicks since the last call.
    pub fn drain(&self) -> Vec<TrayEvent> {
        self.events.try_iter().collect()
    }

    fn control(&self, code: usize) -> Result<(), NativeError> {
        // SAFETY: a cross-thread send to a window whose thread only ever pumps messages; it fails (0) when the window is gone.
        match unsafe { SendMessageW(self.hwnd, WM_CONTROL, code, 0) } {
            1 => Ok(()),
            0 => Err(NativeError::Stopped),
            failure => Err(NativeError::Os { call: "Shell_NotifyIconW", code: u32::try_from(failure.unsigned_abs()).unwrap_or(u32::MAX) }),
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: a plain post to the tray window; the thread removes the icon and exits.
        let asked = unsafe { PostMessageW(self.hwnd, WM_CONTROL, CTRL_STOP, 0) } != 0;
        if let Some(worker) = self.worker.take()
            && asked
        {
            // A panicked worker has already dropped its icon state.
            drop(worker.join());
        }
    }
}

fn make_icon(image: &TrayImage) -> Result<Icon, NativeError> {
    let (width, height) = (i32::try_from(image.width), i32::try_from(image.height));
    let (width, height) = width.ok().zip(height.ok()).ok_or(NativeError::InvalidInput("icon size"))?;
    let mut color = DibSection::from_rgba(width, height, &image.rgba)?;
    // SAFETY: a monochrome mask without data is all zeros, so the colour bitmap's alpha decides the shape.
    let mask = unsafe { CreateBitmap(width, height, 1, 1, std::ptr::null()) };
    if mask == 0 {
        return Err(os_error("CreateBitmap"));
    }
    let info = IconInfo { is_icon: 1, x_hotspot: 0, y_hotspot: 0, mask, color: color.bitmap_for_icon() };
    // SAFETY: both bitmaps are valid and unselected; the system copies them into the icon.
    let icon = unsafe { CreateIconIndirect(&raw const info) };
    let error = (icon == 0).then(|| os_error("CreateIconIndirect"));
    // SAFETY: the mask is owned here and no longer needed.
    unsafe { DeleteObject(mask) };
    error.map_or(Ok(Icon(icon)), Err)
}

fn serve(image: &TrayImage, tip: [u16; 128], events: Sender<TrayEvent>, ready: &Sender<Result<Hwnd, NativeError>>) {
    match create(image, tip, events) {
        Ok(hwnd) => {
            if ready.send(Ok(hwnd)).is_err() {
                // SAFETY: the window belongs to this thread.
                unsafe { DestroyWindow(hwnd) };
            }
        }
        Err(error) => {
            // The starter gave up waiting; nothing else is listening.
            drop(ready.send(Err(error)));
            return;
        }
    }
    let mut msg = Msg::default();
    // SAFETY: `msg` is a valid out pointer; 0 (quit) and -1 (error) end the loop.
    while unsafe { GetMessageW(&raw mut msg, 0, 0, 0) } > 0 {
        // SAFETY: `msg` was filled in by `GetMessageW`.
        unsafe {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
    STATE.with(|state| state.borrow_mut().take());
}

fn create(image: &TrayImage, tip: [u16; 128], events: Sender<TrayEvent>) -> Result<Hwnd, NativeError> {
    let icon = make_icon(image)?;
    let class = wide(OsStr::new(CLASS))?;
    register_class(&class, window_proc)?;
    let message = wide(OsStr::new("TaskbarCreated"))?;
    // SAFETY: the name is NUL-terminated.
    let taskbar_created = unsafe { RegisterWindowMessageW(message.as_ptr()) };
    STATE.with(|state| *state.borrow_mut() = Some(State { events, icon, tip, shown: false, taskbar_created }));
    // SAFETY: the class name is NUL-terminated; a message-only window has no visible surface.
    let hwnd = unsafe { CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, 0, module_handle(), std::ptr::null()) };
    if hwnd == 0 {
        let error = os_error("CreateWindowExW");
        STATE.with(|state| state.borrow_mut().take());
        return Err(error);
    }
    Ok(hwnd)
}

fn notify(hwnd: Hwnd, message: u32) -> bool {
    let data = STATE.with(|state| {
        state.borrow().as_ref().map(|s| NotifyIconData {
            size: size_of::<NotifyIconData>() as u32,
            hwnd,
            id: 1,
            flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            callback: WM_TRAY,
            icon: s.icon.0,
            tip: s.tip,
            state: 0,
            state_mask: 0,
            info: [0; 256],
            timeout_or_version: 0,
            info_title: [0; 64],
            info_flags: 0,
            guid: [0; 16],
            balloon_icon: 0,
        })
    });
    let Some(mut data) = data else { return false };
    // SAFETY: `data` is fully initialised and valid for the call.
    unsafe { Shell_NotifyIconW(message, &raw mut data) != 0 }
}

fn set_shown(hwnd: Hwnd, show: bool) -> isize {
    let was = STATE.with(|state| state.borrow().as_ref().is_some_and(|s| s.shown));
    let ok = match (show, was) {
        (true, false) => notify(hwnd, NIM_ADD),
        (true, true) => notify(hwnd, NIM_MODIFY),
        (false, true) => notify(hwnd, NIM_DELETE),
        (false, false) => true,
    };
    if ok {
        STATE.with(|state| state.borrow_mut().as_mut().map(|s| s.shown = show));
        1
    } else {
        -isize::try_from(last_error().max(1)).unwrap_or(1)
    }
}

fn send(event: TrayEvent) {
    // A closed receiver means the application is shutting down.
    STATE.with(|state| state.borrow().as_ref().map(|s| s.events.send(event).is_err()));
}

struct Menu(isize);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu is owned by this value.
        unsafe { DestroyMenu(self.0) };
    }
}

fn show_menu(hwnd: Hwnd) {
    let (open, exit) = (wide(OsStr::new("Open Note++")), wide(OsStr::new("Exit")));
    let (Ok(open), Ok(exit)) = (open, exit) else { return };
    // SAFETY: the menu is owned by `Menu`; strings are NUL-terminated; the foreground call is required for the menu to
    // close when the user clicks elsewhere, and follows a click on our own icon.
    let chosen = unsafe {
        let menu = Menu(CreatePopupMenu());
        let mut at = Point::default();
        if menu.0 == 0 || GetCursorPos(&raw mut at) == 0 {
            return;
        }
        AppendMenuW(menu.0, MF_STRING, MENU_OPEN, open.as_ptr());
        AppendMenuW(menu.0, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu.0, MF_STRING, MENU_EXIT, exit.as_ptr());
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu.0, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        chosen
    };
    match usize::try_from(chosen) {
        Ok(MENU_OPEN) => send(TrayEvent::Open),
        Ok(MENU_EXIT) => send(TrayEvent::Exit),
        _ => {}
    }
}

unsafe extern "system" fn window_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_TRAY => {
            match lparam & 0xFFFF {
                WM_LBUTTONUP => send(TrayEvent::Open),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_CONTROL => match wparam {
            CTRL_SHOW => set_shown(hwnd, true),
            CTRL_HIDE => set_shown(hwnd, false),
            CTRL_STOP => {
                set_shown(hwnd, false);
                // SAFETY: the window belongs to this thread.
                unsafe { DestroyWindow(hwnd) };
                0
            }
            _ => 0,
        },
        // SAFETY: ends the loop of the thread that owns the window.
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            let rebuilt = STATE.with(|state| state.borrow().as_ref().is_some_and(|s| s.shown && s.taskbar_created == msg));
            if rebuilt {
                // Explorer restarted and lost the icon.
                notify(hwnd, NIM_ADD);
            }
            // SAFETY: the default handler accepts the arguments the system gave us.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_picture_is_refused_before_a_thread_is_started() {
        let bad = TrayImage { width: 2, height: 2, rgba: vec![0; 3] };
        assert!(Tray::start(&bad, "Note++").is_err());
    }
}
