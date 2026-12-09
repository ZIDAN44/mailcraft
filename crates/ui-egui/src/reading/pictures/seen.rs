//! What each window showed in its last pass (issue #287). The work for what's shown is let go of
//! once nothing shows it; a window of its own is drawn in a pass of its own, and what it shows
//! stays shown between its passes: the main window's passes, which don't draw it, let go of none
//! of it, nor do its passes of what the main window shows.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// What each window asked for in its last pass.
pub(crate) struct Seen<K> {
    by: HashMap<egui::ViewportId, HashSet<K>>,
}

impl<K> Default for Seen<K> {
    fn default() -> Self {
        Seen { by: HashMap::new() }
    }
}

impl<K: Eq + Hash> Seen<K> {
    /// The pass of `ctx`'s window ended, having asked for `touched`; windows closed since are
    /// forgotten.
    pub(crate) fn pass_ended(&mut self, ctx: &egui::Context, touched: HashSet<K>) {
        let here = ctx.viewport_id();
        let open: Vec<egui::ViewportId> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
        self.by.retain(|v, _| *v == here || open.contains(v));
        self.by.insert(here, touched);
    }

    /// Whether a window shows `k`.
    pub(crate) fn contains(&self, k: &K) -> bool {
        self.by.values().any(|s| s.contains(k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window's pass lets go of nothing another window showed in its last pass; a window that
    /// closed shows nothing.
    #[test]
    fn what_another_window_shows_stays_shown() {
        let ctx = egui::Context::default();
        let window = egui::ViewportId::from_hash_of("window");
        let pass = |viewport: egui::ViewportId, open: &[egui::ViewportId], seen: &mut Seen<u32>, touched: &[u32]| {
            let mut input = egui::RawInput { viewport_id: viewport, ..Default::default() };
            for v in open {
                input.viewports.insert(*v, egui::ViewportInfo::default());
            }
            let mut out = ctx.run_ui(input, |ui| seen.pass_ended(ui.ctx(), touched.iter().copied().collect()));
            // No renderer here: the texture uploads are dropped deliberately.
            out.textures_delta.clear();
        };
        let mut seen = Seen::default();
        let both = [egui::ViewportId::ROOT, window];
        pass(egui::ViewportId::ROOT, &both, &mut seen, &[1]);
        pass(window, &both, &mut seen, &[2]);
        assert!(seen.contains(&1) && seen.contains(&2));
        pass(egui::ViewportId::ROOT, &both, &mut seen, &[3]);
        assert!(!seen.contains(&1) && seen.contains(&2) && seen.contains(&3), "the window's still shown");
        pass(egui::ViewportId::ROOT, &[egui::ViewportId::ROOT], &mut seen, &[3]);
        assert!(!seen.contains(&2), "closed");
    }
}
