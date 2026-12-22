//! The workbench's owned state: the running folder reads, the open overlay and the handle the application finds it by.
//! Every worker is owned here and cancelled when its entry is replaced, cleared or dropped.
use crate::application::layout::store::Stored;
use gpui_kit::{AnyWindowHandle, Entity, Subscription, Task};
use notepp_ui_gpui::quick_pick::QuickPickView;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// One folder read in flight: the flag the worker polls and the task that delivers its result.
pub(super) struct Load {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) _task: Task<()>,
}

impl Drop for Load {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

/// What an overlay entry stands for; the list shown is only a rendering of these exact targets.
#[derive(Clone, Debug)]
pub(super) enum Targets {
    Paths(Vec<PathBuf>),
    Documents(Vec<u64>),
    /// The entry ids are command ids.
    Commands,
}

pub(super) struct Overlay {
    pub(super) view: Entity<QuickPickView>,
    pub(super) targets: Targets,
    pub(super) _subscription: Subscription,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) loads: HashMap<PathBuf, Load>,
    pub(super) overlay: Option<Overlay>,
    /// The Quick Open scan still running; dropping it discards its result.
    pub(super) scan: Option<Task<()>>,
    pub(super) tree_hidden: bool,
    /// The document the main pane last showed, so a docked active page leaves the main pane unchanged.
    pub(super) main_doc: Option<u64>,
    /// The floating windows by document id; closing one is the owner's job (`layout::float`).
    pub(super) floats: HashMap<u64, AnyWindowHandle>,
    /// The chrome and native owner of each floating window.
    pub(super) hosts: HashMap<u64, crate::application::layout::FloatChrome>,
    /// The main window, recorded when the layout is restored.
    pub(super) main: Option<AnyWindowHandle>,
    /// The strip page that was active before a floating window took over `active`.
    pub(super) strip_active: Option<u64>,
    /// Float windows whose media release was refused and already reported; cleared when the release succeeds.
    pub(super) release_refused: std::collections::HashSet<u64>,
    /// The title last given to each floating window, so a window is only touched when its title changes.
    pub(super) titles: HashMap<u64, String>,
    /// The saved layout has been read; nothing is written before.
    pub(super) restored: bool,
    pub(super) restoring: bool,
    /// The Function List rows of (document, revision), so typing elsewhere does not re-extract.
    pub(super) functions: Option<(u64, u64, std::rc::Rc<Vec<super::side::SideRow>>)>,
    /// What layout.json holds, or is about to.
    pub(super) saved: Option<Stored>,
    /// The pending debounced write and the layout it will write.
    pub(super) debounce: Option<(Stored, Task<()>)>,
    pub(super) writing: Option<Task<()>>,
    /// Media pages waiting for their latest scene before moving to another window.
    pub(super) moves: HashMap<u64, crate::application::layout::PendingMove>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").field("loads", &self.loads.len()).field("overlay", &self.overlay.is_some()).finish_non_exhaustive()
    }
}
