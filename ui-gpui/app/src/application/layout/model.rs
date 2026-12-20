//! Where documents are shown, by document identity: the strip (default), one docked pane, or any number of floating
//! windows. This model never holds a document; the page list stays the single authority for text, dirty state and paths.
use notepp_core::{
    placement::Area,
    session::{DockSide, FloatRect},
};

/// The share of the space a new dock takes, in thousandths.
pub(crate) const DEFAULT_SHARE: u32 = 400;
/// A dock never shrinks below or grows beyond these shares, so neither pane can be dragged out of reach.
pub(crate) const MIN_SHARE: u32 = 100;
pub(crate) const MAX_SHARE: u32 = 900;
/// A new floating window's size, in pixels.
pub(crate) const FLOAT_SIZE: (i32, i32) = (800, 600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dock {
    pub(crate) doc: u64,
    pub(crate) side: DockSide,
    pub(crate) share: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Float {
    pub(crate) doc: u64,
    pub(crate) rect: FloatRect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Strip,
    Dock,
    Float,
}

/// What a placement change did besides the change itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Moved {
    /// A document that was docked and went back to the strip because another took the dock.
    pub(crate) displaced: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutModel {
    pub(crate) dock: Option<Dock>,
    pub(crate) floats: Vec<Float>,
}

impl LayoutModel {
    pub(crate) fn place(&self, doc: u64) -> Place {
        if self.dock.is_some_and(|dock| dock.doc == doc) {
            Place::Dock
        } else if self.floats.iter().any(|float| float.doc == doc) {
            Place::Float
        } else {
            Place::Strip
        }
    }

    pub(crate) fn hosted(&self) -> impl Iterator<Item = u64> + '_ {
        self.dock.iter().map(|dock| dock.doc).chain(self.floats.iter().map(|float| float.doc))
    }

    /// One document always stays in the strip: a document may leave it only while another remains.
    pub(crate) fn can_leave_strip(&self, doc: u64, documents: usize) -> bool {
        self.place(doc) == Place::Strip && documents.saturating_sub(self.hosted().count()) > 1
    }

    /// Dock `doc` on `side`. A document already docked changes side keeping its share; another docked document is displaced.
    pub(crate) fn dock(&mut self, doc: u64, side: DockSide) -> Moved {
        self.floats.retain(|float| float.doc != doc);
        let (share, displaced) = match self.dock {
            Some(old) if old.doc == doc => (old.share, None),
            Some(old) => (old.share, Some(old.doc)),
            None => (DEFAULT_SHARE, None),
        };
        self.dock = Some(Dock { doc, side, share });
        Moved { displaced }
    }

    /// Make `doc` a floating window at `rect`.
    pub(crate) fn float(&mut self, doc: u64, rect: FloatRect) {
        if self.dock.is_some_and(|dock| dock.doc == doc) {
            self.dock = None;
        }
        match self.floats.iter_mut().find(|float| float.doc == doc) {
            Some(float) => float.rect = rect,
            None => self.floats.push(Float { doc, rect }),
        }
    }

    /// Dock Back: the document returns to the strip. False when it was already there.
    pub(crate) fn restore(&mut self, doc: u64) -> bool {
        let before = (self.dock, self.floats.len());
        if self.dock.is_some_and(|dock| dock.doc == doc) {
            self.dock = None;
        }
        self.floats.retain(|float| float.doc != doc);
        before != (self.dock, self.floats.len())
    }

    /// The document was closed.
    pub(crate) fn forget(&mut self, doc: u64) {
        self.restore(doc);
    }

    pub(crate) fn set_share(&mut self, share: u32) {
        if let Some(dock) = &mut self.dock {
            dock.share = share.clamp(MIN_SHARE, MAX_SHARE);
        }
    }

    pub(crate) fn set_rect(&mut self, doc: u64, rect: FloatRect) {
        if let Some(float) = self.floats.iter_mut().find(|float| float.doc == doc) {
            float.rect = rect;
        }
    }
}

/// The rectangle a new floating window opens at, centred on the first screen and fitted to it.
pub(crate) fn new_float_rect(areas: &[Area], cascade: i32) -> FloatRect {
    let rect = notepp_core::placement::place(None, FLOAT_SIZE.0, FLOAT_SIZE.1, areas);
    FloatRect { x: rect.x + cascade, y: rect.y + cascade, ..rect }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: FloatRect = FloatRect { x: 10, y: 10, w: 400, h: 300, maximized: false };

    #[test]
    fn docking_replaces_the_dock_and_keeps_the_share_when_changing_side() {
        let mut model = LayoutModel::default();
        assert_eq!(model.dock(1, DockSide::Left), Moved::default());
        model.set_share(650);
        assert_eq!(model.dock(2, DockSide::Left).displaced, Some(1));
        assert_eq!(model.dock(2, DockSide::Bottom).displaced, None);
        assert_eq!(model.dock, Some(Dock { doc: 2, side: DockSide::Bottom, share: 650 }));
        assert_eq!(model.place(1), Place::Strip);
    }

    #[test]
    fn a_document_is_in_exactly_one_place() {
        let mut model = LayoutModel::default();
        model.dock(1, DockSide::Right);
        model.float(1, RECT);
        assert_eq!((model.place(1), model.dock), (Place::Float, None));
        model.dock(1, DockSide::Top);
        assert_eq!((model.place(1), model.floats.len()), (Place::Dock, 0));
        assert!(model.restore(1) && !model.restore(1));
    }

    #[test]
    fn one_document_always_stays_in_the_strip() {
        let mut model = LayoutModel::default();
        assert!(!model.can_leave_strip(1, 1));
        assert!(model.can_leave_strip(1, 2));
        model.float(2, RECT);
        assert!(!model.can_leave_strip(1, 2));
        assert!(!model.can_leave_strip(2, 3));
    }

    #[test]
    fn shares_stay_reachable() {
        let mut model = LayoutModel::default();
        model.dock(1, DockSide::Left);
        model.set_share(5);
        assert_eq!(model.dock.map(|d| d.share), Some(MIN_SHARE));
    }

    #[test]
    fn new_floats_fit_the_screen_and_cascade() {
        let area = Area { x: 0, y: 0, w: 640, h: 480 };
        let rect = new_float_rect(&[area], 0);
        assert!(rect.w <= 576 && rect.h <= 432);
        assert_eq!(new_float_rect(&[area], 24).x, rect.x + 24);
    }
}
