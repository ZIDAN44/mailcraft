//! What's selected, taken whole: a long text and a sheet lay out only what's in view, so what's
//! selected out of it is laid out first, in the next frame when it wasn't in this one. (The menu's
//! Copy, and a selection told as made, took only the parts in view.)

use super::*;

/// What's to be done with the selection's text once all of it is laid out.
#[derive(Default)]
pub(super) struct Wanted {
    copy: bool,
    told: bool,
    /// Parts of the text aren't laid out (this frame), and the selection whose parts all are.
    pub(super) in_parts: bool,
    gathered: Option<(Mark, Mark)>,
}

impl Wanted {
    /// A frame starts.
    pub(super) fn begin(&mut self) {
        (self.in_parts, self.gathered) = (false, None);
    }
}

impl Doc {
    pub(super) fn copy(&mut self) {
        self.wanted.copy = true;
    }

    pub(super) fn tell(&mut self) {
        self.wanted.told = true;
    }

    /// The text comes in parts: whether all those selected are laid out this frame.
    pub(super) fn gathers(&mut self, ui: &Ui) -> bool {
        self.wanted.in_parts = true;
        let copying = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut)));
        if copying || self.wanted.copy || self.wanted.told {
            self.wanted.gathered = self.selection();
        }
        self.wanted.gathered.is_some()
    }

    /// The selection's text to the clipboard or told as made, when it was asked for: now, or the
    /// next frame, with all of it laid out.
    pub(super) fn hand_over(&mut self, ctx: &egui::Context, whole: Option<&str>) {
        if !self.wanted.copy && !self.wanted.told {
            return;
        }
        let selected = self.selection();
        let ready = !self.wanted.in_parts || (whole.is_some() && self.all()) || self.wanted.gathered == selected;
        if selected.is_some() && !ready {
            ctx.request_repaint();
            return;
        }
        let (copy, told) = (std::mem::take(&mut self.wanted.copy), std::mem::take(&mut self.wanted.told));
        if selected.is_none() {
            return;
        }
        let text = self.text(whole);
        if told && !text.is_empty() {
            ctx.send_cmd(egui::OutputCommand::TextSelectionSettled(text.clone()));
        }
        if copy {
            ctx.copy_text(mailcraft_engine::mime::rich::spaces_typed(&text));
        }
    }
}
