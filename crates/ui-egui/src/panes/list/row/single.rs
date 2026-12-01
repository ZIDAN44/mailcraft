//! A message's row in the single-line list (issue #345): each of its parts in its column, as the
//! header over the list lays them out.

use super::*;

/// The least room the subject keeps before a tag at its end is left out.
const SUBJECT_LEAST: f32 = 120.0;

impl MessageRow<'_> {
    /// The checkbox in the checkboxes' column (issue #358): ticked while the message is selected;
    /// a click ticks it in or out of the selection, as Ctrl+click does, and opens nothing. Whether
    /// it was clicked.
    pub(super) fn checkbox(&self, ui: &mut Ui, acts: &mut Vec<Action>) -> bool {
        let Some((x0, x1)) = self.span(ListColumn::Select) else { return false };
        let at = self.mr.pos(egui::pos2((x0 + x1) / 2.0, self.line1 + 8.0));
        let room = ui.spacing().icon_width + 6.0;
        let resp = ui.interact(Rect::from_center_size(at, vec2(room, room)), self.id.with("select"), Sense::click());
        columns::paint_check(ui, at, &resp, Some(self.selected));
        let name = tl!("Select this message");
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, self.selected, name));
        if resp.clicked() {
            acts.push(Action::Run("list.select", json!({"key": self.m.key.to_id(), "add": true})));
        }
        resp.clicked()
    }

    /// Each column's part of the row: the sender, the time, the size, the importance, the clip,
    /// the categories and the flag; the folder of a search's result and the External tag at the
    /// end of the subject's column. Where the subject's line ends (its markers, and its buttons
    /// under the pointer, go before it).
    pub(super) fn columns(&self, ui: &mut Ui, p: &egui::Painter, cols: &Columns) -> f32 {
        let (s, t, m, mr, line1) = (self.s, self.t, self.m, self.mr, self.line1);
        let caption = theme::regular(crate::sizes::CAPTION);
        // A text from its column's start, cut short to its width.
        let text_in = |text: &str, (x0, x1): (f32, f32), color: Color32| {
            let g = widgets::one_line(ui, text, caption.clone(), color, x1 - x0);
            p.galley(egui::pos2(mr.start(x0, g.size().x), line1 + 1.0), g, color);
        };
        // Quiet, read or not (the bar and the sender say unread).
        if let Some(span) = self.span(ListColumn::Received) {
            text_in(&crate::i18n::date(&dates::list_time(m.when(), &s.clock)), span, t.dim);
        }
        // Nothing where the server didn't say (Microsoft 365's mail has no size to ask for).
        if let Some(span) = self.span(ListColumn::Size).filter(|_| m.size > 0) {
            text_in(&widgets::human_bytes(u64::from(m.size)), span, t.dim);
        }
        let middle = |(x0, x1): (f32, f32)| (x0 + x1) / 2.0;
        let icon_at = |x: f32, icon: Icon, color: Color32| {
            icons::paint(p, mr.rect(Rect::from_center_size(egui::pos2(x, line1 + 8.0), vec2(14.0, 14.0))), icon, color);
        };
        if let Some(span) = self.span(ListColumn::Importance).filter(|_| m.importance != 0) {
            self.importance_mark(p, middle(span));
        }
        if let Some(span) = self.span(ListColumn::Attachment).filter(|_| m.has_attachments) {
            icon_at(middle(span), Icon::Attach, t.dim);
        }
        if let (Some(span), Some((icon, color))) = (self.span(ListColumn::Flag), self.flag_mark()) {
            icon_at(middle(span), icon, color);
        }
        // By name when asked, as many as the column has room for; else a coloured dot each.
        if let Some(span) = self.span(ListColumn::Categories).filter(|_| s.prefs.category_names) {
            self.category_labels(p, span, line1, false);
        } else if let Some((x0, x1)) = self.span(ListColumn::Categories) {
            let room = ((x1 - x0) / columns::CATEGORY_DOT).floor().max(0.0) as usize;
            for (i, c) in s.categories_of(m).into_iter().take(room.min(4)).enumerate() {
                let x = x0 + columns::CATEGORY_DOT * i as f32 + 6.5;
                p.circle_filled(mr.pos(egui::pos2(x, line1 + 8.0)), 5.0, theme::category_color(c.color, t.dark));
            }
        }
        // The subject's column (the sender's, with the subject hidden) ends with the tags.
        let (flex_x, mut end) = self.span(cols.flex).unwrap_or((self.x, self.right));
        let fits = |end: f32, w: f32| end - w - 10.0 - flex_x >= SUBJECT_LEAST;
        // A search over several folders: each result says where it is.
        if let Some(f) = s.folder(&m.key.account, &m.key.folder).filter(|_| self.several_folders) {
            let name: String = crate::i18n::folder(f).chars().take(24).collect();
            let fg = p.layout_no_wrap(name, caption.clone(), t.faint);
            let fw = fg.size().x;
            if fits(end, fw) {
                p.galley(egui::pos2(mr.start(end - fw, fw), line1 + 2.0), fg, t.faint);
                end -= fw + 10.0;
            }
        }
        // From outside the organisation: a small tag.
        if self.marks.external {
            let eg = p.layout_no_wrap(tl!("External").to_string(), caption.clone(), t.dim);
            let ew = eg.size().x + 10.0;
            if fits(end, ew) {
                let er = mr.rect(Rect::from_min_size(egui::pos2(end - ew, line1), vec2(ew, 17.0)));
                p.rect_stroke(er, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                p.galley(er.center() - eg.size() / 2.0, eg, t.dim);
                end -= ew + 10.0;
            }
        }
        // The sender in its column; with the subject hidden, in the subject's room, with it.
        if cols.flex != ListColumn::From
            && let Some((x0, x1)) = self.span(ListColumn::From)
        {
            self.who(ui, p, x0, x1);
        }
        end
    }
}
