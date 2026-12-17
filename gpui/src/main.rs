//! GPUI-only development application; no legacy editor fallback or release installer.
extern crate gpui_kit as gpui;

use gpui_kit::{AppContext as _, WindowOptions};
use std::{
    ffi::OsString,
    io,
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod commands;
mod diagnostics;
mod platform;
mod rust_editor;

fn paths(args: impl IntoIterator<Item = OsString>) -> io::Result<Option<Vec<PathBuf>>> {
    let mut paths = Vec::new();
    let mut literal = false;
    for arg in args {
        if !literal && arg == "--" {
            literal = true;
            continue;
        }
        if !literal && arg == "--help" {
            return Ok(None);
        }
        if !literal && arg.to_string_lossy().starts_with("--") {
            return Err(io::Error::other(format!("Unknown development option: {}. Use --help.", arg.to_string_lossy())));
        }
        paths.push(PathBuf::from(arg));
    }
    if paths.len() > 1 {
        return Err(io::Error::other("This development checkpoint accepts one text file."));
    }
    Ok(Some(paths))
}

fn main() -> ExitCode {
    let paths = match paths(std::env::args_os().skip(1)) {
        Ok(Some(paths)) => paths,
        Ok(None) => {
            println!("Note++ GPUI development\nUsage: notepp-gpui [--] [text-file]\nRust editor only; no release or legacy fallback.");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = platform::prepare().and_then(|()| diagnostics::install()) {
        eprintln!("Cannot initialize the isolated development application: {error}");
        return ExitCode::FAILURE;
    }
    notepp_core::session::set_standalone();
    let failed = Arc::new(AtomicBool::new(false));
    let startup_failed = failed.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let opening = gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| cx.new(|cx| rust_editor::Editor::new(&paths, window, cx)));
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                startup_failed.store(true, Ordering::Relaxed);
                eprintln!("Cannot open the GPUI development window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    let failed = failed.load(Ordering::Relaxed);
    if let Err(error) = diagnostics::record_exit(if failed { "event-loop-returned: failure" } else { "event-loop-returned: success" }) {
        eprintln!("Cannot record the development exit: {error}");
        return ExitCode::FAILURE;
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_launch_has_no_editor_flag_and_keeps_literal_paths() {
        assert_eq!(paths([]).unwrap(), Some(Vec::new()));
        assert_eq!(paths([OsString::from("--"), OsString::from("--notes.md")]).unwrap(), Some(vec![PathBuf::from("--notes.md")]));
    }

    #[test]
    fn obsolete_modes_cannot_select_a_legacy_host() {
        for flag in ["--rust-editor", "--integration-probe", "--tray"] {
            assert!(paths([OsString::from(flag)]).is_err());
        }
        assert!(paths(["a".into(), "b".into()]).is_err());
        assert_eq!(paths([OsString::from("--help")]).unwrap(), None);
    }
}
