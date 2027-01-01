//! The open message as a PDF (Print, Save as PDF): as it's laid out on screen, its tables in
//! columns with their backgrounds and lines, its pictures where they've been shown, its links
//! to click.

use std::collections::HashMap;
use std::sync::Arc;

use mailcraft_mime::layout;
use mailcraft_model::MessageKey;
use mailcraft_print as print;

use super::*;

mod hours;
mod pim;

pub(super) use pim::commands;

/// CSS pixels to points.
const PT: f32 = 0.75;
/// Pictures embedded in one PDF, at most, and their pixels in all.
const MAX_PICTURES: usize = 80;
const MAX_PIXELS: u64 = 40_000_000;
/// The message's own pictures decoded at once, each at most and all together at most this
/// (one past either is read on its own when it's wanted).
const PICTURE_BYTES: usize = 16 << 20;
const PICTURES_BYTES: usize = 64 << 20;
/// Tables nested deeper than this are printed without their boxes.
const MAX_DEPTH: usize = 24;
const LINK: [u8; 3] = [0x0B, 0x57, 0xD0];
/// A link's colour on a dark box.
const LIGHT_LINK: [u8; 3] = [0xD3, 0xE3, 0xFD];
/// Typefaces looked for, at most (the text in others prints in the usual font).
const MAX_TYPEFACES: usize = 8;

impl Session {
    /// The open message as a PDF: subject, header and the names of its attachments, then the
    /// message as it's read on screen. Its pictures from the web are in it when they've been
    /// shown (nothing is fetched for a PDF); a picture not shown is its description.
    pub fn message_pdf(&self) -> Result<Vec<u8>, CmdError> {
        let r = self.reading.as_ref().ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
        let m = r.parsed.as_ref().ok_or_else(|| CmdError::Disabled("the message is still downloading".into()))?;
        Ok(self.pdf_of_message(&r.key, m, None))
    }

    /// The message being written as a PDF, as its reader will have it to print (issue #323): as
    /// it stands, finished or not.
    pub fn compose_pdf(&mut self) -> Result<Vec<u8>, CmdError> {
        let c = self.compose.clone().ok_or_else(|| CmdError::Disabled("no message is being written".into()))?;
        let mut d = self.draft_of(&c, true)?;
        if let Some(email) = self.account(&c.account).map(|a| a.config.email.clone()) {
            self.add_disclaimer(&email, &mut d);
        }
        let (raw, _) = self.compose_bytes(&c, &d)?;
        let m = mailcraft_mime::parse(&raw).ok_or_else(|| CmdError::Failed("the message couldn't be read".into()))?;
        Ok(self.pdf_of_message(&MessageKey::default(), &m, Some(raw)))
    }

    /// The message `m` as a PDF: `key`'s, or one whose source is `raw`.
    fn pdf_of_message(&self, key: &MessageKey, m: &mailcraft_mime::Parsed, raw: Option<Vec<u8>>) -> Vec<u8> {
        // In the window's language, the date as MailCraft writes it there (issue #291).
        let w = &self.mail_words.print;
        let mut header = vec![(w.from.clone(), m.from.to_string())];
        if !m.to.is_empty() {
            header.push((w.to.clone(), mailcraft_model::addr::format_list(&m.to)));
        }
        if !m.cc.is_empty() {
            header.push((w.cc.clone(), mailcraft_model::addr::format_list(&m.cc)));
        }
        if m.date > 0 {
            header.push((w.date.clone(), self.mail_words.time(m.date, &self.clock)));
        }
        let files: Vec<String> = m.attachments.iter().filter(|a| !a.inline).map(|a| a.name.clone()).collect();
        if !files.is_empty() {
            header.push((w.attachments.clone(), files.join(", ")));
        }
        let mut printing = Printing {
            s: self,
            key,
            p: m,
            raw: raw.map(Some),
            own: None,
            pictures: Vec::new(),
            by_src: HashMap::new(),
            pixels: 0,
            not_loaded: false,
            typefaces: Vec::new(),
        };
        // A formatted message: its layout, or (one with no columns) its lines.
        let blocks = if !m.layout.is_empty() {
            printing.blocks(&m.layout, 0, None)
        } else if !m.rich.is_empty() {
            vec![print::Block::Text(printing.runs(&m.rich, None))]
        } else {
            Vec::new()
        };
        let note = if printing.not_loaded { w.not_loaded.clone() } else { String::new() };
        let doc = print::Doc {
            title: m.subject.clone(),
            header,
            note,
            cut: w.cut.clone(),
            body: m.text.clone(),
            rich: Vec::new(),
            blocks,
            pictures: printing.pictures,
            rtl: w.rtl,
            paper: self.print_paper,
        };
        let fallbacks: Vec<&[u8]> = self.print_fallbacks.iter().map(|f| (**f).as_ref()).collect();
        // The typefaces its text is in, as the computer has them (issue #323).
        let files: Vec<(&str, Arc<[u8]>, Option<Arc<[u8]>>)> = match &self.print_typeface {
            Some(face) => printing
                .typefaces
                .iter()
                .filter_map(|name| {
                    let regular = face(name, false)?;
                    // A typeface with no bold gives its regular face for it: its bold prints in that.
                    let bold = face(name, true).filter(|b| b[..] != regular[..]);
                    Some((name.as_str(), regular, bold))
                })
                .collect(),
            None => Vec::new(),
        };
        let typefaces: Vec<print::Typeface<'_>> =
            files.iter().map(|(name, regular, bold)| print::Typeface { name, regular, bold: bold.as_deref() }).collect();
        let fonts =
            self.print_fonts.as_ref().map(|(r, b)| print::Fonts { regular: r, bold: b.as_deref(), fallbacks: &fallbacks, typefaces: &typefaces });
        print::pdf(&doc, fonts)
    }
}

