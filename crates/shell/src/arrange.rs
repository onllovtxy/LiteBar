//! The settings preview uses equal-width slots, independent of monitor scale and scroll.
//! Only the drop changes the saved order. Escape and lost capture leave it intact.
use crate::app::{App, Tick};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::layout::move_item;
use std::time::Instant;

#[derive(Default)]
pub struct Preview {
    selected: Option<Island>,
    held: Option<f32>,
    // Positions when the last motion began, measured in slots.
    start: Option<(Instant, Vec<(Island, f32)>)>,
}

impl Preview {
    pub fn selected(&self, order: &[Island]) -> Island {
        self.selected.filter(|i| order.contains(i)).or_else(|| order.iter().copied().find(|i| *i == Island::Status)).or_else(|| order.first().copied()).unwrap_or(Island::Status)
    }

    pub fn dragging(&self) -> bool {
        self.held.is_some()
    }

    fn order(&self, saved: &[Island]) -> Vec<Island> {
        let mut order = saved.to_vec();
        if let (Some(x), Some(index)) = (self.held, saved.iter().position(|i| Some(*i) == self.selected)) {
            move_item(&mut order, index, x.round() as usize);
        }
        order
    }

    fn progress(&self) -> f32 {
        self.start.as_ref().map_or(1.0, |(time, _)| (time.elapsed().as_secs_f32() / 0.155).min(1.0))
    }

    pub fn positions(&self, order: &[Island]) -> Vec<(Island, f32)> {
        let remaining = (1.0 - self.progress()).powi(3);
        self.order(order)
            .into_iter()
            .enumerate()
            .map(|(index, island)| {
                let end = index as f32;
                if let Some(x) = self.held.filter(|_| Some(island) == self.selected) {
                    return (island, x);
                }
                let from = self.start.as_ref().and_then(|(_, v)| v.iter().find(|(i, _)| *i == island));
                (island, end + (from.map_or(end, |p| p.1) - end) * remaining)
            })
            .collect()
    }

    fn begin(&mut self, saved: &[Island], animate: bool) {
        self.start = animate.then(|| (Instant::now(), self.positions(saved)));
    }

    fn drag(&mut self, saved: &[Island], x: f32, animate: bool) {
        let x = x.clamp(0.0, saved.len().saturating_sub(1) as f32);
        if self.held.is_some_and(|old| old.round() != x.round()) {
            self.begin(saved, animate);
        }
        self.held = Some(x);
    }
}

impl App {
    pub fn preview_frame(&mut self) {
        self.dirty |= topic::ARRANGE;
        if self.st.preview.progress() < 1.0 {
            self.after(Tick::Arrange, 15);
        } else {
            self.st.preview.start = None;
        }
    }

    pub fn select_island(&mut self, i: Island) {
        self.st.preview.selected = Some(i);
        self.dirty |= topic::ARRANGE;
    }

    pub fn drag_preview(&mut self, x: f32) {
        self.st.preview.drag(&self.st.cfg.bar.order, x, !self.motion.reduced);
        self.preview_frame();
    }

    pub fn drop_preview(&mut self, commit: bool) {
        let preview = &mut self.st.preview;
        let order = preview.order(&self.st.cfg.bar.order);
        preview.begin(&self.st.cfg.bar.order, !self.motion.reduced);
        preview.held = None;
        if commit {
            self.set(|c| c.bar.order = order);
        }
        self.preview_frame();
    }

    pub fn move_selected(&mut self, step: isize) {
        let order = &self.st.cfg.bar.order;
        let selected = self.st.preview.selected(order);
        let Some(index) = order.iter().position(|i| *i == selected) else { return };
        let Some(to) = index.checked_add_signed(step).filter(|n| *n < order.len()) else { return };
        self.st.preview.begin(order, !self.motion.reduced);
        self.set(|c| move_item(&mut c.bar.order, index, to));
        self.preview_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Island::*;

    #[test]
    fn dragging_moves_even_fixed_islands_without_editing_the_source() {
        let saved = [Status, Pill, Apps, Network];
        let mut p = Preview { selected: Some(Pill), ..Default::default() };
        p.drag(&saved, 1.49, false);
        assert_eq!(p.order(&saved), saved);
        p.drag(&saved, 1.51, false);
        assert_eq!(p.order(&saved), [Status, Apps, Pill, Network]);
        p.drag(&saved, 99.0, false);
        assert_eq!(p.order(&saved), [Status, Apps, Network, Pill]);
        p.drag(&saved, -99.0, false);
        assert_eq!(p.positions(&saved), [(Pill, 0.), (Status, 1.), (Apps, 2.), (Network, 3.)]);
        p.held = None;
        assert_eq!(p.order(&saved), saved);
    }

    #[test]
    fn disabled_selection_falls_back_to_status() {
        let p = Preview { selected: Some(Cpu), ..Default::default() };
        assert_eq!(p.selected(&[Pill, Apps, Status]), Status);
        assert_eq!(p.selected(&[Apps, Pill]), Apps);
    }
}
