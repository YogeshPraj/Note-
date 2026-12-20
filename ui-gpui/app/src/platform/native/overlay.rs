//! Region choice: a topmost borderless window shows a darkened still of the display; dragging reveals the part to keep.
//! Esc, the right button or a minute without input gives up. Runs a modal message loop on the calling thread, which
//! must therefore not be the interface thread. The still never leaves memory.

use std::cell::RefCell;
use std::ffi::OsStr;

use super::NativeError;
use super::ffi::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, Hwnd, Msg, PostQuitMessage, Rect, SetForegroundWindow, TranslateMessage,
    module_handle, os_error, register_class, wide,
};
use super::gdi::{BitBlt, DibSection, rect};
use crate::platform::capture::{Drag, Selection, Shot};

const CLASS: &str = "NoteppRegionOverlay";
const HINT: &str = "Drag over the part of the screen to keep. Esc cancels.";
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x8;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const SW_SHOW: i32 = 5;
const SRCCOPY: u32 = 0x00CC_0020;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_DESTROY: u32 = 0x0002;
const WM_SETCURSOR: u32 = 0x0020;
const WM_KEYDOWN: u32 = 0x0100;
const WM_TIMER: u32 = 0x0113;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const VK_ESCAPE: usize = 27;
const IDC_CROSS: usize = 32515;
const GIVE_UP_MS: u32 = 60_000;
const WHITE_BRUSH: i32 = 0;
const TRANSPARENT: i32 = 1;
const DT_CENTER_SINGLE: u32 = 0x1 | 0x20;

#[repr(C)]
struct PaintStruct {
    hdc: isize,
    erase: i32,
    paint: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn SetCapture(hwnd: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn InvalidateRect(hwnd: Hwnd, area: *const Rect, erase: i32) -> i32;
    fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> isize;
    fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> i32;
    fn FrameRect(dc: isize, area: *const Rect, brush: isize) -> i32;
    fn DrawTextW(dc: isize, text: *const u16, len: i32, area: *mut Rect, format: u32) -> i32;
    fn SetTimer(hwnd: Hwnd, id: usize, millis: u32, callback: usize) -> usize;
    fn LoadCursorW(instance: isize, name: usize) -> isize;
    fn SetCursor(cursor: isize) -> isize;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(object: i32) -> isize;
    fn SetBkMode(dc: isize, mode: i32) -> i32;
    fn SetTextColor(dc: isize, color: u32) -> u32;
}

enum Outcome {
    Region(Selection),
    Cancelled,
}

struct Overlay {
    bright: DibSection,
    dark: DibSection,
    back: DibSection,
    drag: Drag,
    outcome: Option<Outcome>,
}

thread_local! {
    static STATE: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

/// Let the user drag over `shot`. `None` means the choice was cancelled.
///
/// # Errors
/// The window could not be created.
pub(crate) fn select_region(shot: &Shot) -> Result<Option<Selection>, NativeError> {
    let (width, height) = (i32::try_from(shot.width), i32::try_from(shot.height));
    let (width, height) = width.ok().zip(height.ok()).ok_or(NativeError::InvalidInput("the screen copy is too large"))?;
    let overlay = Overlay {
        bright: DibSection::from_rgba(width, height, &shot.rgba)?,
        dark: DibSection::from_rgba(width, height, &shot.dimmed_rgba())?,
        back: DibSection::new(width, height)?,
        drag: Drag::default(),
        outcome: None,
    };
    let class = wide(OsStr::new(CLASS))?;
    register_class(&class, window_proc)?;
    STATE.with(|state| *state.borrow_mut() = Some(overlay));
    let result = run(&class, shot, width, height);
    let outcome = STATE.with(|state| state.borrow_mut().take()).and_then(|o| o.outcome);
    result?;
    Ok(match outcome {
        Some(Outcome::Region(selection)) => Some(selection),
        Some(Outcome::Cancelled) | None => None,
    })
}

fn run(class: &[u16], shot: &Shot, width: i32, height: i32) -> Result<(), NativeError> {
    let title = wide(OsStr::new("Note++ capture"))?;
    // SAFETY: class and title are NUL-terminated and outlive the call; the class was registered with this module.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            shot.x,
            shot.y,
            width,
            height,
            0,
            0,
            module_handle(),
            std::ptr::null(),
        )
    };
    if hwnd == 0 {
        return Err(os_error("CreateWindowExW"));
    }
    // SAFETY: `hwnd` was just created on this thread. The overlay is shown for a capture the user asked for, so taking
    // the focus (needed to hear Esc) is intended; a refusal leaves the right button and the timeout as ways out.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetTimer(hwnd, 1, GIVE_UP_MS, 0);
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
    Ok(())
}

