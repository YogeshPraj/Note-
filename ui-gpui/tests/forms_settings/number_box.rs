//! Number rows and number fields are Kit steppers: the buttons and arrow keys change the value and stop at the limits.
use super::*;

/// One user action and the value it must leave.
type Step = (fn(&mut Window, &mut App), i64);

#[gpui::test]
fn preference_numbers_step_and_stop_at_the_limits(cx: &mut TestAppContext) {
    let row = Row::new("size", "Size", "", Control::Number { value: 9, min: 8, max: 10 });
    let pages = vec![Page::new("general", "General", 0, vec![row])];
    let (handle, settings) = open(cx, |window, app| Settings::mount(pages, "general", Rc::new(|_, _| Ok(())), window, app).unwrap());
    let steps: [Step; 5] = [
        (|window, app| window.click("increment", app), 10),
        (|window, app| window.click("increment", app), 10),
        (|window, app| window.click("decrement", app), 9),
        (|window, app| window.press("down", app), 8),
        (|window, app| window.press("down", app), 8),
    ];
    for (step, expected) in steps {
        ui(cx, handle, |window, app| {
            window.render_frame(app);
            step(window, app);
        });
        cx.run_until_parked();
        ui(cx, handle, |_, app| assert_eq!(settings.read(app).value("size"), Some(&Value::Int(expected))));
    }
    ui(cx, handle, |window, app| {
        window.press("secondary-a", app);
        window.input("-", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| {
        assert!(settings.read(app).validation("size").is_some(), "an unfinished number is explained, not stored");
        assert_eq!(settings.read(app).value("size"), Some(&Value::Int(8)));
    });
}

#[gpui::test]
fn dialog_numbers_step_from_empty_and_refuse_letters(cx: &mut TestAppContext) {
    let (handle, form) = open(cx, |window, app| {
        let mut spec = spec();
        spec.ctls = vec![ctl(10, Kind::Number(Some(1), Some(3)), "", 8, 8, 200, 30)];
        Form::mount(spec, None, window, app).unwrap()
    });
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click("increment", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(form.read(app).text(10, app).unwrap(), "1");
        window.input("x", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| assert_eq!(form.read(app).text(10, app).unwrap(), "1"));
}
