use gpui::component::{ActiveTheme, button::Button};
use gpui::{App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};
use notepp_ui_gpui::{
    contract::{error::Result, theme::Theme},
    forms::{self, ApplyDecision, Form, Kind, Validation, ctl},
    settings::{Control, Custom, Page, Report, Row, Settings, Value},
    theme,
};
use std::{fmt, rc::Rc};

pub(super) fn form(window: &mut Window, app: &mut App) -> Result<Entity<Form>> {
    Form::mount(
        forms::Spec {
            title: "Example form",
            size: (480, 400),
            ctls: vec![
                ctl(0, Kind::Label, "Name", 8, 8, 90, 30),
                ctl(10, Kind::Edit, "Example", 108, 8, 340, 30),
                ctl(1, Kind::Label, "Password", 8, 48, 90, 30),
                ctl(11, Kind::Password, "example", 108, 48, 340, 30),
                ctl(2, Kind::Group, "Options", 8, 90, 440, 110),
                ctl(12, Kind::Check, "Remember this choice", 20, 108, 400, 30),
                ctl(13, Kind::Radio(true), "First option", 20, 148, 190, 30),
                ctl(14, Kind::Radio(false), "Second option", 238, 148, 190, 30),
                ctl(15, Kind::MultiEdit(false), "Editable example notes", 8, 216, 440, 72),
                ctl(16, Kind::Button, "Example action", 8, 300, 180, 30),
            ],
            ok: "Apply",
            buttons: None,
            on_change: None,
            on_apply: Some(Rc::new(|values| {
                Ok(if values.text(10).trim().is_empty() {
                    ApplyDecision::Veto(Validation { field: Some(10), message: "Enter a name before applying".into() })
                } else {
                    ApplyDecision::Accept
                })
            })),
        },
        None,
        window,
        app,
    )
}

pub(super) fn settings(window: &mut Window, app: &mut App) -> Result<Entity<Settings>> {
    let custom = Custom { size: (320, 80), build: Rc::new(|report, _, app| app.new(|_| CustomArea { report, error: None }).into()) };
    let pages = vec![
        Page::new(
            "general",
            "General",
            0,
            vec![
                Row::heading("Example preferences"),
                Row::new("enabled", "Enabled", "An example toggle", Control::Toggle(true)),
                Row::new("count", "Result count", "Between 1 and 100", Control::Number { value: 8, min: 1, max: 100 }),
                Row::new("name", "Display name", "", Control::Text("Example".into())),
                Row::new("appearance", "Appearance", "", Control::Choice { options: vec!["Light".into(), "Dark".into()], selected: 0 }),
                Row::new("encoding", "Encoding", "", Control::Dropdown { options: vec!["UTF-8".into(), "UTF-16".into()], selected: 0 }),
                Row::new("action", "Example action", "", Control::Button("Apply example".into())),
            ],
        ),
        Page::new("custom", "Custom area", 1, vec![Row::new("extension", "Application-owned control", "The backend owns this view", Control::Custom(custom))]),
    ];
    Settings::mount(pages, "general", Rc::new(|_, _| Ok(())), window, app)
}

struct CustomArea {
    report: Report,
    error: Option<String>,
}

impl fmt::Debug for CustomArea {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomArea").finish_non_exhaustive()
    }
}

impl Render for CustomArea {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(theme::length(Theme::default().spacing.md))
            .child(Button::new("custom-settings-example").label("Report an example custom value").on_click(cx.listener(|view, _, _, cx| {
                view.error = (view.report)(Value::Pressed, cx).err().map(|error| error.to_string());
                cx.notify();
            })))
            .children(self.error.iter().map(|error| div().text_color(cx.theme().danger).child(error.clone())))
    }
}
