use super::{Form, Kind, Spec, Status, Values, fields::Field};
use gpui::component::input::{InputEvent, InputState, NumberStep, TextareaState};
use gpui::{AppContext, Context, Window};
use std::collections::HashMap;

fn accessible_name(form: &Form, ctl: &super::Ctl) -> String {
    match ctl.kind {
        Kind::Edit | Kind::Number(..) | Kind::Password | Kind::MultiEdit(_) => form
            .controls
            .iter()
            .rev()
            .find(|field| field.ctl.kind == Kind::Label && field.ctl.rect.1 == ctl.rect.1)
            .map_or_else(|| format!("{}: field {}", form.title, ctl.id), |field| field.ctl.text.clone()),
        Kind::Swatch => "Colour preview".into(),
        _ if !ctl.text.is_empty() => ctl.text.clone(),
        _ => format!("{}: field {}", form.title, ctl.id),
    }
}

impl Form {
    pub(super) fn build(spec: Spec<'_>, initial: Option<&Values>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut form = Self {
            title: spec.title.into(),
            ok: spec.ok.into(),
            controls: Vec::new(),
            initial: Values::from_fields(HashMap::new(), HashMap::new()),
            status: Status::Editing,
            error: None,
            on_change: spec.on_change,
            on_apply: spec.on_apply,
            focus: cx.focus_handle(),
            subscriptions: Vec::new(),
        };
        let mut radio_group = 0;
        let mut first_radio = true;
        for (index, ctl) in spec.ctls.into_iter().enumerate() {
            if let Kind::Radio(start) = ctl.kind
                && (start || first_radio)
            {
                radio_group += 1;
                first_radio = false;
            }
            let group_checked = form.controls.iter().any(|f| matches!(f.ctl.kind, Kind::Radio(_)) && f.group == radio_group && f.checked);
            let checked = initial.map_or(matches!(ctl.kind, Kind::Radio(_)) && !group_checked, |v| v.checked(ctl.id));
            let checked = checked && (!matches!(ctl.kind, Kind::Radio(_)) || !group_checked);
            let text = initial.map_or_else(|| ctl.text.clone(), |v| v.text(ctl.id).to_owned());
            let name = accessible_name(&form, &ctl);
            let mut field = Field::new(ctl, format!("form-{}-{index}", cx.entity_id()).into(), name, checked, radio_group, cx.focus_handle());
            form.mount_text(&mut field, &text, window, cx);
            form.controls.push(field);
        }

        form.initial = form.values(cx);
        form
    }

    fn mount_text(&mut self, field: &mut Field, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = field.ctl.id;
        match field.ctl.kind {
            Kind::Edit | Kind::Number(..) | Kind::Password => {
                let state = cx.new(|cx| {
                    let mut state = InputState::new(window, cx).masked(field.ctl.kind == Kind::Password);
                    if let Kind::Number(min, max) = field.ctl.kind {
                        state.set_step(NumberStep::from(1.0), window, cx);
                        state.set_min(min.map(f64::from), window, cx);
                        state.set_max(max.map(f64::from), window, cx);
                    }
                    state.set_value(text.to_owned(), window, cx);
                    state
                });
                self.subscriptions.push(cx.subscribe_in(&state, window, move |form, _, event, _, cx| match event {
                    InputEvent::Change => form.changed(id, cx),
                    InputEvent::PressEnter { .. } => form.confirm(cx),
                    _ => {}
                }));
                field.input = Some(state);
            }
            Kind::MultiEdit(_) => {
                let state = cx.new(|cx| {
                    let mut state = TextareaState::new(window, cx).rows(3);
                    state.set_value(text.to_owned(), window, cx);
                    state
                });
                self.subscriptions.push(cx.subscribe(&state, move |form, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        form.changed(id, cx);
                    }
                }));
                field.multiline = Some(state);
            }
            _ => {}
        }
    }
}
