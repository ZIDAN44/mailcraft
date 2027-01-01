//! A message laid out on pages: its subject, its header, a line under them, then its text
//! (plain, formatted, or as it's laid out on screen), each piece placed where it's printed.

use super::{Align, Doc, Faces, MARGIN, MAX_PAGES, Placed, bidi, blocks, objects, rich, sheet, wrap};

/// The lowest a line of text goes on a page (under it: the page's number).
const BOTTOM: f32 = MARGIN + 20.0;

/// A message laid out.
pub(super) struct Laid {
    /// The text each page holds.
    pub(super) pages: Vec<Vec<Placed>>,
    /// What each page holds beside its text (a laid-out message's boxes, pictures and links).
    pub(super) extras: Vec<objects::Extra>,
    /// The line under the header: its page, and how high on it.
    pub(super) rule: (usize, f32),
}

/// Lay `doc` out under `title`.
pub(super) fn layout(doc: &Doc, title: &str, faces: &Faces<'_>) -> Laid {
    let paper = doc.paper.checked();
    let width = paper.width - 2.0 * MARGIN;
    // The highest a line goes on a page of this paper.
    let top = paper.height - MARGIN;
    let mut pages: Vec<Vec<Placed>> = vec![Vec::new()];
    let mut y = top;
    paragraph(faces, (&mut pages, top), &mut y, (1, 16.0, 21.0), (MARGIN, width), title);
    y -= 6.0;
    // A header line with a name: the name, then its value beside it, from the side the
    // document's own words read from; one without: its value across.
    let label_w =
        doc.header.iter().filter(|(k, _)| !k.is_empty()).map(|(k, _)| faces.get(1).text_width(&format!("{k}:"), 9.5)).fold(0.0f32, f32::max);
    let label_w = if label_w > 0.0 { label_w + 6.0 } else { 0.0 };
    for (k, v) in &doc.header {
        let room = if k.is_empty() { width } else { width - label_w };
        // The value as it reads, at the side the header starts from.
        let value_rtl = bidi::rtl(v);
        let at = |line: &str| if doc.rtl { MARGIN + room - faces.get(0).text_width(line, 9.5) } else { MARGIN + width - room };
        let lines = wrap(faces.get(0), v, 9.5, room);
        // (Measured as written: letters that join are shaped so.)
        for (i, written) in lines.into_iter().enumerate() {
            let line = bidi::visual(&written, value_rtl);
            if i == 0 && !k.is_empty() {
                let label = format!("{k}:");
                let label_x = if doc.rtl { MARGIN + width - faces.get(1).text_width(&label, 9.5) } else { MARGIN };
                let label = bidi::visual(&label, doc.rtl);
                let ok = place((&mut pages, top), &mut y, (1, 9.5, 13.0), label_x, label);
                if ok && let Some(p) = pages.last_mut() {
                    p.push(Placed { font: 0, size: 9.5, x: at(&written), y, text: line, ..Default::default() });
                }
            } else {
                place((&mut pages, top), &mut y, (0, 9.5, 13.0), at(&written), line);
            }
        }
    }
    if !doc.note.trim().is_empty() {
        y -= 3.0;
        paragraph(faces, (&mut pages, top), &mut y, (0, 9.0, 12.0), (MARGIN, width), doc.note.trim());
    }
    y -= 8.0;
    let rule = (pages.len().saturating_sub(1), y);
    y -= 6.0;
    let mut extras: Vec<objects::Extra> = Vec::new();
    let truncated = if !doc.blocks.is_empty() {
        laid_out(doc, faces, (width, top), &mut pages, &mut extras, &mut y)
    } else if doc.rich.is_empty() {
        // (The lines after one with no page left aren't placed.)
        doc.body
            .replace("\r\n", "\n")
            .split('\n')
            .any(|para| !paragraph(faces, (&mut pages, top), &mut y, (0, rich::SIZE, rich::LEAD), (MARGIN, width), para))
    } else {
        // A line of formatted pieces, on one baseline: from the right in a paragraph that reads so.
        let fitted = rich::lay(faces, &doc.rich, width, |lead, row, rich::Reads { rtl, .. }| {
            if !room_for((&mut pages, top), &mut y, lead) {
                return false;
            }
            y -= lead;
            let used = row.iter().map(|p| p.x + p.width).fold(0.0f32, f32::max);
            let shift = if rtl { (width - used).max(0.0) } else { 0.0 };
            if let Some(p) = pages.last_mut() {
                p.extend(row.into_iter().map(|piece| Placed { x: MARGIN + shift + piece.x, y, ..piece }));
            }
            true
        });
        !fitted
    };
    if truncated {
        let cut = if doc.cut.trim().is_empty() { "(The rest of the message didn't fit in this document.)" } else { doc.cut.trim() };
        paragraph(faces, (&mut pages, top), &mut y, (1, 11.0, 18.0), (MARGIN, width), cut);
    }
    Laid { pages, extras, rule }
}

