//! A long conversation's list in the reading pane, its middle folded into a row that says how
//! many more there are (issue #412): twenty replies filled the pane, the message opened far below
//! them. The first message and the last few stay, and so do the one open and the unread ones.

use std::collections::HashSet;

use super::*;

/// How many of the newest messages always show.
const NEWEST: usize = 3;

/// A row of the list: a message (its place among them), or how many are folded there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Message(usize),
    More(usize),
}

/// The rows to draw, and whether a conversation that folds is shown whole (Show fewer is offered).
pub(super) struct Folded {
    pub(super) lines: Vec<Line>,
    pub(super) unfolded: bool,
}

/// The conversation listed last, for as long as it is.
#[derive(Clone, Default)]
struct Listed {
    /// Its messages, to know it by as messages come and go.
    members: HashSet<MessageKey>,
    /// Those shown for being unread or open: one read meanwhile stays, so the rows don't move
    /// from under the pointer as the unread ones are clicked through.
    kept: HashSet<MessageKey>,
    /// Shown whole.
    all: bool,
}

fn id() -> egui::Id {
    egui::Id::unique("conversation-folding")
}

/// Show the conversation listed whole, or folded again.
pub(super) fn unfold(ui: &Ui, all: bool) {
    ui.data_mut(|d| d.get_temp_mut_or_default::<Listed>(id()).all = all);
    ui.ctx().request_repaint();
}

/// What to draw of `rows` (the oldest first; `true` for one from Sent Items) with `open` open.
pub(super) fn lines(ui: &Ui, rows: &[(&Summary, bool)], open: &MessageKey) -> Folded {
    ui.data_mut(|d| {
        let listed = d.get_temp_mut_or_default::<Listed>(id());
        if !rows.iter().any(|(m, _)| listed.members.contains(&m.key)) {
            *listed = Listed::default();
        }
        if listed.members.len() != rows.len() || !rows.iter().all(|(m, _)| listed.members.contains(&m.key)) {
            listed.members = rows.iter().map(|(m, _)| m.key.clone()).collect();
        }
        for (m, sent) in rows {
            if (m.key == *open || !m.flags.seen && !sent) && !listed.kept.contains(&m.key) {
                listed.kept.insert(m.key.clone());
            }
        }
        let lines = fold(rows.len(), |i| rows.get(i).is_some_and(|(m, _)| listed.kept.contains(&m.key)));
        let folds = lines.iter().any(|l| matches!(l, Line::More(_)));
        if folds && listed.all {
            return Folded { lines: (0..rows.len()).map(Line::Message).collect(), unfolded: true };
        }
        Folded { lines, unfolded: false }
    })
}

/// `n` messages with the first, the [`NEWEST`] and those `kept` shown, the rest folded where they
/// are. One alone is shown: its row takes no more room than the one saying so.
fn fold(n: usize, kept: impl Fn(usize) -> bool) -> Vec<Line> {
    let shown = |i: usize| i == 0 || i.saturating_add(NEWEST) >= n || kept(i);
    let mut lines = Vec::new();
    let mut i = 0;
    while i < n {
        let run = (i..n).take_while(|&j| !shown(j)).count();
        lines.push(if run > 1 { Line::More(run) } else { Line::Message(i) });
        i += run.max(1);
    }
    lines
}

/// The row standing for `n` folded messages; a click shows them all.
pub(super) fn more_row(ui: &mut Ui, t: &Tokens, n: usize) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let label = tf!("{n} more", n = n);
    widgets::named(ui, &resp, &label, true, None);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, f32::from(crate::sizes::CONTROL_RADIUS), t.hover_row);
    }
    let m = crate::bidi::Mirror::new(rect);
    let icon = m.rect(Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), vec2(12.0, 12.0)));
    icons::paint(ui.painter(), icon, Icon::ChevronDown, t.dim);
    let words = widgets::one_line(ui, &label, theme::regular(crate::sizes::CAPTION), t.dim, rect.width() - 34.0);
    ui.painter().galley(egui::pos2(m.start(rect.left() + 26.0, words.size().x), rect.center().y - words.size().y / 2.0), words, t.dim);
    resp.on_hover_text(tl!("Show all"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_folds_and_one_alone_doesnt() {
        use Line::{Message as M, More};
        let none = |_: usize| false;
        assert!(fold(0, none).is_empty());
        assert_eq!(fold(5, none), [M(0), M(1), M(2), M(3), M(4)], "one between: shown");
        assert_eq!(fold(6, none), [M(0), More(2), M(3), M(4), M(5)]);
        assert_eq!(fold(20, none), [M(0), More(16), M(17), M(18), M(19)]);
        assert_eq!(fold(20, |i| i == 9), [M(0), More(8), M(9), More(7), M(17), M(18), M(19)]);
        assert_eq!(fold(7, |i| i == 2), [M(0), M(1), M(2), M(3), M(4), M(5), M(6)], "one each side: shown");
    }
}
