//! The window modes: full screen, always on top, post-it and distraction free, applied to the main window.
use super::modes::Effect;
use crate::{application::Application, platform::layout as native};
use gpui_kit::{Context, Window};
use notepp_core::commands as c;

impl Application {
    /// Run a window-mode command. True when the id is one of them.
    pub(super) fn modes_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let effects = match id {
            c::ID_ON_TOP => vec![self.modes.toggle_on_top()],
            c::ID_FULLSCREEN => vec![self.modes.toggle_fullscreen()],
            c::ID_POSTIT => vec![self.modes.toggle_postit()],
            c::ID_DISTRACTION => self.modes.toggle_distraction().to_vec(),
            _ => return false,
        };
        for effect in effects {
            self.apply_effect(effect, window, cx);
        }
        true
    }

    fn apply_effect(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        match effect {
            Effect::Fullscreen(on) => {
                if window.is_fullscreen() != on {
                    window.toggle_fullscreen();
                }
            }
            Effect::OnTop(on) => {
                if let Err(error) = native::set_always_on_top(window, on) {
                    self.modes.on_top = !on;
                    self.report(error, cx);
                }
            }
            Effect::Chrome => self.update_visibility(window, cx),
        }
        self.sync(cx);
    }
}
