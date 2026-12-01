//! A message's categories by name (Show category names in the list): a small label each, its
//! name on a pale ground of the category's colour inside a line of it, as many as there's room
//! for and a "+N" for the rest.

use super::*;

/// A label's height, its text's room on each side and between two labels.
const LABEL_H: f32 = 17.0;
const LABEL_PAD: f32 = 5.0;
const LABEL_GAP: f32 = 4.0;
/// The most a name takes before it's cut short with "…".
const NAME_MOST: f32 = 96.0;

impl MessageRow<'_> {
    /// The categories' labels in `(x0, x1)`, their tops at `y`: from `x1` back when `from_end`
    /// (the end of the subject's line), else from `x0` on (the single-line list's column). How
    /// wide they are together; nothing drawn when not even one fits.
    pub(super) fn category_labels(&self, p: &egui::Painter, (x0, x1): (f32, f32), y: f32, from_end: bool) -> f32 {
        let (t, mr) = (self.t, self.mr);
        let font = theme::regular(crate::sizes::CAPTION);
        let named: Vec<(std::sync::Arc<egui::Galley>, Color32)> = self
            .s
            .categories_of(self.m)
            .into_iter()
            .map(|c| (cut(p, crate::i18n::category(&c.name), font.clone(), t.text, NAME_MOST), theme::category_color(c.color, t.dark)))
            .collect();
        let more_label = |n: usize| cut(p, &format!("+{n}"), font.clone(), t.dim, NAME_MOST);
        let width = |g: &egui::Galley| g.size().x + 2.0 * LABEL_PAD;
        // As many as fit, the first first; the rest counted in a "+N" that fits with them.
        let room = (x1 - x0).max(0.0);
        let mut shown = named.len();
        let more = loop {
            let left_out = named.len() - shown;
            let more = (left_out > 0).then(|| more_label(left_out));
            let w: f32 =
                named.iter().take(shown).map(|(g, _)| width(g) + LABEL_GAP).sum::<f32>() + more.as_ref().map_or(0.0, |g| width(g) + LABEL_GAP);
            if w - LABEL_GAP <= room || shown == 0 {
                break more.filter(|g| width(g) <= room);
            }
            shown -= 1;
        };
        let mut labels: Vec<(std::sync::Arc<egui::Galley>, Option<Color32>)> = named.into_iter().take(shown).map(|(g, c)| (g, Some(c))).collect();
        labels.extend(more.map(|g| (g, None)));
        let total = labels.iter().map(|(g, _)| width(g) + LABEL_GAP).sum::<f32>() - LABEL_GAP;
        if labels.is_empty() {
            return 0.0;
        }
        let mut x = if from_end { x1 - total } else { x0 };
        for (g, color) in labels {
            let w = width(&g);
            let r = mr.rect(Rect::from_min_size(egui::pos2(x, y), vec2(w, LABEL_H)));
            let radius = f32::from(crate::sizes::CONTROL_RADIUS);
            // A category's: its name on a pale ground of its colour, in a line of it; the
            // "+N", quiet.
            let (fill, line, text) = match color {
                Some(c) => (crate::motion::mix(t.surface, c, if t.dark { 0.28 } else { 0.16 }), c, t.text),
                None => (Color32::TRANSPARENT, t.border, t.dim),
            };
            p.rect_filled(r, radius, fill);
            p.rect_stroke(r, radius, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
            let gw = g.size().x;
            p.galley(egui::pos2(mr.start(x + LABEL_PAD, gw), r.center().y - g.size().y / 2.0), g, text);
            x += w + LABEL_GAP;
        }
        total
    }

    /// A tagged message's ground, when asked to tint them: a pale wash of its first category's
    /// colour, lighter than the selection.
    pub(super) fn category_tint(&self) -> Option<Color32> {
        let (s, t) = (self.s, self.t);
        if !s.prefs.category_tint {
            return None;
        }
        let c = s.categories_of(self.m).into_iter().next()?;
        Some(crate::motion::mix(t.surface, theme::category_color(c.color, t.dark), if t.dark { 0.22 } else { 0.12 }))
    }
}

/// `text` on one line, cut short with "…" past `most` points.
fn cut(p: &egui::Painter, text: &str, font: egui::FontId, color: Color32, most: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: most.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}
