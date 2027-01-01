//! A line laid out whole, all its text in one run: one with right-to-left words, which egui puts
//! in order, one that's justified (#607), whose rows are filled by widening their spaces, and one
//! that's centred or at the right and wraps, each of whose rows is.
//! (egui's own `justify` parts the letters as well: a long address alone on its row was spread
//! across it, where a browser leaves it.)

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Weak};

use egui::Galley;
use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};
use mailcraft_engine::parted;

use super::*;

/// A picture in a line laid out whole: which of its spans, and how big.
pub(super) struct Boxed {
    span: usize,
    size: egui::Vec2,
}

/// The size of the spaces a row ends with, where it's filled: next to no room, at its edge.
const ENDING: f32 = 1.0;
/// Lines kept as they were arranged before those no longer shown are looked for.
const KEPT: usize = 1024;

/// How the lines laid out whole were arranged ([`arranged`]), by how they flow: worked out once,
/// not in each frame. A line that flows otherwise (another width, a font come) is another.
#[derive(Default)]
pub(crate) struct Filled {
    lines: HashMap<(usize, bool), Arrangement>,
    /// As many as there may be before the next look for those no longer shown.
    most: usize,
}

/// The line as it flows, kept for its address to stay its own; and how it's arranged, when not so.
type Arrangement = (Weak<Galley>, Option<Arc<LayoutJob>>);

impl Filled {
    fn keep(&mut self, key: (usize, bool), line: Arrangement) {
        if self.lines.len() >= self.most.max(KEPT) {
            // egui lets go of what it didn't draw in the last frame. All of a long letter's lines
            // stay, however many.
            self.lines.retain(|_, (flowing, _)| flowing.strong_count() > 0);
            self.most = self.lines.len() * 2;
        }
        self.lines.insert(key, line);
    }
}

/// What a line laid out whole has beside its words.
#[derive(Default)]
struct Of {
    /// Its rows that wrap are filled.
    justified: bool,
    /// The bytes of its text that stand for pictures, in order.
    pictures: Vec<usize>,
    /// Its raised text, in order, and how tall a row of the text it's raised beside is.
    raised: Vec<(Range<usize>, f32)>,
}

/// `job` laid out `width` wide, its rows filled and its raised text beside its words; `None` when
/// that's how it flows.
fn whole(kept: &mut Filled, ui: &Ui, job: &LayoutJob, of: &Of, width: f32) -> Option<Arc<Galley>> {
    if !of.justified && of.raised.is_empty() {
        return None;
    }
    let mut flowing = job.clone();
    flowing.wrap.max_width = width;
    let flowing = ui.fonts_mut(|f| f.layout_job(flowing));
    let key = (Arc::as_ptr(&flowing).addr(), of.justified);
    let job = match kept.lines.get(&key) {
        Some((_, job)) => job.clone(),
        None => {
            let job = arranged(ui, job, &flowing, of, width).map(Arc::new);
            kept.keep(key, (Arc::downgrade(&flowing), job.clone()));
            job
        }
    };
    job.map(|job| ui.fonts_mut(|f| f.layout_job(LayoutJob::clone(&job))))
}

