//! Native GPUI application composition; the component gallery is a separate example.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
extern crate gpui_kit as gpui;

use gpui_kit::{AppContext as _, Bounds, Pixels, WindowBounds, WindowOptions, px, size};
use std::{cell::Cell, io, path::PathBuf, process::ExitCode, rc::Rc};

mod application;
mod commands;
mod library;
mod media;
mod platform;
mod preview;
mod rust_editor;
mod storage;

fn main() -> ExitCode {
    let args = platform::launch::LaunchArgs::parse(std::env::args_os().skip(1));
    let profile = match platform::runtime_profile() {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("Cannot locate the GPUI profile: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = std::fs::create_dir_all(&profile) {
        eprintln!("Cannot initialize the GPUI profile: {error}");
        return ExitCode::FAILURE;
    }
    match platform::launch::begin(args, &profile, retry_handoff) {
        Ok(platform::launch::Launch::HandedOff) => ExitCode::SUCCESS,
        Ok(platform::launch::Launch::Run(running)) => run(running, profile),
        Err(error) => {
            eprintln!("Cannot start the GPUI instance: {error}");
            ExitCode::FAILURE
        }
    }
}

fn retry_handoff(error: &io::Error) -> bool {
    match platform::native::ask_retry("Note++", &format!("The running Note++ did not take the files: {error}")) {
        Ok(retry) => retry,
        Err(prompt) => {
            eprintln!("Cannot ask to retry the file hand-off: {prompt}");
            false
        }
    }
}

fn run(running: platform::launch::Running, profile: PathBuf) -> ExitCode {
    let paths = running.args.files.clone();
    let failed = Rc::new(Cell::new(false));
    let failure = failed.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        if let Err(error) = notepp_ui_gpui::theme::apply(&notepp_ui_gpui::contract::theme::Theme::light(), cx) {
            eprintln!("Cannot initialize the application theme: {error}");
            failure.set(true);
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = match window_options(cx) {
            Ok(options) => options,
            Err(error) => {
                eprintln!("Cannot place the application window: {error}");
                failure.set(true);
                cx.quit();
                return;
            }
        };
        let opening = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| application::Application::new(paths, profile, running, window, cx)));
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                eprintln!("Cannot open Note++: {error:#}");
                failure.set(true);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    if failed.get() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn window_options(cx: &gpui_kit::App) -> io::Result<WindowOptions> {
    let display = cx.primary_display().ok_or_else(|| io::Error::other("No display is available."))?;
    let bounds = review_bounds(display.visible_bounds())?;
    Ok(WindowOptions {
        display_id: Some(display.id()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(480.).min(bounds.size.width), px(320.).min(bounds.size.height))),
        ..WindowOptions::default()
    })
}

pub(crate) fn review_bounds(work_area: Bounds<Pixels>) -> io::Result<Bounds<Pixels>> {
    let inset = px(32.);
    let available = work_area.size - size(inset * 2., inset * 2.);
    if available.width <= px(0.) || available.height <= px(0.) {
        return Err(io::Error::other("The display work area is too small for the application."));
    }
    Ok(Bounds::centered_at(work_area.center(), size(px(1120.), px(760.)).min(&available)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::point;

    #[test]
    fn review_window_fits_logical_work_areas_including_small_and_offset_displays() {
        for area in [
            Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1040.))),
            Bounds::new(point(px(-1024.), px(24.)), size(px(1024.), px(552.))),
            Bounds::new(point(px(1280.), px(-200.)), size(px(640.), px(440.))),
        ] {
            let bounds = review_bounds(area).unwrap();
            assert!(bounds.left() >= area.left() + px(32.));
            assert!(bounds.top() >= area.top() + px(32.));
            assert!(bounds.right() <= area.right() - px(32.));
            assert!(bounds.bottom() <= area.bottom() - px(32.));
            assert_eq!(bounds.center(), area.center());
        }
        assert!(review_bounds(Bounds::default()).is_err());
    }
}
