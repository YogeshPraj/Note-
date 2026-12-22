#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
extern crate gpui_kit as gpui;

#[path = "forms_settings/design_layout.rs"]
mod design_layout;
#[path = "forms_settings/number_box.rs"]
mod number_box;

use gpui::{
    App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, TestAppContext, Window, WindowHandle, base::Root, div, test::TestWindowExt,
};
use notepp_ui_gpui::{
    contract::{error::UiError, theme::Theme},
    forms::{self, ApplyDecision, Form, Kind, Status, Validation, Values, ctl},
    settings::{Control, Custom, Page, Row, Settings, Value},
    theme,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

fn open<T: Render + 'static>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut App) -> Entity<T>) -> (WindowHandle<Root>, Entity<T>) {
    cx.update(|cx| {
        gpui::init(cx);
        theme::apply(&Theme::light(), cx).unwrap();
    });
    let mut entity = None;
    let handle = cx.add_window(|window, cx| {
        let view = build(window, cx);
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    (handle, entity.unwrap())
}

fn ui<R>(cx: &mut TestAppContext, handle: WindowHandle<Root>, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(handle.into(), |_, window, cx| update(window, cx)).unwrap()
}

fn spec() -> forms::Spec<'static> {
    forms::Spec {
        title: "Connection",
        size: (600, 500),
        ctls: vec![
            ctl(0, Kind::Label, "Name", 8, 8, 100, 30),
            ctl(10, Kind::Edit, "spec default", 120, 8, 350, 30),
            ctl(11, Kind::Password, "secret", 8, 46, 450, 30),
            ctl(12, Kind::Check, "Remember", 8, 84, 450, 30),
        ],
        ok: "Connect",
        buttons: None,
        on_change: None,
        on_apply: None,
    }
}

#[gpui::test]
fn live_form_values_veto_apply_and_cancel_are_explicit(cx: &mut TestAppContext) {
    let applied = Rc::new(RefCell::new(Vec::new()));
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (handle, form) = open(cx, |window, app| {
        let mut spec = spec();
        spec.ctls.insert(0, ctl(90, Kind::Group, "Account", 8, 0, 520, 200));
        spec.ctls[1].rect.1 = 10;
        let saved = applied.clone();
        spec.on_apply = Some(Rc::new(move |values| {
            if values.text(10).is_empty() {
                return Ok(ApplyDecision::Veto(Validation { field: Some(10), message: "Name is required".into() }));
            }
            saved.borrow_mut().push((values.text(10).to_owned(), values.checked(12)));
            Ok(ApplyDecision::Accept)
        }));
        let received = changes.clone();
        spec.on_change = Some(Rc::new(move |id, values| received.borrow_mut().push((id, values.text(10).to_owned()))));
        let initial = Values::from_fields(HashMap::from([(10, "initial".into()), (11, "password".into())]), HashMap::from([(12, true)]));
        Form::mount(spec, Some(&initial), window, app).unwrap()
    });
    ui(cx, handle, |window, app| {
        form.update(app, |form, cx| {
            assert_eq!(form.initial_values().text(10), "initial");
            assert!(form.initial_values().checked(12));
            form.set_text(10, "", window, cx).unwrap();
            form.apply(cx);
            assert_eq!(form.status(), Status::Editing);
            assert_eq!(form.validation().unwrap().field, Some(10));
        });
        window.render_frame(app);
        let label = window.find(format!("{}-layout", form.read(app).control_id(0).unwrap())).bounds();
        let input = window.find(form.read(app).control_id(10).unwrap()).bounds();
        assert!(label.origin.x < input.origin.x);
        assert!((label.center().y - input.center().y).abs() <= gpui::px(4.0));
        assert!(input.origin.y < gpui::px(100.0), "a group heading must not reserve its original enclosing rectangle");
        let error = form.read(app).control_id(10).unwrap();
        assert!(window.try_find(format!("{error}-error")).is_some());
        window.click(error, app);
        window.input("Alice", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert!(form.read(app).validation().is_none());
        let toggle = form.read(app).control_id(12).unwrap();
        window.click(toggle, app);
        let apply = form.update(app, |form, cx| form.apply_id(cx));
        window.click(apply, app);
    });
    cx.run_until_parked();
    assert_eq!(&*applied.borrow(), &[("Alice".to_owned(), false)]);
    assert!(changes.borrow().iter().any(|(id, value)| *id == 10 && value == "Alice"));
    ui(cx, handle, |_, app| {
        form.update(app, |form, cx| {
            assert_eq!(form.status(), Status::Applied);
            assert_eq!(form.values(cx).text(11), "password");
            form.cancel(cx);
            form.apply(cx);
            assert_eq!(form.status(), Status::Applied);
        });
    });
    assert_eq!(applied.borrow().len(), 1);
}

#[gpui::test]
fn form_kit_variants_radio_groups_readonly_lists_and_escape(cx: &mut TestAppContext) {
    let (handle, form) = open(cx, |window, app| {
        let mut spec = spec();
        spec.ctls = vec![
            ctl(0, Kind::Group, "Details", 8, 8, 500, 25),
            ctl(10, Kind::MultiEdit(true), "read only", 8, 40, 250, 70),
            ctl(11, Kind::MultiEdit(false), "editable", 270, 40, 250, 70),
            ctl(20, Kind::Radio(true), "One", 8, 118, 120, 30),
            ctl(21, Kind::Radio(false), "Two", 140, 118, 120, 30),
            ctl(22, Kind::Radio(true), "Other group", 270, 118, 240, 30),
            ctl(30, Kind::Button, "Action", 8, 156, 120, 30),
            ctl(31, Kind::DefButton, "Default action", 140, 156, 180, 30),
            ctl(40, Kind::Edit, "#123456", 8, 194, 180, 30),
            ctl(41, Kind::Swatch, "40", 200, 194, 100, 30),
            ctl(50, Kind::List, "", 8, 232, 250, 100),
            ctl(51, Kind::MultiList, "", 270, 232, 250, 100),
        ];
        let form = Form::mount(spec, None, window, app).unwrap();
        form.update(app, |form, cx| {
            for id in [50, 51] {
                form.list_fill(id, &["Name".into()], vec![vec!["A".into()], vec!["B".into()]], cx).unwrap();
            }
        });
        form
    });
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        let readonly = form.read(app).control_id(10).unwrap();
        window.click(readonly, app);
        window.input("must not change", app);
        let radio = form.read(app).control_id(21).unwrap();
        window.click(radio, app);
        let list = form.read(app).control_id(50).unwrap();
        window.click((list.clone(), 0_usize), app);
        window.click((list, 1_usize), app);
        let multi = form.read(app).control_id(51).unwrap();
        window.click((multi.clone(), 0_usize), app);
        window.click((multi, 1_usize), app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        form.update(app, |form, cx| {
            assert_eq!(form.text(10, cx).unwrap(), "read only");
            assert!(!form.checked(20).unwrap());
            assert!(form.checked(21).unwrap());
            assert!(form.checked(22).unwrap());
            assert_eq!(form.list_selected_all(50).unwrap(), vec![1]);
            assert_eq!(form.list_selected_all(51).unwrap(), vec![0, 1]);
            assert!(form.list_select(50, 99, true, cx).is_err());
        });
        window.press("home", app);
        window.press("space", app);
        window.press("escape", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| {
        assert_eq!(form.read(app).status(), Status::Cancelled);
        assert_eq!(form.read(app).list_selected_all(51).unwrap(), vec![1]);
    });
}

struct CustomView {
    report: notepp_ui_gpui::settings::Report,
}

impl std::fmt::Debug for CustomView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomView").finish_non_exhaustive()
    }
}

impl Render for CustomView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let report = self.report.clone();
        gpui::component::button::Button::new("custom-setting").label("Custom editor").on_click(cx.listener(move |_, _, _, cx| {
            report(Value::Text("custom value".into()), cx).unwrap();
        }))
    }
}