/// `job`, which flows as `flowing`, with each row that wraps as wide as `width`, its spaces
/// widened alike, and with its raised text beside its words in a row a picture makes tall (egui
/// raises it to the top of the row); `None` when there's nothing to change. Its rows end where
/// they did.
fn arranged(ui: &Ui, job: &LayoutJob, flowing: &Galley, of: &Of, width: f32) -> Option<LayoutJob> {
    let filling = of.justified && flowing.rows.len() > 1;
    if !filling && of.raised.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = job.text.char_indices().collect();
    // Spaces that widen: not those a picture's in the place of.
    let mut space: Vec<bool> = chars.iter().map(|(_, c)| c.is_whitespace()).collect();
    for p in &of.pictures {
        if let Some(s) = chars.binary_search_by_key(p, |(b, _)| *b).ok().and_then(|i| space.get_mut(i)) {
            *s = false;
        }
    }
    let is_space = |i: usize| space.get(i).copied().unwrap_or(false);
    // Those a row may end with for no room: not the ones that don't break, a form's blank among
    // them (`&nbsp;`s with a background).
    let goes = |i: usize| is_space(i) && !matches!(chars.get(i), Some((_, '\u{a0}' | '\u{202f}')));
    // Each row's end, and how tall it is. Filled, a row takes more than the width with what it
    // ends with and what rounding adds: it's given plenty, and the next one starts further off.
    let mut rows: Vec<(usize, f32)> = Vec::with_capacity(flowing.rows.len());
    let most = width * 2.0 + 64.0;
    // The room before some letters, and where the spaces a row ends with are.
    let mut room = vec![0.0f32; chars.len()];
    let mut ending = vec![false; chars.len()];
    let mut from = 0;
    for (n, row) in flowing.rows.iter().enumerate() {
        let next = from + row.glyphs.len() + usize::from(row.ends_with_newline);
        if filling && n + 1 < flowing.rows.len() && !row.ends_with_newline {
            let (mut start, mut end) = (from, next);
            while end > start && goes(end - 1) {
                end -= 1;
            }
            let words = start < end;
            // egui leaves the spaces a right-to-left row begins with outside it.
            while row.rtl_paragraph && start < end && is_space(start) {
                start += 1;
            }
            let kept = row.glyphs.iter().skip(start - from).take(end - start);
            let (left, right) = kept.fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.pos.x), r.max(g.max_x())));
            let between = |i: usize| chars.get(i - 1).zip(chars.get(i)).is_some_and(|((_, a), (_, b))| parted(*a, *b));
            let gaps: Vec<usize> = (start + 1..end).filter(|i| is_space(i - 1) || between(*i)).collect();
            let each = (width - (right - left)) / gaps.len().max(1) as f32;
            for i in gaps {
                if let Some(r) = room.get_mut(i) {
                    *r = each.max(0.0);
                }
            }
            if words {
                ending.iter_mut().take(next).skip(end).for_each(|e| *e = true);
            }
            // (A row's room before its first letter isn't kept.)
            if let Some(r) = room.get_mut(next) {
                *r = most;
            }
        }
        from = next;
        rows.push((next, row.height()));
    }
    let mut lowered = false;
    let (mut row, mut raise) = (0, 0);
    let mut sections: Vec<LayoutSection> = Vec::with_capacity(job.sections.len() + chars.len() / 4);
    for section in &job.sections {
        let (from, to) = (section.byte_range.start.0, section.byte_range.end.0);
        let first = chars.partition_point(|(b, _)| *b < from);
        for (i, (b, _)) in chars.iter().enumerate().skip(first).take_while(|(_, (b, _))| *b < to) {
            let (extra, last) = (room.get(i).copied().unwrap_or(0.0), ending.get(i).copied().unwrap_or(false));
            let mut turned = false;
            while rows.get(row).is_some_and(|(end, _)| *end <= i) {
                row += 1;
                turned = !of.raised.is_empty();
            }
            let new = *b == from || turned || extra > 0.0 || last != i.checked_sub(1).and_then(|p| ending.get(p)).copied().unwrap_or(false);
            if !new {
                continue;
            }
            if let Some(open) = sections.last_mut().filter(|_| *b > from) {
                open.byte_range.end = ByteIndex(*b);
            }
            let mut format = section.format.clone();
            if last {
                format.font_id.size = ENDING;
            }
            while of.raised.get(raise).is_some_and(|(at, _)| at.end <= *b) {
                raise += 1;
            }
            if let Some(((at, beside), (_, tall))) = of.raised.get(raise).zip(rows.get(row))
                && at.contains(b)
                && *tall > beside + 0.5
            {
                beside_its_words(&mut format, *tall, *beside, ui.fonts_mut(|f| f.row_height(&section.format.font_id)));
                lowered = true;
            }
            let leading_space = extra + if *b == from { section.leading_space } else { 0.0 };
            sections.push(LayoutSection { leading_space, byte_range: ByteIndex(*b)..ByteIndex(to), format });
        }
    }
    if !filling && !lowered {
        return None;
    }
    let mut job = job.clone();
    job.sections = sections;
    job.wrap.max_width = if filling { most } else { width };
    Some(job)
}

/// Raised text `own` tall as high as it is in a row as tall as its words (`beside`), in one that's
/// `tall`: lowered from the row's top, or, where that would make the row taller, raised from its
/// bottom (text is in the middle of its line's height).
fn beside_its_words(format: &mut TextFormat, tall: f32, beside: f32, own: f32) {
    let from_top = own + 2.0 * (tall - beside);
    (format.valign, format.line_height) =
        if from_top <= tall { (Align::TOP, Some(from_top)) } else { (Align::BOTTOM, Some((2.0 * beside - own).max(own))) };
}

