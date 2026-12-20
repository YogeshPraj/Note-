//! Focus ownership between the main window and a floating page, on the real application entity.
use crate::application::{Application, Page};
use gpui_kit::{AppContext as _, TestAppContext, base::Root};
use notepp_core::{commands as c, session::FloatRect};

#[gpui_kit::test]
fn main_activation_gives_the_strip_its_page_back_after_a_floating_press(cx: &mut TestAppContext) {
    let profile = std::env::temp_dir().join(format!("notepp-layout-focus-{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    cx.update(gpui_kit::init);
    let mut application = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Application::with_profile(Vec::new(), profile.clone(), window, cx));
        application = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    let app = application.unwrap();
    cx.update_window(window.into(), |_, window, cx| {
        app.update(cx, |app, cx| {
            app.command(c::ID_NEW, window, cx);
            let id = |app: &Application, index: usize| match &app.pages[index] {
                Page::Document(doc) => doc.id,
                _ => 0,
            };
            let (strip, floated) = (id(app, 0), id(app, 1));
            app.select(0, window, cx);
            let rect = FloatRect { x: 0, y: 0, w: 800, h: 600, maximized: false };
            app.layout.float(floated, rect);
            app.float_pressed(floated, cx);
            assert_eq!(app.document().map(|doc| doc.id), Some(floated), "a press in the float targets the float's document");
            app.layout_main_activated(cx);
            assert_eq!(app.document().map(|doc| doc.id), Some(strip), "the main window gets its own page back");
        });
    })
    .unwrap();
    std::fs::remove_dir_all(&profile).unwrap();
}
