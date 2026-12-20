use crate::contract::{
    error::Result,
    window::{State, Viewport, Window},
};
use wxdragon::prelude::*;

#[derive(Clone, Copy)]
pub struct WxWindow(Frame);

impl std::fmt::Debug for WxWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WxWindow").finish_non_exhaustive()
    }
}
impl WxWindow {
    pub fn new(frame: Frame) -> Self {
        Self(frame)
    }
}
super::control_port!(WxWindow);

impl Window for WxWindow {
    fn title(&self, (): &mut ()) -> Result<String> {
        super::ensure(&self.0)?;
        Ok(self.0.get_title())
    }
    fn set_title(&self, (): &mut (), title: &str) -> Result<()> {
        super::ensure(&self.0)?;
        self.0.set_title(title);
        Ok(())
    }
    fn viewport(&self, (): &mut ()) -> Result<Viewport> {
        super::ensure(&self.0)?;
        let size = self.0.get_client_size();
        Ok(Viewport { width: size.width, height: size.height, scale: crate::theme::for_window(&self.0).scale })
    }
    fn state(&self, (): &mut ()) -> Result<State> {
        super::ensure(&self.0)?;
        Ok(State { visible: self.0.is_shown(), minimized: self.0.is_iconized(), maximized: self.0.is_maximized() })
    }
    fn request_close(&self, (): &mut ()) -> Result<()> {
        super::ensure(&self.0)?;
        self.0.close(false);
        Ok(())
    }
}
