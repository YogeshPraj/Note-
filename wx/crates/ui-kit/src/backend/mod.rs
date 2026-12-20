//! wx implementations of the shared presentation ports. No domain logic belongs here.
use crate::contract::error::{Result, UiError};
use wxdragon::prelude::WxWidget;

mod controls;
mod window;
pub use window::WxWindow;

macro_rules! control_port {
    ($name:ty) => {
        impl $crate::contract::control::Control for $name {
            fn attached(&self, _: &mut ()) -> bool {
                ::wxdragon::prelude::WxWidget::is_valid(&self.0)
            }
            fn set_enabled(&self, _: &mut (), enabled: bool) -> $crate::contract::error::Result<()> {
                $crate::backend::ensure(&self.0)?;
                ::wxdragon::prelude::WxWidget::enable(&self.0, enabled);
                Ok(())
            }
            fn set_visible(&self, _: &mut (), visible: bool) -> $crate::contract::error::Result<()> {
                $crate::backend::ensure(&self.0)?;
                ::wxdragon::prelude::WxWidget::show(&self.0, visible);
                Ok(())
            }
            fn focus(&self, _: &mut ()) -> $crate::contract::error::Result<()> {
                $crate::backend::ensure(&self.0)?;
                ::wxdragon::prelude::WxWidget::set_focus(&self.0);
                Ok(())
            }
            fn set_accessible_name(&self, _: &mut (), name: &str) -> $crate::contract::error::Result<()> {
                $crate::backend::ensure(&self.0)?;
                ::wxdragon::prelude::WxWidget::set_name(&self.0, name);
                Ok(())
            }
        }
    };
}
pub(crate) use control_port;
pub(crate) fn ensure(widget: &impl WxWidget) -> Result<()> {
    if widget.is_valid() { Ok(()) } else { Err(UiError::Detached) }
}
