//! Page order: documents shown in a floating window sit after every strip page, as in the original, and only once their
//! native window exists. A failed float therefore never reorders the strip, and docking back returns a page to the end of the strip.
use crate::application::{Application, Page};
use gpui_kit::Context;

/// The stable partition of `floated` flags: strip indices first, then floating ones, each keeping their order.
fn partition(floated: &[bool]) -> Vec<usize> {
    let strip = floated.iter().enumerate().filter(|(_, floated)| !**floated).map(|(index, _)| index);
    let floating = floated.iter().enumerate().filter(|(_, floated)| **floated).map(|(index, _)| index);
    strip.chain(floating).collect()
}

impl Application {
    /// Move committed floating documents' pages to the end, keeping the active page by identity. No-op when already ordered.
    pub(in crate::application) fn layout_order(&mut self, cx: &Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let committed: Vec<u64> = bench.read(cx).floats().into_iter().map(|(id, _)| id).collect();
        let flags: Vec<bool> = self.pages.iter().map(|page| Self::page_id(page, cx).is_some_and(|id| committed.contains(&id))).collect();
        let order = partition(&flags);
        if order.iter().enumerate().all(|(slot, &index)| slot == index) {
            return;
        }
        let active = order.iter().position(|&index| index == self.active).unwrap_or(self.active);
        let mut pages: Vec<Option<Page>> = std::mem::take(&mut self.pages).into_iter().map(Some).collect();
        self.pages = order.iter().filter_map(|&index| pages.get_mut(index).and_then(Option::take)).collect();
        self.active = active;
    }
}

#[cfg(test)]
mod tests {
    use super::partition;

    #[test]
    fn floating_pages_follow_the_strip_and_keep_their_order() {
        assert_eq!(partition(&[true, false, true, false, false]), [1, 3, 4, 0, 2]);
        assert_eq!(partition(&[false, false]), [0, 1]);
        assert_eq!(partition(&[]), Vec::<usize>::new());
    }
}