fn pages(custom: Custom) -> Vec<Page> {
    vec![
        Page::new(
            "general",
            "General",
            0,
            vec![
                Row::heading("Basics"),
                Row::new("enabled", "Enabled", "", Control::Toggle(true)),
                Row::new("count", "Count", "Between 1 and 10", Control::Number { value: 3, min: 1, max: 10 }),
                Row::new("name", "Name", "", Control::Text("original".into())),
                Row::new("choice", "Mode", "", Control::Choice { options: vec!["Same".into(), "Same".into()], selected: 0 }),
                Row::new("drop", "Dropdown", "", Control::Dropdown { options: vec!["First".into(), "Second".into()], selected: 0 }),
                Row::new("action", "Action", "", Control::Button("Run".into())),
            ],
        ),
        Page::new("advanced", "Advanced", 1, vec![Row::new("custom", "Custom", "", Control::Custom(custom))]),
    ]
}

#[gpui::test]
fn settings_numeric_choice_nested_navigation_and_custom_are_real_kit_views(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let custom = Custom { size: (100, 40), build: Rc::new(|report, _, app| app.new(|_| CustomView { report }).into()) };
    let saved = events.clone();
    let on_change: notepp_ui_gpui::settings::OnChange = Rc::new(move |key, value| {
        saved.borrow_mut().push((key.to_owned(), value));
        Ok(())
    });
    let (handle, settings) = open(cx, |window, app| Settings::mount(pages(custom), "general", on_change, window, app).unwrap());
    ui(cx, handle, |window, app| {
        settings.update(app, |settings, cx| {
            settings.input("count").unwrap().update(cx, |input, cx| input.set_value("", window, cx));
        });
        window.render_frame(app);
        window.click(settings.read(app).control_id("count").unwrap(), app);
        window.input("abc", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(settings.read(app).input("count").unwrap().read(app).value().as_str(), "", "a number box takes no letters");
        assert_eq!(settings.read(app).value("count"), Some(&Value::Int(3)));
        window.press("secondary-a", app);
        window.input("500", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(settings.read(app).value("count"), Some(&Value::Int(10)));
        assert!(settings.read(app).validation("count").is_none());
        let choice = settings.read(app).control_id("choice").unwrap();
        window.click((choice, 1_usize), app);
        let dropdown = settings.read(app).control_id("drop").unwrap();
        window.click(dropdown, app);
        window.press("down", app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(settings.read(app).value("choice"), Some(&Value::Choice(1)));
        assert_eq!(settings.read(app).value("drop"), Some(&Value::Choice(1)));
        let advanced = settings.update(app, |settings, cx| settings.page_control_id("advanced", cx).unwrap());
        window.click(advanced, app);
        window.click("custom-setting", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(settings.read(app).current_page().unwrap().id, "advanced");
        assert_eq!(settings.read(app).value("custom"), Some(&Value::Text("custom value".into())));
        settings.update(app, |settings, cx| {
            assert!(settings.change("count", Value::Int(0), cx).is_err());
            assert!(settings.change("choice", Value::Choice(100), cx).is_err());
            assert!(settings.change("enabled", Value::Text("wrong".into()), cx).is_err());
            settings.select_page("general", cx).unwrap();
        });
        window.render_frame(app);
        assert_eq!(settings.read(app).value("choice"), Some(&Value::Choice(1)));
    });
    assert!(events.borrow().contains(&("count".into(), Value::Int(10))));
    assert!(events.borrow().contains(&("custom".into(), Value::Text("custom value".into()))));
}

#[gpui::test]
fn invalid_form_layout_and_settings_models_are_typed_errors(cx: &mut TestAppContext) {
    open(cx, |window, app| {
        let mut bad = spec();
        bad.ctls.push(ctl(10, Kind::Edit, "duplicate", 8, 150, 100, 30));
        assert!(matches!(Form::mount(bad, None, window, app), Err(UiError::InvalidInput(_))));
        let bad = vec![Page::new("bad", "Bad", 0, vec![Row::new("n", "Number", "", Control::Number { value: 5, min: 10, max: 1 })])];
        assert!(matches!(Settings::mount(bad, "bad", Rc::new(|_, _| Ok(())), window, app), Err(UiError::InvalidInput(_))));
        app.new(|_| Empty)
    });
}

#[gpui::test]
fn settings_veto_keeps_accepted_values_and_rebuild_detaches_old_custom_reports(cx: &mut TestAppContext) {
    let captured = Rc::new(RefCell::new(None));
    let slot = captured.clone();
    let custom = Custom {
        size: (100, 40),
        build: Rc::new(move |report, _, app| {
            *slot.borrow_mut() = Some(report.clone());
            app.new(|_| CustomView { report }).into()
        }),
    };
    let replacement = custom.clone();
    let (handle, settings) = open(cx, |window, app| {
        Settings::mount(
            pages(custom),
            "advanced",
            Rc::new(|key, value| {
                if key == "enabled" && value == Value::Bool(false) {
                    return Err(UiError::InvalidInput("This setting is locked"));
                }
                Ok(())
            }),
            window,
            app,
        )
        .unwrap()
    });
    let old_report = captured.borrow().clone().unwrap();
    ui(cx, handle, |window, app| {
        settings.update(app, |settings, cx| {
            assert!(settings.set_value("enabled", Value::Bool(false), window, cx).is_err());
            assert_eq!(settings.value("enabled"), Some(&Value::Bool(true)));
            assert!(settings.validation("enabled").is_some());
            settings.replace_pages(pages(replacement), window, cx).unwrap();
            assert_eq!(settings.current_page().unwrap().id, "advanced");
        });
        assert_eq!(old_report(Value::Text("stale".into()), app), Err(UiError::Detached));
        window.render_frame(app);
        window.click("custom-setting", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(settings.read(app).value("custom"), Some(&Value::Text("custom value".into())));
        let nav = settings.update(app, |settings, cx| settings.page_control_id("advanced", cx).unwrap());
        window.click(nav, app);
        window.press("home", app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| assert_eq!(settings.read(app).current_page().unwrap().id, "general"));
}

#[gpui::test]
fn kit_settings_search_changes_pages_without_resetting_accepted_values(cx: &mut TestAppContext) {
    let custom = Custom { size: (100, 40), build: Rc::new(|_, _, app| app.new(|_| Empty).into()) };
    let (handle, settings) = open(cx, |window, app| Settings::mount(pages(custom), "advanced", Rc::new(|_, _| Ok(())), window, app).unwrap());
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        settings.update(app, |settings, cx| {
            settings.set_value("count", Value::Int(9), window, cx).unwrap();
            settings.focus_handle(cx).focus(window, cx);
        });
        window.input("Count", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| {
        assert_eq!(settings.read(app).current_page().unwrap().id, "general");
        assert_eq!(settings.read(app).value("count"), Some(&Value::Int(9)));
    });
}

#[derive(Debug)]
struct Empty;

#[gpui::test]
fn embedded_form_enter_activates_declared_default_without_implicit_apply(cx: &mut TestAppContext) {
    let activated = Rc::new(RefCell::new(Vec::new()));
    let saved = activated.clone();
    let (handle, form) = open(cx, |window, app| {
        let mut spec = spec();
        spec.ok = "";
        spec.ctls = vec![ctl(10, Kind::Edit, "query", 8, 8, 300, 30), ctl(20, Kind::DefButton, "Search", 8, 46, 100, 30)];
        spec.on_change = Some(Rc::new(move |id, _| saved.borrow_mut().push(id)));
        Form::mount(spec, None, window, app).unwrap()
    });
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click(form.read(app).control_id(10).unwrap(), app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    assert_eq!(&*activated.borrow(), &[20]);
    ui(cx, handle, |_, app| {
        assert_eq!(form.read(app).status(), Status::Editing);
        assert_eq!(form.read(app).values(app).text(10), "query");
    });
}

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Validation test")
    }
}
