//! The system's color and font choosers on Linux: GTK's, the toolkit the preview's web view already runs. The dialog
//! answers through its response signal; GTK's events are dispatched between the application's own frames meanwhile.
use super::backend;
use crate::contract::{error::Result, geom::Rgb};
use gpui::BackgroundExecutor;
use gtk::prelude::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// Show `dialog` and wait for its answer: `read` turns an OK into the result, anything else is cancelled.
async fn answer<D, T>(dialog: &D, read: impl Fn(&D) -> Option<T> + 'static, executor: &BackgroundExecutor) -> Option<T>
where
    D: IsA<gtk::Dialog> + IsA<gtk::Window> + IsA<gtk::Widget>,
    T: 'static,
{
    let result: Rc<RefCell<Option<Option<T>>>> = Rc::default();
    let slot = result.clone();
    dialog.connect_response(move |dialog, response| {
        *slot.borrow_mut() = Some(if response == gtk::ResponseType::Ok { read(dialog) } else { None });
        dialog.close();
    });
    dialog.set_modal(true);
    dialog.show_all();
    loop {
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        if let Some(answer) = result.borrow_mut().take() {
            return answer;
        }
        executor.timer(Duration::from_millis(16)).await;
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a component clamped to 0..=1 scales into 0..=255")]
fn byte(component: f64) -> u8 {
    (component.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub(super) async fn colour(initial: Rgb, executor: BackgroundExecutor) -> Result<Option<Rgb>> {
    gtk::init().map_err(|error| backend("Starting GTK", error))?;
    let dialog = gtk::ColorChooserDialog::new(Some("Choose color"), None::<&gtk::Window>);
    let (red, green, blue) = initial;
    dialog.set_use_alpha(false);
    dialog.set_rgba(&gtk::gdk::RGBA::new(f64::from(red) / 255.0, f64::from(green) / 255.0, f64::from(blue) / 255.0, 1.0));
    let read = |dialog: &gtk::ColorChooserDialog| {
        let chosen = dialog.rgba();
        Some((byte(chosen.red()), byte(chosen.green()), byte(chosen.blue())))
    };
    Ok(answer(&dialog, read, &executor).await)
}

pub(super) async fn font(face: String, points: i32, executor: BackgroundExecutor) -> Result<Option<(String, i32)>> {
    gtk::init().map_err(|error| backend("Starting GTK", error))?;
    let dialog = gtk::FontChooserDialog::new(Some("Choose font"), None::<&gtk::Window>);
    dialog.set_font(&format!("{face} {points}"));
    let read = |dialog: &gtk::FontChooserDialog| {
        let chosen = dialog.font_desc()?;
        Some((chosen.family()?.to_string(), (chosen.size() + gtk::pango::SCALE / 2) / gtk::pango::SCALE))
    };
    Ok(answer(&dialog, read, &executor).await)
}
