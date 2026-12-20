//! Window capabilities; native close guards, owners and event-loop lifetime stay backend-owned.
use crate::{control::Control, error::Result};

/// Client-coordinate units and the owner's design-token scale, not a process-global monitor scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width: i32,
    pub height: i32,
    pub scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
}

pub trait Window<Context = ()>: Control<Context> {
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn title(&self, context: &mut Context) -> Result<String>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn set_title(&self, context: &mut Context, title: &str) -> Result<()>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn viewport(&self, context: &mut Context) -> Result<Viewport>;
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn state(&self, context: &mut Context) -> Result<State>;
    /// Request ordinary close processing. Does not force destruction or bypass unsaved-document guards.
    /// # Errors
    /// Returns detached-owner or backend failures.
    fn request_close(&self, context: &mut Context) -> Result<()>;
}
