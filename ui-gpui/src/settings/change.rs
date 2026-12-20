use super::{Control, Settings, SettingsEvent, Value, parse_number};
use crate::contract::error::{Result, UiError};
use gpui::component::IndexPath;
use gpui::{Context, Window};

impl Settings {
    /// Change a setting and synchronize its Kit input/dropdown.
    ///
    /// # Errors
    /// Returns the same validation/application errors as `change`.
    pub fn set_value(&mut self, key: &str, value: Value, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let result = self.change(key, value, cx);
        if result.is_ok() {
            self.sync_control(key, window, cx);
        }
        result
    }

    /// Validate and report a typed setting change. Errors are retained inline; accepted state is unchanged.
    ///
    /// # Errors
    /// Rejects unknown keys, mismatched types, numeric bounds, invalid choices or an application's veto.
    pub fn change(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> Result<()> {
        let result = self.accept(key, value, cx);
        if let Some(key) = self.rows.get_key_value(key).map(|(key, _)| *key) {
            match &result {
                Ok(()) => {
                    self.errors.remove(key);
                }
                Err(error) => {
                    self.errors.insert(key, error.clone());
                }
            }
        }
        cx.notify();
        result
    }

    fn accept(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> Result<()> {
        let row = self
            .pages
            .iter()
            .flat_map(|page| &page.rows)
            .find(|row| row.key == key && !matches!(row.control, Control::Heading))
            .ok_or(UiError::InvalidInput("Unknown settings key"))?;
        let valid = match (&row.control, &value) {
            (Control::Toggle(_), Value::Bool(_)) | (Control::Text(_), Value::Text(_)) | (Control::Button(_), Value::Pressed) | (Control::Custom(_), _) => true,
            (Control::Number { min, max, .. }, Value::Int(value)) => (*min..=*max).contains(value),
            (Control::Choice { options, .. } | Control::Dropdown { options, .. }, Value::Choice(value)) => *value < options.len(),
            _ => false,
        };
        if !valid {
            return Err(UiError::InvalidInput("The setting value has an invalid type, range or choice"));
        }
        let key = row.key;
        if self.value(key) == Some(&value) && value != Value::Pressed {
            return Ok(());
        }
        (self.on_change)(key, value.clone())?;
        if let Some(live) = self.rows.get_mut(key) {
            live.value = Some(value.clone());
        }
        cx.emit(SettingsEvent::Changed { key, value });
        Ok(())
    }

    pub(super) fn report_change(&mut self, key: &'static str, value: Value, cx: &mut Context<Self>) {
        // `change` retains every rejection in the row; event handlers have no fallible return channel.
        let _reported_inline = self.change(key, value, cx);
    }

    pub(super) fn input_changed(&mut self, key: &'static str, text: &str, cx: &mut Context<Self>) {
        let control =
            self.pages.iter().flat_map(|page| &page.rows).find(|row| row.key == key && !matches!(row.control, Control::Heading)).map(|row| &row.control);
        let value = match control {
            Some(Control::Number { min, max, .. }) => {
                if let Some(value) = parse_number(text, *min, *max) {
                    Value::Int(value)
                } else {
                    self.errors.insert(key, UiError::InvalidInput("Enter a whole number within the setting's range"));
                    cx.notify();
                    return;
                }
            }
            Some(Control::Text(_)) => Value::Text(text.into()),
            _ => return,
        };
        self.report_change(key, value, cx);
    }

    pub(super) fn sync_control(&self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.rows.get(key) else { return };
        if let (Some(input), Some(value)) = (&live.input, &live.value) {
            let text = match value {
                Value::Text(text) => text.clone(),
                Value::Int(number) => number.to_string(),
                _ => return,
            };
            if input.read(cx).value().as_str() != text {
                input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
        }
        if let (Some(select), Some(Value::Choice(index))) = (&live.select, &live.value)
            && select.read(cx).selected_value() != Some(index)
        {
            select.update(cx, |select, cx| select.set_selected_index(Some(IndexPath::default().row(*index)), window, cx));
        }
    }
}
