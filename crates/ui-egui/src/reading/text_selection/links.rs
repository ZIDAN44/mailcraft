//! Links inside a run: a plain message is one run of text, and so is a right-to-left line, with
//! links anywhere in it. Each is a control of its own over its letters, so the text is still
//! laid out, selected and copied as one.

use super::*;

/// The `links` (bytes of the run's text, in order, none over another) of `run`, the run drawn
/// last: a response for each, in place of the run's where it's written. `color` is the
/// underline's, shown on hover or with the keyboard on it (a click is the caller's).
pub(crate) fn links(st: &mut UiState, ui: &Ui, run: &Response, links: &[Range<usize>], color: Color32) -> Vec<Option<Response>> {
    let Some((_, d)) = &mut st.text_selection.cur else { return Vec::new() };
    let Some((galley, pos)) = d.runs.last().filter(|r| r.response.id == run.id).map(|r| (r.galley.clone(), r.pos)) else { return Vec::new() };
    let drag = if ui.input(|i| i.has_touch_screen()) { Sense::hover() } else { Sense::DRAG };
    let mut out = Vec::with_capacity(links.len());
    for (k, (rects, link)) in places(&galley, links).into_iter().zip(links).enumerate() {
        let mut whole: Option<Response> = None;
        for (n, rect) in rects.iter().enumerate() {
            // Wrapped to another row, it's still one stop for Tab.
            let click = if n == 0 { Sense::click() } else { Sense::CLICK };
            let r = ui.interact(rect.translate(pos.to_vec2()), run.id.with(("link", k, n)), click | drag);
            whole = Some(match whole {
                Some(w) => w | r,
                None => r,
            });
        }
        if let Some(r) = &whole {
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, ui.is_enabled(), galley.text().get(link.clone()).unwrap_or_default()));
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if r.hovered() || r.has_focus() {
                for rect in &rects {
                    let rect = rect.translate(pos.to_vec2());
                    ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, color));
                }
            }
            d.links.push(r.clone());
        }
        out.push(whole);
    }
    out
}

/// Where each of `links` (bytes of the galley's text, in order) is, a rectangle for each row it's
/// on (more where the direction turns inside it).
fn places(galley: &Galley, links: &[Range<usize>]) -> Vec<Vec<Rect>> {
    let text = galley.text();
    let (mut byte, mut char) = (0, 0);
    let mut char_at = |to: usize| {
        char += text.get(byte..to).map_or(0, |t| t.chars().count());
        byte = to;
        char
    };
    let chars: Vec<Range<usize>> = links.iter().map(|l| char_at(l.start)..char_at(l.end)).collect();
    let mut out = vec![Vec::new(); links.len()];
    let (mut start, mut first) = (0usize, 0usize);
    for row in &galley.rows {
        let len = row.glyphs.len();
        while chars.get(first).is_some_and(|c| c.end <= start) {
            first += 1;
        }
        for (c, rects) in chars.iter().zip(&mut out).skip(first).take_while(|(c, _)| c.start < start + len) {
            let on_row = CharIndex(c.start.saturating_sub(start))..CharIndex((c.end - start).min(len));
            let xs = row.x_ranges(on_row);
            rects.extend(xs.into_iter().filter(|x| x.span() > 0.0).map(|x| Rect::from_x_y_ranges(x, 0.0..=row.size.y).translate(row.pos.to_vec2())));
        }
        start += row.char_count_including_newline().0;
    }
    out
}
