use super::{Kind, Spec};
use crate::contract::{
    error::{Result, UiError},
    form::layout::{Placed, check},
};

pub(super) fn spec(spec: &Spec<'_>) -> Result<()> {
    if spec.size.0 <= 0 || spec.size.1 <= 0 {
        return Err(UiError::InvalidInput("Form dimensions must be positive"));
    }
    for ctl in &spec.ctls {
        let (x, y, w, h) = ctl.rect;
        if x.checked_add(w).is_none() || y.checked_add(h).is_none() {
            return Err(UiError::InvalidInput("Form geometry overflows logical coordinates"));
        }
        if ctl.id == 0 && !matches!(ctl.kind, Kind::Label | Kind::Group) {
            return Err(UiError::InvalidInput("Interactive form controls require a nonzero ID"));
        }
        if ctl.kind == Kind::Swatch {
            let target = ctl.text.parse::<usize>().ok();
            if !spec.ctls.iter().any(|other| Some(other.id) == target && matches!(other.kind, Kind::Edit | Kind::Password | Kind::MultiEdit(_))) {
                return Err(UiError::InvalidInput("A swatch must reference an existing text field"));
            }
        }
    }
    let placed: Vec<_> = spec.ctls.iter().map(|ctl| Placed { id: ctl.id, rect: ctl.rect }).collect();
    let buttons: Vec<_> = spec.buttons.into_iter().flat_map(|(ok, cancel)| [(ok.0, ok.1, 80, 26), (cancel.0, cancel.1, 80, 26)]).collect();
    if buttons.iter().any(|(x, y, w, h)| x.checked_add(*w).is_none() || y.checked_add(*h).is_none()) {
        return Err(UiError::InvalidInput("Form button geometry overflows logical coordinates"));
    }
    if !check(spec.size, &placed, &buttons).is_empty() {
        return Err(UiError::InvalidInput("Invalid shared form layout: duplicate IDs, empty, out-of-bounds or overlapping button geometry"));
    }
    Ok(())
}
