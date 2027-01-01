//! A table in the message as it's laid out: with what's written in its cells now, in the
//! message's typeface and size, so its columns are as wide as that asks, as in Outlook. (They
//! kept the widths of the table as it was put in, in MailCraft's own font: a longer word typed
//! in a cell, or any in a bigger font, was broken in two.)

use mailcraft_engine::mime::layout::{Block, Width};
use mailcraft_engine::mime::rich::{List, PICTURE, Styles};
use mailcraft_engine::mime::{ImageSize, RichText, Span};

use super::*;

/// A table's layout as it's drawn, and what it was made from.
#[derive(Default)]
pub(super) struct Drawn {
    of: u64,
    blocks: Vec<Block>,
}

impl Drawn {
    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The layout of `cells` (its code `stamp`), whose text boxes are `eds`, in message `c`.
    pub(super) fn get(&mut self, stamp: u64, cells: &TableCells, eds: &QuoteEditors, of: u64, c: &Compose) -> &[Block] {
        // The room of each picture, which is known once its box has been drawn.
        let mut pictures = Vec::new();
        for (n, (text, styles)) in cells.texts().iter().enumerate().filter(|(_, (t, _))| t.contains(PICTURE)) {
            for (at, _) in text.chars().enumerate().filter(|(_, ch)| *ch == PICTURE) {
                let look = styles.style(at);
                let room = look.picture.as_deref().map_or(0.0, |cid| rich_edit::picture_room(eds.get(&(of, n)), cid, look.picture_width));
                pictures.push(((n, at), room.ceil() as u32));
            }
        }
        let mut h = std::hash::DefaultHasher::new();
        (stamp, &c.font, c.base_size(), &pictures).hash(&mut h);
        let of = h.finish();
        if self.blocks.is_empty() || self.of != of {
            let room = |n: usize, at: usize| pictures.iter().find(|(p, _)| *p == (n, at)).map_or(0, |(_, room)| *room);
            let blocks = cells.drawn(&mut |n, (text, styles)| lines(text, styles, c.font.as_deref(), c.base_size(), &|at| room(n, at)));
            *self = Drawn { of, blocks };
        }
        &self.blocks
    }
}

/// `text` as the reading pane's lines, in typeface `font` and `size` points where none is set on
/// it; `picture`: the room the picture at a character takes.
fn lines(text: &str, styles: &Styles, font: Option<&str>, size: u8, picture: &dyn Fn(usize) -> u32) -> RichText {
    if text.is_empty() {
        return Vec::new();
    }
    let room = |px: u32| Span {
        image: Some(String::new()),
        image_size: Some(ImageSize { width: Some(Width::Px(px)), ..Default::default() }),
        ..Default::default()
    };
    let mut out = Vec::new();
    let mut at = 0usize;
    for (n, line) in text.split('\n').enumerate() {
        let mut spans: Vec<Span> = Vec::new();
        let para = styles.paras.get(n).copied().unwrap_or_default();
        let steps = u32::from(para.indent) + u32::from(para.list != List::None);
        if steps > 0 {
            spans.push(room(steps.saturating_mul(rich_edit::INDENT as u32)));
        }
        let mut last = None;
        for ch in line.chars() {
            let entry = styles.chars.get(at).copied();
            if ch == PICTURE {
                spans.push(room(picture(at)));
                last = None;
            } else if let Some(sp) = spans.last_mut().filter(|_| last == Some(entry)) {
                sp.text.push(ch);
            } else {
                let look = styles.style(at);
                // In whole pixels, never smaller than it's drawn.
                let px = (f32::from(look.size.unwrap_or(size)) * rich_edit::PX).ceil() as u16;
                let face = look.font.as_deref().or(font).map(str::to_string);
                spans.push(Span { text: ch.to_string(), bold: look.bold, code: look.mono, size: Some(px), font: face, ..Default::default() });
                last = Some(entry);
            }
            at += 1;
        }
        // (Its line break.)
        at += 1;
        out.push(spans);
    }
    out
}
