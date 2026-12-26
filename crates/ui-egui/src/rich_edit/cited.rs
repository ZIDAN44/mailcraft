//! The original quoted in a reply (issue #572): the line at its left, and Enter in it, which
//! makes room for one's own words between its paragraphs, as other mail programs do.

use super::*;

/// How far left of the text the line is.
pub(crate) const ROOM: f32 = 12.0;

/// Enter with the cursor in a quoted paragraph (or something in one selected, which goes): a line of one's own there, the cursor in it, the
/// paragraph parted around it where the cursor stood in its middle.
pub(super) fn enter(ed: &mut Editor, c: &mut Compose, ctx: &egui::Context) {
    let chosen = ed.sel.start.min(ed.sel.end)..ed.sel.start.max(ed.sel.end);
    let at = chosen.start;
    if !chosen.is_empty() {
        replace(ed, c, chosen, "", Style::default());
    }
    let (line, start, empty) = line_at(&c.body, at);
    let ends = c.body.chars().nth(at).is_none_or(|ch| ch == '\n');
    let (breaks, own, cursor) = match (empty, at == start, ends) {
        (true, ..) => ("", line, at),
        (_, true, _) => ("\n", line, at),
        (_, _, true) => ("\n", line + 1, at + 1),
        _ => ("\n\n", line + 1, at + 1),
    };
    replace(ed, c, at..at, breaks, Style::default());
    if let Some(p) = c.styles.paras.get_mut(own) {
        *p = rich::Para::default();
    }
    // Not in the original's colours or size.
    ed.typing = Some(Style::default());
    ed.sel = cursor..cursor;
    set_selection(ctx, body_id(c), cursor..cursor);
}

/// The line at the left of what's quoted in a message sent as plain text, where each of those
/// lines goes with `> ` before it.
pub(super) fn beside(ui: &Ui, t: &Tokens, c: &Compose, g: &egui::Galley, origin: egui::Pos2) {
    if !c.styles.has_quoted() {
        return;
    }
    let mut carets = carets::Carets::new(g);
    let (mut own, mut quoted): (Vec<egui::Rangef>, Option<egui::Rangef>) = (Vec::new(), None);
    let mut i = 0usize;
    for (n, text) in c.body.split('\n').enumerate() {
        let len = text.chars().count();
        let top = carets.at(i).top();
        let rows = egui::Rangef::new(origin.y + top, origin.y + carets.at(i + len).bottom());
        if c.styles.para(n).quote {
            quoted = Some(quoted.map_or(rows, |q| egui::Rangef::new(q.min, rows.max)));
        } else if quoted.is_some() {
            own.push(rows);
        }
        i += len + 1;
    }
    if let Some(q) = quoted {
        line(ui, t, origin.x - ROOM / 2.0, q.min, q.max, &own);
    }
}

/// The line at the left of what's quoted, from `top` to `bottom`, but beside `own` (in order).
pub(crate) fn line(ui: &Ui, t: &Tokens, x: f32, top: f32, bottom: f32, own: &[egui::Rangef]) {
    let stroke = Stroke::new(2.0, t.faint);
    let mut from = top;
    let end = egui::Rangef::new(bottom, bottom);
    for gap in own.iter().chain(std::iter::once(&end)) {
        if gap.min - from > 1.0 {
            ui.painter().line_segment([egui::pos2(x, from), egui::pos2(x, gap.min)], stroke);
        }
        from = from.max(gap.max);
    }
}