/// `galley` with its right-to-left rows at the right edge with the pictures they start or end with
/// (`pictures`, bytes of its text): egui leaves the spaces at a row's ends outside it, and those in
/// the place of pictures with them.
fn with_its_pictures(mut galley: Arc<Galley>, pictures: &[usize]) -> Arc<Galley> {
    // Each row's words and pictures: how far across it they go, and whether a picture's at an end.
    let mut across: Vec<(f32, f32, bool)> = Vec::with_capacity(galley.rows.len());
    let mut chars = galley.text().char_indices();
    for row in &galley.rows {
        let (mut left, mut right, mut first, mut last) = (f32::MAX, f32::MIN, None, false);
        for (g, (byte, c)) in row.glyphs.iter().zip(chars.by_ref().take(row.glyphs.len())) {
            let picture = pictures.binary_search(&byte).is_ok();
            if picture || !c.is_whitespace() {
                (left, right) = (left.min(g.pos.x), right.max(g.max_x()));
                first = first.or(Some(picture));
                last = picture;
            }
        }
        if row.ends_with_newline {
            chars.next();
        }
        across.push((left, right, row.rtl_paragraph && (last || first == Some(true))));
    }
    if !across.iter().any(|(.., ends)| *ends) {
        return galley;
    }
    let had = galley.rows.iter().map(|r| r.size.x).fold(0.0f32, f32::max);
    let edge = across.iter().filter(|(.., ends)| *ends).map(|(l, r, _)| r - l).fold(had, f32::max);
    let g = Arc::make_mut(&mut galley);
    // (To a whole pixel, for its letters to stay sharp.)
    let scale = g.pixels_per_point.max(0.1);
    let snap = |x: f32| (x * scale).round() / scale;
    for (row, (_, right, ends)) in g.rows.iter_mut().zip(across).filter(|(row, _)| row.rtl_paragraph) {
        row.pos.x = snap(if ends { edge - right } else { row.pos.x + edge - had });
    }
    g.rect.max.x = g.rect.max.x.max(g.rect.min.x + edge);
    g.mesh_bounds = g.mesh_bounds.union(g.rect);
    galley
}

/// `galley`, `width` wide, with each row's words and `pictures` (bytes of its text) in the middle
/// of it or at its right, as `align` says: the spaces it ends with don't count.
fn lined_up(mut galley: Arc<Galley>, pictures: &[usize], width: f32, align: Align) -> Arc<Galley> {
    let mut moved: Vec<f32> = Vec::with_capacity(galley.rows.len());
    let scale = galley.pixels_per_point.max(0.1);
    let mut chars = galley.text().char_indices();
    for row in &galley.rows {
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (g, (byte, c)) in row.glyphs.iter().zip(chars.by_ref().take(row.glyphs.len())) {
            if !c.is_whitespace() || pictures.binary_search(&byte).is_ok() {
                (left, right) = (left.min(g.pos.x), right.max(g.max_x()));
            }
        }
        if row.ends_with_newline {
            chars.next();
        }
        let room = (width - (right - left)).max(0.0);
        let to = if align == Align::Center { room / 2.0 } else { room };
        // (To a whole pixel, for its letters to stay sharp.)
        moved.push(if left <= right { ((to - left) * scale).round() / scale } else { row.pos.x });
    }
    let g = Arc::make_mut(&mut galley);
    for (row, x) in g.rows.iter_mut().zip(moved) {
        row.pos.x = x;
    }
    // (As wide as its place, or right-to-left words would be put at the right of it.)
    g.rect.max.x = g.rect.max.x.max(g.rect.min.x + width);
    g.mesh_bounds = g.mesh_bounds.union(g.rect);
    galley
}

/// Where the letters at `bytes` of `galley`'s text (in order) start: how far across it, and the
/// bottom of their row.
fn places(galley: &Galley, bytes: &[usize]) -> Vec<egui::Pos2> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut chars = galley.text().char_indices();
    let mut wanted = bytes.iter().peekable();
    for row in &galley.rows {
        for g in &row.glyphs {
            let Some((byte, _)) = chars.next() else { return out };
            if wanted.next_if(|w| **w <= byte).is_some() {
                out.push(egui::pos2(row.pos.x + g.pos.x, row.rect().bottom()));
            }
            if wanted.peek().is_none() {
                return out;
            }
        }
        if row.ends_with_newline {
            chars.next();
        }
    }
    out
}

