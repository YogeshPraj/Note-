//! What a form hands back: the text and check marks entered, read just before it closed.

use std::collections::HashMap;

use super::{Form, Kind};

pub use notepp_ui_contract::form::Values;

/// Read every edit box and check mark of the form.
pub(super) fn collect(kinds: &[(usize, Kind)], form: &Form) -> Values {
    let (mut text, mut checked) = (HashMap::new(), HashMap::new());
    for (id, kind) in kinds {
        match kind {
            Kind::Edit | Kind::Number(..) | Kind::Password | Kind::MultiEdit(_) => {
                text.insert(*id, form.text(*id));
            }
            Kind::Check | Kind::Radio(_) => {
                checked.insert(*id, form.checked(*id));
            }
            _ => {}
        }
    }
    Values::from_fields(text, checked)
}