fn point(lparam: isize) -> (i32, i32) {
    (i32::from(lparam as i16), i32::from((lparam >> 16) as i16))
}

fn end(hwnd: Hwnd, outcome: Outcome) {
    with(|o| {
        o.outcome.get_or_insert(outcome);
    });
    // SAFETY: plain calls on this thread's window.
    unsafe {
        ReleaseCapture();
        DestroyWindow(hwnd);
    }
}

fn release(hwnd: Hwnd) {
    let chosen = with(|o| {
        let done = o.drag.finish(o.bright.width, o.bright.height);
        o.drag = Drag::default();
        done
    });
    match chosen {
        Some(Some(selection)) => end(hwnd, Outcome::Region(selection)),
        _ => {
            // SAFETY: plain calls; a click too small to be deliberate just starts over.
            unsafe {
                ReleaseCapture();
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }
}

fn paint(hwnd: Hwnd) {
    let mut ps = PaintStruct { hdc: 0, erase: 0, paint: Rect::default(), restore: 0, update: 0, reserved: [0; 32] };
    // SAFETY: `ps` is a valid out pointer; EndPaint below pairs with this call.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    if hdc != 0 {
        with(|o| compose(o, hdc));
    }
    // SAFETY: pairs with BeginPaint.
    unsafe { EndPaint(hwnd, &raw const ps) };
}

fn compose(o: &mut Overlay, hdc: isize) {
    let (w, h) = (o.bright.width, o.bright.height);
    let mut hint = rect(0, 16, w, 48);
    let text = wide(OsStr::new(HINT)).unwrap_or_default();
    // SAFETY: every context is owned by `o` or by the paint in progress and valid for these calls; `text` is NUL-terminated.
    unsafe {
        BitBlt(o.back.dc(), 0, 0, w, h, o.dark.dc(), 0, 0, SRCCOPY);
        if let Some(s) = o.drag.rect(w, h).filter(|s| s.width > 0 && s.height > 0) {
            BitBlt(o.back.dc(), s.x, s.y, s.width, s.height, o.bright.dc(), s.x, s.y, SRCCOPY);
            let frame = rect(s.x, s.y, s.width, s.height);
            FrameRect(o.back.dc(), &raw const frame, GetStockObject(WHITE_BRUSH));
        }
        SetBkMode(o.back.dc(), TRANSPARENT);
        SetTextColor(o.back.dc(), 0x00FF_FFFF);
        DrawTextW(o.back.dc(), text.as_ptr(), -1, &raw mut hint, DT_CENTER_SINGLE);
        BitBlt(hdc, 0, 0, w, h, o.back.dc(), 0, 0, SRCCOPY);
    }
}

unsafe extern "system" fn window_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            // SAFETY: the stock cross cursor is shared and needs no release.
            unsafe { SetCursor(LoadCursorW(0, IDC_CROSS)) };
            return 1;
        }
        WM_LBUTTONDOWN => {
            with(|o| o.drag.begin(point(lparam)));
            // SAFETY: capture belongs to this thread's window.
            unsafe { SetCapture(hwnd) };
        }
        WM_MOUSEMOVE => {
            if with(|o| o.drag.active().then(|| o.drag.update(point(lparam)))).is_some() {
                // SAFETY: a plain repaint request.
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
        }
        WM_LBUTTONUP => release(hwnd),
        WM_RBUTTONDOWN | WM_TIMER => end(hwnd, Outcome::Cancelled),
        WM_KEYDOWN if wparam == VK_ESCAPE => end(hwnd, Outcome::Cancelled),
        // SAFETY: ends the loop of the thread that owns this window.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: the default handler accepts the arguments the system gave us.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}