/// A message being made into the PDF's blocks, and the pictures found for it so far.
struct Printing<'a> {
    s: &'a Session,
    key: &'a MessageKey,
    p: &'a mailcraft_mime::Parsed,
    /// The message's source, read once a picture of its own is wanted (`Some(None)`: it isn't
    /// to be had).
    raw: Option<Option<Vec<u8>>>,
    /// The message's pictures, by attachment, decoded from one parse when the first is wanted
    /// (it was a parse of the whole message per picture).
    own: Option<HashMap<usize, Vec<u8>>>,
    pictures: Vec<print::Picture>,
    /// Each picture address looked up: its place in `pictures`, or that there's none.
    by_src: HashMap<String, Option<usize>>,
    pixels: u64,
    /// A picture from the web is left out: not loaded (a tracking one aside, never loaded).
    not_loaded: bool,
    /// The typefaces its text is in, each once, at most [`MAX_TYPEFACES`].
    typefaces: Vec<String>,
}

impl Printing<'_> {
    /// The picture at `src`, when it can be shown: one the message carries, or one from the web
    /// that was loaded for it (the reader asked, or it loads for this sender).
    fn picture(&mut self, src: &str) -> Option<usize> {
        if let Some(known) = self.by_src.get(src) {
            return *known;
        }
        let found = self.find(src);
        self.by_src.insert(src.to_string(), found);
        found
    }

    fn find(&mut self, src: &str) -> Option<usize> {
        if self.pictures.len() >= MAX_PICTURES || self.pixels >= MAX_PIXELS {
            return None;
        }
        let lower = src.trim().to_ascii_lowercase();
        let bytes: Vec<u8> = if lower.starts_with("https://") || lower.starts_with("http://") {
            if self.p.trackers.pictures.iter().any(|t| t == src) {
                return None;
            }
            match self.s.pictures.get(src).filter(|_| self.s.pictures_allowed()) {
                Some(crate::Picture::Ready(b)) => b.to_vec(),
                _ => {
                    self.not_loaded = true;
                    return None;
                }
            }
        } else {
            let index = mailcraft_mime::picture_attachment(self.p, src)?;
            let (s, key, p) = (self.s, self.key, self.p);
            let raw = self.raw.get_or_insert_with(|| s.readable_raw(key)).as_ref()?;
            let own = self.own.get_or_insert_with(|| {
                let pictures: Vec<usize> = p.attachments.iter().filter(|a| a.mime.starts_with("image/")).map(|a| a.index).collect();
                mailcraft_mime::attachments_data(raw, &pictures, PICTURE_BYTES, PICTURES_BYTES).into_iter().collect()
            });
            match own.get(&index) {
                Some(b) => b.clone(),
                None => mailcraft_mime::attachment_data(raw, index)?,
            }
        };
        let picture = print::Picture::decode(&bytes)?;
        self.pixels = self.pixels.saturating_add(u64::from(picture.width) * u64::from(picture.height));
        self.pictures.push(picture);
        Some(self.pictures.len() - 1)
    }

    /// How big a picture is shown, in points: as the message says, else as it is.
    fn shown(&self, index: usize, size: Option<mailcraft_mime::ImageSize>) -> (f32, f32) {
        let (pw, ph) = self.pictures.get(index).map_or((1.0, 1.0), |p| (p.width.max(1) as f32, p.height.max(1) as f32));
        let size = size.unwrap_or_default();
        let width = match size.width {
            Some(layout::Width::Px(w)) => Some(w as f32),
            _ => None,
        };
        let (mut w, mut h) = match (width, size.height.map(|h| h as f32)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ph / pw),
            (None, Some(h)) => (h * pw / ph, h),
            (None, None) => (pw, ph),
        };
        if let Some(most) = size.max_width.map(|m| m as f32).filter(|m| *m > 0.0 && *m < w) {
            (w, h) = (most, h * most / w);
        }
        ((w * PT).clamp(1.0, 4000.0), (h * PT).clamp(1.0, 4000.0))
    }

    /// A formatted message's lines as the PDF prints them (issue #72: it printed the plain
    /// text, its formatting gone). A picture that can't be shown is its description.
    /// `behind`: the background of the box they're in, which is printed, so a light colour
    /// written on it is kept.
    fn runs(&mut self, rich: &mailcraft_mime::RichText, behind: Option<[u8; 3]>) -> Vec<Vec<print::Run>> {
        let mut out = Vec::with_capacity(rich.len());
        for line in rich {
            let mut runs = Vec::with_capacity(line.len());
            for s in line {
                let heading = match s.heading {
                    0 => None,
                    1 => Some(20.0),
                    2 => Some(17.0),
                    3 => Some(14.5),
                    _ => Some(12.5),
                };
                let mut run = print::Run {
                    // Struck-through text comes with a stroke over each letter for where no line
                    // can be drawn: here one is.
                    text: s.text.replace('\u{336}', ""),
                    bold: s.bold || heading.is_some(),
                    italic: s.italic,
                    underline: s.link.is_some(),
                    strike: s.strike,
                    size: heading.or(s.size.map(|px| f32::from(px) * PT)),
                    color: s.color.or(s.link.as_ref().map(|_| link_on(s.background.or(behind)))),
                    background: s.background,
                    on_background: behind.is_some(),
                    link: s.link.clone(),
                    picture: None,
                    font: s.font.clone().filter(|_| !s.code),
                    justify: s.justify,
                };
                if let Some(name) = &run.font
                    && self.typefaces.len() < MAX_TYPEFACES
                    && !self.typefaces.iter().any(|t| t.eq_ignore_ascii_case(name))
                {
                    self.typefaces.push(name.clone());
                }
                if let Some(src) = &s.image {
                    match self.picture(src) {
                        Some(index) => {
                            let (w, h) = self.shown(index, s.image_size);
                            run.picture = Some((index, w, h));
                            run.text.clear();
                        }
                        // Not shown: the room it says it takes, as on screen (a small one's
                        // description came out a letter to a line), else what it's of.
                        None => match held_back(s.image_size) {
                            Some((w, h)) => {
                                run.picture = Some((print::HELD_BACK, w, h));
                                run.text.clear();
                            }
                            None if s.text.trim().is_empty() => continue,
                            None => {
                                let alt = s.text.trim();
                                run.text = match alt.char_indices().nth(48) {
                                    Some((i, _)) => format!("[{}…]", alt.get(..i).unwrap_or(alt).trim_end()),
                                    None => format!("[{alt}]"),
                                };
                                run.underline = false;
                            }
                        },
                    }
                }
                runs.push(run);
            }
            out.push(runs);
        }
        out
    }

    fn blocks(&mut self, blocks: &[layout::Block], depth: usize, behind: Option<[u8; 3]>) -> Vec<print::Block> {
        let mut out = Vec::with_capacity(blocks.len());
        for b in blocks {
            match b {
                layout::Block::Text(lines) => out.push(print::Block::Text(self.runs(lines, behind))),
                layout::Block::Table(t) if depth < MAX_DEPTH => out.push(print::Block::Table(self.table(t, depth, behind))),
                // Too deep to box: what it says, one cell after another, on the paper.
                layout::Block::Table(t) => {
                    for cell in t.rows.iter().flatten() {
                        out.extend(self.blocks(&cell.blocks, depth, None));
                    }
                }
            }
        }
        out
    }

    fn table(&mut self, t: &layout::Table, depth: usize, behind: Option<[u8; 3]>) -> print::Table {
        let pt = |px: u16| f32::from(px) * PT;
        let on = t.background.or(behind);
        print::Table {
            rows: t.rows.iter().map(|row| row.iter().map(|c| self.cell(c, depth, on)).collect()).collect(),
            width: t.width.map(width),
            fit: t.fit,
            align: align(t.align),
            background: t.background,
            spacing: t.spacing.map_or(0.0, pt),
            padding: t.padding.map_or(0.0, pt),
            radius: t.radius.map_or(0.0, pt),
            border: t.border.map(line),
            beside: t.beside.map(pt),
        }
    }

    fn cell(&mut self, c: &layout::Cell, depth: usize, behind: Option<[u8; 3]>) -> print::Cell {
        let pt = |px: u16| f32::from(px) * PT;
        let on = c.background.or(behind);
        let mut blocks = self.blocks(&c.blocks, depth + 1, on);
        // What's placed over it goes under it: the page has one layer.
        for over in &c.overlays {
            blocks.extend(self.blocks(&over.blocks, depth + 1, on));
        }
        print::Cell {
            blocks,
            width: c.width.map(width),
            background: c.background,
            align: align(c.align),
            span: c.span,
            rows: c.rows,
            padding: c.padding.map(|p| [pt(p[0]), pt(p[1]), pt(p[2]), pt(p[3])]),
            valign: match c.valign {
                layout::VAlign::Top => print::VAlign::Top,
                layout::VAlign::Middle => print::VAlign::Middle,
                layout::VAlign::Bottom => print::VAlign::Bottom,
            },
            height: c.height.map(pt),
            radius: c.radius.map_or(0.0, pt),
            borders: c.borders.map(|b| b.map(line)),
            beside: c.beside.map(pt),
        }
    }
}

