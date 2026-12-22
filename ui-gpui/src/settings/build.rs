use super::{
    Control, OnChange, Page, Report, Settings, Value,
    model::{ChoiceItem, LiveRow},
};
use crate::contract::error::{Result, UiError};
use gpui::component::{
    IndexPath,
    input::{InputEvent, InputState, NumberStep},
    select::{SelectEvent, SelectState},
    setting::{SelectIndex, SettingsState},
};
use gpui::{AppContext, Context, Entity, Window};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

pub(super) fn validate(pages: &[Page]) -> Result<()> {
    let (mut ids, mut keys) = (HashSet::new(), HashSet::new());
    let mut previous = 0_u8;
    for (index, page) in pages.iter().enumerate() {
        if page.id.is_empty() || !ids.insert(page.id) || (index == 0 && page.level != 0) || page.level > previous.saturating_add(1) {
            return Err(UiError::InvalidInput("Settings pages need unique IDs and contiguous nesting levels"));
        }
        previous = page.level;
        for row in &page.rows {
            if matches!(row.control, Control::Heading) {
                continue;
            }
            if row.key.is_empty() || !keys.insert(row.key) {
                return Err(UiError::InvalidInput("Settings rows require globally unique nonempty keys"));
            }
            match &row.control {
                Control::Number { value, min, max } if min > max || value < min || value > max => {
                    return Err(UiError::InvalidInput("Invalid numeric settings range or initial value"));
                }
                Control::Choice { options, selected } | Control::Dropdown { options, selected } if *selected >= options.len() => {
                    return Err(UiError::InvalidInput("Settings choice requires an existing initial option"));
                }
                Control::Custom(custom) if custom.size.0 <= 0 || custom.size.1 <= 0 => {
                    return Err(UiError::InvalidInput("Custom settings dimensions must be positive"));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

impl Settings {
    pub(super) fn build(pages: Vec<Page>, start: &str, on_change: OnChange, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = super::page_index(&pages, start);
        let kit = cx.new(|cx| {
            let mut kit = SettingsState::new(window, cx);
            kit.set_selected_index(SelectIndex { page_ix: current, group_ix: None }, cx);
            kit
        });
        let subscription = cx.observe(&kit, |settings, kit, cx| {
            let index = kit.read(cx).selected_index().page_ix;
            if index != settings.current && index < settings.pages.len() {
                settings.current = index;
                cx.emit(super::SettingsEvent::PageSelected(settings.pages[index].id));
                cx.notify();
            }
        });
        let mut settings = Self {
            current,
            pages,
            rows: HashMap::new(),
            errors: HashMap::new(),
            on_change,
            kit,
            _kit_subscription: subscription,
            subscriptions: Vec::new(),
            generation: Rc::new(()),
        };
        settings.mount_rows(window, cx);
        settings
    }

    pub(super) fn mount_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows: Vec<_> = self.pages.iter().flat_map(|page| page.rows.iter().cloned()).collect();
        for (index, row) in rows.into_iter().enumerate() {
            if matches!(row.control, Control::Heading) {
                continue;
            }
            let key = row.key;
            let mut live = LiveRow {
                id: format!("settings-{}-row-{index}", cx.entity_id()).into(),
                value: initial(&row.control),
                input: None,
                select: None,
                custom: None,
            };
            match &row.control {
                Control::Text(text) => drop(self.mount_input(&mut live, key, text, window, cx)),
                Control::Number { value, min, max } => {
                    let bound = |value: i64| i32::try_from(value).ok().map(f64::from);
                    self.mount_input(&mut live, key, &value.to_string(), window, cx).update(cx, |input, cx| {
                        input.set_step(NumberStep::from(1.0), window, cx);
                        input.set_min(bound(*min), window, cx);
                        input.set_max(bound(*max), window, cx);
                    });
                }
                Control::Dropdown { options, selected } => self.mount_select(&mut live, key, options, *selected, window, cx),
                Control::Custom(custom) => {
                    let weak = cx.entity().downgrade();
                    let generation = Rc::downgrade(&self.generation);
                    let report: Report = Rc::new(move |value, app| {
                        let _live_generation = generation.upgrade().ok_or(UiError::Detached)?;
                        weak.update(app, |settings, cx| settings.change(key, value, cx)).map_err(|_| UiError::Detached)?
                    });
                    live.custom = Some((custom.build)(report, window, cx));
                }
                _ => {}
            }
            self.rows.insert(key, live);
        }
    }

    fn mount_input(&mut self, live: &mut LiveRow, key: &'static str, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(text.to_owned(), window, cx);
            input
        });
        self.subscriptions.push(cx.subscribe_in(&input, window, move |settings, input, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                settings.input_changed(key, &text, cx);
            } else if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) && !settings.errors.contains_key(key) {
                settings.sync_control(key, window, cx);
            }
        }));
        live.input = Some(input.clone());
        input
    }

    fn mount_select(&mut self, live: &mut LiveRow, key: &'static str, options: &[String], selected: usize, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<_> = options.iter().enumerate().map(|(index, title)| ChoiceItem { index, title: title.clone() }).collect();
        let select = cx.new(|cx| SelectState::new(items, Some(IndexPath::default().row(selected)), window, cx).searchable(false));
        self.subscriptions.push(cx.subscribe_in(&select, window, move |settings, _, event, window, cx| {
            if let SelectEvent::Confirm(Some(index)) = event {
                settings.report_change(key, Value::Choice(*index), cx);
                settings.sync_control(key, window, cx);
            }
        }));
        live.select = Some(select);
    }
}

fn initial(control: &Control) -> Option<Value> {
    match control {
        Control::Toggle(value) => Some(Value::Bool(*value)),
        Control::Number { value, .. } => Some(Value::Int(*value)),
        Control::Text(value) => Some(Value::Text(value.clone())),
        Control::Choice { selected, .. } | Control::Dropdown { selected, .. } => Some(Value::Choice(*selected)),
        Control::Heading | Control::Custom(_) | Control::Button(_) => None,
    }
}
