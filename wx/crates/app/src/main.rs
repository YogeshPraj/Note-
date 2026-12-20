//! Note++ with a wxWidgets shell.
// A GUI program in every build: running it never opens a console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod autoindent;
mod autostart;
mod brain;
mod capture;
mod chrome;
mod command;
mod dialogs;
mod encdialogs;
mod extra;
mod find;
mod findpanel;
mod handlers;
#[allow(unsafe_code)]
mod hotkey;
mod imageedit;
mod in_files;
mod incr;
mod library;
mod mdbar;
mod menu_spec;
mod menus;
mod palette;
mod paste_special;
// Raw operating-system calls.
#[allow(unsafe_code)]
mod platform;
pub use platform::scintilla as sci;
mod panels;
mod popups;
mod preview;
mod preview_export;
mod pwdialogs;
mod services;
mod settings_ui;
mod settings_window;
mod side;
mod start_check;
mod state;
mod streams;
mod tray;
mod tree_reader;
mod ui;
mod updates;
mod whiteboard;
pub use ui_kit as widgets;

use wxdragon::prelude::*;

fn main() -> std::process::ExitCode {
    // Our resources carry the visual-styles manifest; the check is for programs that forgot it.
    platform::current().harden_library_search();
    SystemOptions::set_option_by_int("msw.no-manifest-check", 1);
    sci::register_lexilla();
    let _ = widgets::form::PROBLEM_SINK.set(|line| app::trace(0, line));
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.iter().any(|a| a == "--new-instance") {
        notepp_core::session::set_standalone();
        args.retain(|a| a != "--new-instance");
    }
    if args.iter().any(|a| a == autostart::FLAG) {
        autostart::set_tray_start();
        args.retain(|a| a != autostart::FLAG);
    }
    let files: Vec<std::path::PathBuf> = args.into_iter().map(std::path::PathBuf::from).collect();
    match wxdragon::main(move |_| app::start(&files)) {
        Ok(()) => {
            app::trace(0, "shutdown: native event loop returned");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            app::trace(0, &format!("Native application failed: {error}"));
            std::process::ExitCode::FAILURE
        }
    }
}