/// A paragraph of plain text (`font`, size and the room a line takes) wrapped `width` wide from
/// `left`, under `*y`: from the right when it reads from the right, each line's letters in the
/// order they're drawn. False when a line found no page. `pages`: with the top of a new one.
fn paragraph(
    faces: &Faces<'_>,
    pages: (&mut Vec<Vec<Placed>>, f32),
    y: &mut f32,
    (font, size, lead): (usize, f32, f32),
    (left, width): (f32, f32),
    text: &str,
) -> bool {
    let rtl = bidi::rtl(text);
    for line in wrap(faces.get(font), text, size, width) {
        // Measured as written (letters that join are shaped so), drawn as read.
        let x = if rtl { left + width - faces.get(font).text_width(&line, size) } else { left };
        let line = bidi::visual(&line, rtl);
        if !place((&mut *pages.0, pages.1), y, (font, size, lead), x, line) {
            return false;
        }
    }
    true
}

/// A message as it's laid out on screen, from `*y` down (which moves to under it): laid out on
/// one long sheet, then cut into pages between its lines, each from `page_top` down. True when
/// it didn't all fit.
fn laid_out(
    doc: &Doc,
    faces: &Faces<'_>,
    (width, page_top): (f32, f32),
    pages: &mut Vec<Vec<Placed>>,
    extras: &mut Vec<objects::Extra>,
    y: &mut f32,
) -> bool {
    let mut ops = Vec::new();
    let mut down = 0.0f32;
    blocks::Lay { faces }.blocks(&doc.blocks, 0.0, width, Align::Left, &mut down, &mut ops, 0);
    let mut truncated = ops.len() >= blocks::MAX_OPS;
    let (tops, more) = sheet::cuts(&ops, *y - BOTTOM, page_top - BOTTOM, MAX_PAGES.saturating_sub(pages.len().saturating_sub(1)));
    truncated |= more;
    for (k, on_page) in sheet::pages(ops, &tops).into_iter().enumerate() {
        if k > 0 {
            pages.push(Vec::new());
        }
        let top = if k == 0 { *y } else { page_top };
        extras.resize_with(pages.len(), Default::default);
        let (Some(page), Some(extra)) = (pages.last_mut(), extras.last_mut()) else { break };
        let mut low = top;
        for op in on_page {
            match op {
                sheet::Op::Fill { x, y: from, w, h, color, radius } => {
                    extra.fills.push(objects::Fill { x: MARGIN + x, y: top - from - h, w, h, color, radius });
                }
                sheet::Op::Text { bottom, mut piece, .. } => {
                    piece.x += MARGIN;
                    piece.y = top - piece.y;
                    low = low.min(top - bottom);
                    page.push(piece);
                }
                sheet::Op::Image { x, y: from, w, h, index } => {
                    low = low.min(top - from - h);
                    if doc.pictures.get(index).is_some() {
                        extra.images.push(objects::Image { index, x: MARGIN + x, y: top - from - h, w, h });
                    }
                }
                sheet::Op::Link { x, y: from, w, h, url } => extra.links.push(objects::Link { x: MARGIN + x, y: top - from - h, w, h, url }),
            }
        }
        *y = low;
    }
    truncated
}

/// Room on the page under `*y` for a line `lead` tall: a new page when it doesn't fit above the
/// bottom of this one, its lines from `top` down (false when there are as many pages as are
/// written).
fn room_for((pages, top): (&mut Vec<Vec<Placed>>, f32), y: &mut f32, lead: f32) -> bool {
    if *y - lead < BOTTOM {
        if pages.len() >= MAX_PAGES {
            return false;
        }
        pages.push(Vec::new());
        *y = top;
    }
    true
}

/// A line of `text` placed under `*y` (which moves to it), on a new page when it doesn't fit
/// on this one; false when there's no page for it.
fn place((pages, top): (&mut Vec<Vec<Placed>>, f32), y: &mut f32, (font, size, lead): (usize, f32, f32), x: f32, text: String) -> bool {
    if !room_for((&mut *pages, top), y, lead) {
        return false;
    }
    *y -= lead;
    if let Some(p) = pages.last_mut() {
        p.push(Placed { font, size, x, y: *y, text, ..Default::default() });
    }
    true
}
