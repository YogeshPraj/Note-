use crate::{
    GpuiContext,
    contract::{
        control::{Callback, Control},
        error::{Result, UiError},
        num,
        window::{State, Viewport, Window as WindowPort},
    },
    platform,
};
use gpui::{AnyWindowHandle, App, Window};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
};

type CloseGuard = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// One lifecycle owner per GPUI window. Clones share its title, close guard and modal state.
#[derive(Clone)]
pub struct GpuiWindow {
    pub(crate) owner: AnyWindowHandle,
    title: Rc<RefCell<String>>,
    closed: Rc<Cell<bool>>,
    guard: CloseGuard,
    pub(crate) prompting: Rc<Cell<bool>>,
    checking_close: Rc<Cell<bool>>,
    _lifetime: Rc<gpui::Subscription>,
}

impl fmt::Debug for GpuiWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuiWindow").field("owner", &self.owner).field("title", &self.title).field("closed", &self.closed).finish_non_exhaustive()
    }
}

impl GpuiWindow {
    /// Installs the same close guard for native close requests and the shared window port.
    ///
    /// # Errors
    /// Rejects NUL in titles and reports unavailable owners or native title failures.
    pub fn new(title: &str, context: &mut GpuiContext<'_>, guard: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Result<Self> {
        validate_title(title)?;
        platform::check_title(context.window, title)?;
        let owner = context.window.window_handle();
        let closed = Rc::new(Cell::new(false));
        let weak_closed = Rc::downgrade(&closed);
        let lifetime = context.app.on_window_closed(move |_, id| {
            if id == owner.window_id()
                && let Some(closed) = weak_closed.upgrade()
            {
                closed.set(true);
            }
        });
        let port = Self {
            owner,
            title: Rc::new(RefCell::new(title.into())),
            closed,
            guard: Rc::new(guard),
            prompting: Rc::new(Cell::new(false)),
            checking_close: Rc::new(Cell::new(false)),
            _lifetime: Rc::new(lifetime),
        };
        context.window.set_window_title(title);
        let closing = port.clone();
        context.window.on_window_should_close(context.app, move |window, cx| window.is_input_enabled() && closing.allow_close(window, cx));
        Ok(port)
    }

    pub(crate) fn ensure(&self, context: &GpuiContext<'_>) -> Result<()> {
        if self.closed.get() || context.window.is_removed() || self.owner != context.window.window_handle() {
            return Err(UiError::Detached);
        }
        Ok(())
    }

    /// Re-enter the owning window on a later UI turn, after the emitting entity's borrow has ended.
    ///
    /// # Errors
    /// Returns `UiError::Detached` when this is not the live owning window.
    pub fn callback<T: 'static>(
        &self,
        context: &GpuiContext<'_>,
        callback: impl Fn(T, &mut GpuiContext<'_>) -> Result<()> + 'static,
        failure: Callback<UiError>,
    ) -> Result<Callback<T>> {
        self.ensure(context)?;
        let async_context = context.window.to_async(context.app);
        let callback = Rc::new(callback);
        let owner = self.clone();
        Ok(Rc::new(move |event| {
            if owner.closed.get() {
                failure(UiError::Detached);
                return;
            }
            let callback = callback.clone();
            let owner = owner.clone();
            let failure = failure.clone();
            async_context
                .spawn(async move |cx| {
                    let result = cx
                        .update(|window, app| {
                            let mut context = GpuiContext { window, app };
                            owner.ensure(&context)?;
                            callback(event, &mut context)
                        })
                        .map_err(|_| UiError::Detached)
                        .and_then(std::convert::identity);
                    if let Err(error) = result {
                        failure(error);
                    }
                })
                .detach();
        }))
    }

    fn allow_close(&self, window: &mut Window, cx: &mut App) -> bool {
        if self.closed.get() || self.prompting.get() || self.checking_close.replace(true) {
            return false;
        }
        let _evaluation = CloseEvaluation(&self.checking_close);
        let allowed = (self.guard)(window, cx);
        if allowed && !self.prompting.get() {
            self.closed.set(true);
            return true;
        }
        false
    }
}

struct CloseEvaluation<'a>(&'a Cell<bool>);

impl Drop for CloseEvaluation<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn validate_title(title: &str) -> Result<()> {
    if title.contains('\0') {
        return Err(UiError::InvalidInput("Window titles cannot contain NUL"));
    }
    Ok(())
}

impl Control<GpuiContext<'_>> for GpuiWindow {
    fn attached(&self, context: &mut GpuiContext<'_>) -> bool {
        self.ensure(context).is_ok()
    }
    fn set_enabled(&self, context: &mut GpuiContext<'_>, enabled: bool) -> Result<()> {
        self.ensure(context)?;
        platform::set_enabled(context.window, context.app, enabled)
    }
    fn set_visible(&self, context: &mut GpuiContext<'_>, visible: bool) -> Result<()> {
        self.ensure(context)?;
        platform::set_visible(context.window, visible)
    }
    fn focus(&self, context: &mut GpuiContext<'_>) -> Result<()> {
        self.ensure(context)?;
        if !context.window.is_input_enabled() {
            return Err(UiError::InvalidInput("A disabled window cannot receive focus"));
        }
        platform::focus(context.window)
    }
    fn set_accessible_name(&self, context: &mut GpuiContext<'_>, name: &str) -> Result<()> {
        self.ensure(context)?;
        if name.contains('\0') {
            return Err(UiError::InvalidInput("Window accessible names cannot contain NUL"));
        }
        if !context.window.is_a11y_enabled() {
            return Err(UiError::Unsupported("accessibility is explicitly disabled for this GPUI application"));
        }
        context.window.set_window_accessible_name(Some(name.to_owned().into()));
        Ok(())
    }
}

impl WindowPort<GpuiContext<'_>> for GpuiWindow {
    fn title(&self, context: &mut GpuiContext<'_>) -> Result<String> {
        self.ensure(context)?;
        Ok(self.title.borrow().clone())
    }
    fn set_title(&self, context: &mut GpuiContext<'_>, title: &str) -> Result<()> {
        self.ensure(context)?;
        validate_title(title)?;
        platform::check_title(context.window, title)?;
        context.window.set_window_title(title);
        *self.title.borrow_mut() = title.into();
        Ok(())
    }
    fn viewport(&self, context: &mut GpuiContext<'_>) -> Result<Viewport> {
        self.ensure(context)?;
        let size = context.window.viewport_size();
        Ok(Viewport {
            width: num::round_i32(f64::from(f32::from(size.width))),
            height: num::round_i32(f64::from(f32::from(size.height))),
            scale: f64::from(context.window.scale_factor()),
        })
    }
    fn state(&self, context: &mut GpuiContext<'_>) -> Result<State> {
        self.ensure(context)?;
        platform::state(context.window)
    }
    fn request_close(&self, context: &mut GpuiContext<'_>) -> Result<()> {
        self.ensure(context)?;
        if self.allow_close(context.window, context.app) {
            context.window.remove_window();
        }
        Ok(())
    }
}
