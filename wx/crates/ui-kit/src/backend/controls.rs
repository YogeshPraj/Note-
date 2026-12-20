use super::ensure;
use crate::{
    contract::{
        control::{Action, Callback, Input, InputEvent, List, ListEvent, TextValue, Toggle},
        error::{Result, UiError},
    },
    controls::{Button, CheckBox, Label, ListView, RadioButton, TextBox, ToggleButton},
};
use std::rc::Rc;
use wxdragon::prelude::*;

impl TextValue for TextBox {
    fn read_text(&self, (): &mut ()) -> Result<String> {
        ensure(self)?;
        Ok(self.get_value())
    }
    fn write_text(&self, (): &mut (), value: &str) -> Result<()> {
        ensure(self)?;
        self.set_value(value);
        Ok(())
    }
}

macro_rules! label_value {
    ($($control:ty),+) => { $(impl TextValue for $control {
        fn read_text(&self, _: &mut ()) -> Result<String> { ensure(self)?; Ok(self.get_label()) }
        fn write_text(&self, _: &mut (), value: &str) -> Result<()> { ensure(self)?; self.set_label(value); Ok(()) }
    })+ };
}
label_value!(Label, Button);

impl Action for Button {
    fn on_activate(&self, (): &mut (), callback: Callback<()>) -> Result<()> {
        ensure(self)?;
        self.on_click(move |_| callback(()));
        Ok(())
    }
}

impl Input for TextBox {
    fn on_input(&self, (): &mut (), callback: Callback<InputEvent>) -> Result<()> {
        ensure(self)?;
        let changed = callback.clone();
        let edit = *self;
        self.on_text_updated(move |_| changed(InputEvent::Changed(edit.get_value())));
        self.on_text_enter(move |_| callback(InputEvent::Submitted(edit.get_value())));
        Ok(())
    }
}

macro_rules! toggle_value {
    ($($control:ty),+) => { $(impl Toggle for $control {
        fn checked(&self, _: &mut ()) -> Result<bool> { ensure(self)?; Ok(self.get_value()) }
        fn set_checked(&self, _: &mut (), value: bool) -> Result<()> { ensure(self)?; self.set_value(value); Ok(()) }
    })+ };
}
toggle_value!(CheckBox, RadioButton, ToggleButton);

impl List for ListView {
    fn set_rows(&self, (): &mut (), rows: Rc<Vec<String>>) -> Result<()> {
        ensure(self)?;
        if rows.is_empty() {
            self.delete_all_items();
        }
        self.set_virtual_rows(rows);
        Ok(())
    }
    fn selection(&self, (): &mut ()) -> Result<Option<usize>> {
        ensure(self)?;
        Ok(self.selected())
    }
    fn on_list_event(&self, (): &mut (), callback: Callback<Result<ListEvent>>) -> Result<()> {
        ensure(self)?;
        let selected = callback.clone();
        self.on_item_selected(move |event| {
            let index = event.get_item_index();
            if index == -1 {
                selected(Ok(ListEvent::Selected(None)));
            } else {
                selected(
                    usize::try_from(index)
                        .map(|i| ListEvent::Selected(Some(i)))
                        .map_err(|error| UiError::Backend { operation: "Selecting a list row", detail: error.to_string() }),
                );
            }
        });
        self.on_item_activated(move |event| {
            callback(
                usize::try_from(event.get_item_index())
                    .map(ListEvent::Activated)
                    .map_err(|error| UiError::Backend { operation: "Activating a list row", detail: error.to_string() }),
            );
        });
        Ok(())
    }
}
