//! The window modes of the original (F11 full screen, always on top, F12 post-it, distraction free) and what each hides.
//! Post-it and distraction free exclude each other, as in the original handlers.

#[allow(clippy::struct_excessive_bools, reason = "independent on/off switches that are persisted or compared as one value")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Modes {
    pub(crate) fullscreen: bool,
    pub(crate) on_top: bool,
    pub(crate) postit: bool,
    pub(crate) distraction: bool,
}

/// What the window shows under the current modes.
#[allow(clippy::struct_excessive_bools, reason = "independent on/off switches that are persisted or compared as one value")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Visible {
    pub(crate) menu: bool,
    pub(crate) toolbar: bool,
    pub(crate) tabs: bool,
    pub(crate) status: bool,
    pub(crate) margins: bool,
}

/// What a mode change asks of the window besides the flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Fullscreen(bool),
    OnTop(bool),
    Chrome,
}

impl Modes {
    pub(crate) fn toggle_fullscreen(&mut self) -> Effect {
        self.fullscreen = !self.fullscreen;
        Effect::Fullscreen(self.fullscreen)
    }

    pub(crate) fn toggle_on_top(&mut self) -> Effect {
        self.on_top = !self.on_top;
        Effect::OnTop(self.on_top)
    }

    pub(crate) fn toggle_postit(&mut self) -> Effect {
        self.postit = !self.postit;
        if self.postit {
            self.distraction = false;
        }
        Effect::Chrome
    }

    /// Distraction free also takes the window full screen and leaves it again, like the original.
    pub(crate) fn toggle_distraction(&mut self) -> [Effect; 2] {
        self.distraction = !self.distraction;
        if self.distraction {
            self.postit = false;
        }
        self.fullscreen = self.distraction;
        [Effect::Chrome, Effect::Fullscreen(self.fullscreen)]
    }

    /// The parts still shown. `tools`, `tabs` and `status` are the user's own settings; a mode can only hide more.
    pub(crate) fn visible(self, tools: bool, tabs: bool, status: bool) -> Visible {
        let calm = self.postit || self.distraction;
        Visible { menu: !self.postit, toolbar: tools && !calm, tabs: tabs && !calm, status: status && !calm, margins: !self.distraction }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postit_and_distraction_exclude_each_other() {
        let mut modes = Modes::default();
        modes.toggle_postit();
        assert!(modes.postit);
        let effects = modes.toggle_distraction();
        assert!(modes.distraction && !modes.postit && modes.fullscreen);
        assert_eq!(effects[1], Effect::Fullscreen(true));
        modes.toggle_postit();
        assert!(modes.postit && !modes.distraction);
        assert!(modes.fullscreen, "leaving distraction via post-it keeps the frame as it is");
    }

    #[test]
    fn modes_only_hide_more_than_the_settings() {
        let all = Modes::default().visible(true, true, true);
        assert_eq!(all, Visible { menu: true, toolbar: true, tabs: true, status: true, margins: true });
        let distraction = Modes { distraction: true, ..Modes::default() }.visible(true, true, true);
        assert_eq!((distraction.menu, distraction.toolbar, distraction.margins), (true, false, false));
        let postit = Modes { postit: true, ..Modes::default() }.visible(true, true, true);
        assert_eq!((postit.menu, postit.status, postit.margins), (false, false, true));
        assert!(!Modes::default().visible(false, true, true).toolbar);
    }

    #[test]
    fn distraction_off_leaves_fullscreen() {
        let mut modes = Modes::default();
        modes.toggle_distraction();
        assert_eq!(modes.toggle_distraction()[1], Effect::Fullscreen(false));
    }
}