impl Body<'_> {
    /// The boxes the pictures of `line` are drawn in, or what's written for one not shown; `None`
    /// while one is being read.
    pub(super) fn boxed(&self, st: &mut UiState, ui: &Ui, line: &[mime::Span], width: f32) -> Option<Vec<Boxed>> {
        let mut out = Vec::new();
        for (span, sp) in line.iter().enumerate() {
            let Some(src) = &sp.image else { continue };
            let size = match picture_texture(self.s, st, ui.ctx(), self.key, self.p, src, self.allowed) {
                Pic::Ready(tex) => shown_size(tex.size_vec2(), sp.image_size, width).unwrap_or_default(),
                Pic::Loading => return None,
                Pic::Missing => held_back_box(sp.image_size, width).unwrap_or_else(|| {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    // (A point more, for it not to wrap where it fits.)
                    (ui.painter().layout(held_back_words(&sp.text), font, Color32::BLACK, width).size().ceil() + vec2(1.0, 0.0))
                        .min(vec2(width, f32::MAX))
                }),
            };
            out.push(Boxed { span, size });
        }
        Some(out)
    }

    /// `line` laid out whole, its pictures in `boxes` ([`Body::boxed`]), in a place so wide that
    /// lines up its words so.
    pub(super) fn whole_line(
        &mut self,
        st: &mut UiState,
        ui: &mut Ui,
        line: &[mime::Span],
        boxes: Vec<Boxed>,
        (width, align): (f32, Align),
        page: [u8; 3],
    ) {
        let t = st.tokens;
        let rtl = line.iter().any(|sp| crate::bidi::has_rtl(&sp.text));
        let mut job = LayoutJob::default();
        let mut links = Vec::new();
        let mut of = Of { justified: line.iter().any(|sp| sp.justify), ..Default::default() };
        let mut pictures = boxes.iter().peekable();
        for (i, sp) in line.iter().enumerate() {
            let start = job.text.len();
            if let Some(b) = pictures.next_if(|b| b.span == i) {
                // Its place: a space as wide as it is, on a row as tall.
                if b.size.x >= 1.0 {
                    let wide = ui.fonts_mut(|f| f.glyph_width(&theme::regular(crate::sizes::BODY), ' ')).max(1.0);
                    let format = TextFormat {
                        line_height: Some(b.size.y),
                        ..TextFormat::simple(theme::regular(crate::sizes::BODY * b.size.x / wide), t.text)
                    };
                    job.append(" ", 0.0, format);
                    of.pictures.push(start);
                }
                continue;
            }
            let (fg, bg) = span_colors(sp, page, &t);
            let format = TextFormat {
                font_id: span_font(sp),
                color: fg,
                background: bg.unwrap_or(Color32::TRANSPARENT),
                italics: sp.italic,
                strikethrough: if sp.strike { egui::Stroke::new(1.0, fg) } else { egui::Stroke::NONE },
                underline: if rtl && sp.link.is_some() { egui::Stroke::new(1.0, fg) } else { egui::Stroke::NONE },
                valign: if sp.rise == mime::Rise::Sup { Align::TOP } else { Align::BOTTOM },
                ..Default::default()
            };
            job.append(&sp.text, 0.0, format);
            if sp.rise == mime::Rise::Sup {
                let beside = ui.fonts_mut(|f| f.row_height(&span_font_at_full_size(sp)));
                of.raised.push((start..job.text.len(), beside));
            }
            if let Some(link) = &sp.link {
                links.push((start..job.text.len(), link));
            }
        }
        let mut arranged = whole(&mut st.filled, ui, &job, &of, width);
        let mut places_of = Vec::new();
        // (Right-to-left words are at the right by themselves, and a justified row is filled.)
        let moved = !of.justified && (align == Align::Center || (align == Align::Max && !rtl));
        if moved || !of.pictures.is_empty() {
            let g = arranged.unwrap_or_else(|| {
                let mut flowing = job.clone();
                flowing.wrap.max_width = width;
                ui.fonts_mut(|f| f.layout_job(flowing))
            });
            let g = if moved { lined_up(g, &of.pictures, width, align) } else { with_its_pictures(g, &of.pictures) };
            places_of = places(&g, &of.pictures);
            arranged = Some(g);
        }
        let r = ui
            .scope(|ui| {
                ui.set_max_width(width);
                match arranged {
                    Some(g) => text_selection::paragraph_run(st, ui, g, rtl),
                    None => text_selection::paragraph_run(st, ui, job, rtl),
                }
            })
            .inner;
        if rtl {
            let written: String = line.iter().filter(|sp| sp.image.is_none()).map(|sp| sp.text.as_str()).collect();
            rtl_copy_menu(&r, Some(&written), &self.p.text);
        }
        let ranges: Vec<_> = links.iter().map(|(at, _)| at.clone()).collect();
        for (r, (_, link)) in text_selection::links(st, ui, &r, &ranges, t.accent).into_iter().zip(links) {
            if let Some(r) = r {
                opens(r, link, self.s.prefs.clean_links, self.acts);
            }
        }
        let mut places = places_of.into_iter();
        for b in boxes {
            let place = if b.size.x >= 1.0 { places.next() } else { None };
            let place = place.map_or(egui::Vec2::ZERO, |p| egui::vec2(p.x, p.y - b.size.y));
            let rect = egui::Rect::from_min_size(r.rect.min + place, b.size);
            if let Some(sp) = line.get(b.span) {
                self.span(st, &mut ui.new_child(egui::UiBuilder::new().max_rect(rect)), sp, width, page);
            }
        }
    }
}

#[cfg(test)]
mod tests;
