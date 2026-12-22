use super::*;
use gpui::{px, size};

#[gpui::test]
fn settings_bound_short_values_and_stack_fields_in_narrow_content(cx: &mut TestAppContext) {
    let rows = vec![
        Row::new("count", "Visible rows", "Between 1 and 10", Control::Number { value: 3, min: 1, max: 10 }),
        Row::new("name", "Profile name", "", Control::Text("Writing".into())),
        Row::new("drop", "Startup document", "", Control::Dropdown { options: vec!["Last document".into(), "Empty document".into()], selected: 0 }),
    ];
    let (handle, settings) =
        open(cx, |window, app| Settings::mount(vec![Page::new("general", "General", 0, rows)], "general", Rc::new(|_, _| Ok(())), window, app).unwrap());
    for (width, stacked) in [(1100., false), (640., true)] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(900.)));
        ui(cx, handle, |window, app| {
            window.render_frame(app);
            let view = settings.read(app);
            let number = window.find(view.control_id("count").unwrap()).bounds();
            let name = window.find(view.control_id("name").unwrap()).bounds();
            let dropdown = window.find(view.control_id("drop").unwrap()).bounds();
            assert_eq!(number.size.width, px(136.));
            assert!(name.size.width <= px(360.) && name.size.width > number.size.width, "{name:?}");
            assert!(dropdown.size.width <= px(240.) && dropdown.size.width > px(0.), "{dropdown:?}");
            assert!(dropdown.right() <= px(width) && name.right() <= px(width));
            if stacked {
                assert_eq!(number.origin.x, name.origin.x, "narrow content must place fields below their labels");
                assert_eq!(dropdown.origin.x, name.origin.x);
            } else {
                assert!(number.origin.x > name.right(), "short values should align beside labels in wide content");
                assert!(dropdown.origin.x > name.origin.x);
            }
            assert_eq!(view.value("count"), Some(&Value::Int(3)));
            assert_eq!(view.value("name"), Some(&Value::Text("Writing".into())));
        });
    }
}