/// The colour of a link with none of its own, on what's `behind` it: the one that reads.
fn link_on(behind: Option<[u8; 3]>) -> [u8; 3] {
    // How bright a colour looks, 0 to 1 (as WCAG weighs it, with its curve squared).
    let light = |c: [u8; 3]| {
        let [r, g, b] = c.map(|v| (f32::from(v) / 255.0).powi(2));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let contrast = |a: [u8; 3], b: [u8; 3]| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
    if behind.is_some_and(|b| contrast(LIGHT_LINK, b) > contrast(LINK, b)) { LIGHT_LINK } else { LINK }
}

/// The room a picture that isn't shown takes, in points, when it says its width in pixels (and
/// its height, or it's small enough to be an icon: square).
fn held_back(size: Option<mailcraft_mime::ImageSize>) -> Option<(f32, f32)> {
    let z = size?;
    let Some(layout::Width::Px(w)) = z.width else { return None };
    let w = w.min(4000) as f32;
    let h = match z.height {
        Some(h) => h.min(4000) as f32,
        None if w <= 64.0 => w,
        None => return None,
    };
    (w >= 0.5 && h >= 0.5).then_some((w * PT, h * PT))
}

fn width(w: layout::Width) -> print::Width {
    match w {
        layout::Width::Px(px) => print::Width::Pt(px.min(100_000) as f32 * PT),
        layout::Width::Percent(p) => print::Width::Percent(f32::from(p)),
    }
}

fn align(a: layout::Align) -> print::Align {
    match a {
        layout::Align::Left => print::Align::Left,
        layout::Align::Center => print::Align::Center,
        layout::Align::Right => print::Align::Right,
    }
}

fn line(l: layout::Line) -> print::Line {
    print::Line { width: f32::from(l.width) * PT, color: l.color }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link with no colour of its own reads on the paper and on a box, light or dark.
    #[test]
    fn a_link_prints_in_a_colour_that_reads() {
        for light in [None, Some([255, 255, 255]), Some([255, 226, 92]), Some([0xEE, 0xEE, 0xEE])] {
            assert_eq!(link_on(light), LINK, "{light:?}");
        }
        for dark in [[0, 0, 0], [0x20, 0x30, 0x50], [0x1A, 0x73, 0xE8], [0xB0, 0, 0x20]] {
            assert_eq!(link_on(Some(dark)), LIGHT_LINK, "{dark:?}");
        }
    }

    /// A message prints as it's read: with the empty line between a paragraph and the box under
    /// it, and the cells a group of rows centres in the middle.
    #[test]
    fn the_room_beside_a_box_and_a_centred_group_of_rows_print() {
        let raw = b"Content-Type: text/html\r\n\r\n<p>Text</p><table bgcolor=\"#eef6ff\" cellpadding=\"12\"><tbody align=\"center\">\
            <tr><td>Box</td></tr></tbody></table><p>More</p>";
        let (s, key, p) = (Session::blank(), MessageKey::default(), mailcraft_mime::parse(raw).unwrap());
        let mut printing = Printing {
            s: &s,
            key: &key,
            p: &p,
            raw: Some(None),
            own: None,
            pictures: Vec::new(),
            by_src: HashMap::new(),
            pixels: 0,
            not_loaded: false,
            typefaces: Vec::new(),
        };
        let blocks = printing.blocks(&p.layout, 0, None);
        let [print::Block::Text(above), print::Block::Table(t), print::Block::Text(under)] = blocks.as_slice() else { panic!("{blocks:?}") };
        assert!(above.len() == 2 && above[1].is_empty(), "{above:?}");
        assert_eq!(t.rows[0][0].align, print::Align::Center);
        assert!(under.len() == 2 && under[0].is_empty(), "{under:?}");
    }
}
