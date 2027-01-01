//! An original written in, under a reply, as the HTML that goes out has it: each text in it, what
//! was written and what wasn't, is as MailCraft writes one ([`super::to_html_within`]), in a
//! `<div>` of its own, and its layout around them ([`crate::layout::to_html`]). So a draft opened
//! again has each text back in its place, with its lists, indents, sides and spaces, and is the
//! same however often it's saved. Read as anyone's HTML, a bulleted line came back as "• one", and
//! a table could be another.

use super::cited::{self, OWN_CLASS};
use super::{Styles, append_to_fitted, read_back_in};
use crate::html::marks::{self, EDITED};
use crate::layout::{self, Block, lined_up, text_blocks, with_text};

/// The class of the `<div>` a text goes out in, and of those one's own words between its quoted
/// paragraphs put the rest of it in ([`cited::runs`]).
pub(super) const CLASS: &str = "mailcraft-edit";
const MORE_CLASS: &str = "mailcraft-edit-more";

fn open(class: &str) -> String {
    format!("<div class=\"{class}\">")
}

/// The texts of an original being written out, kept apart while its layout is made harmless and the
/// pictures in it given their addresses (which writes its HTML anew): a mark stands for each.
#[derive(Default)]
pub struct Apart(Vec<String>);

impl Apart {
    /// Keep `html`, the start of a text or (`more`) what follows in the same one: what
    /// stands for it.
    pub fn keep(&mut self, html: &str, more: bool) -> String {
        self.0.push(format!("{}{html}</div>\n", open(if more { MORE_CLASS } else { CLASS })));
        mark(self.0.len() - 1)
    }

    /// `html` with each text back where its mark stands; `None` when they aren't all there, each
    /// once and in order.
    pub fn back(self, html: &str) -> Option<String> {
        let mut out = String::with_capacity(html.len() + self.0.iter().map(String::len).sum::<usize>());
        let mut parts = html.split(EDITED);
        out.push_str(parts.next()?);
        for (i, kept) in self.0.iter().enumerate() {
            if parts.next()? != i.to_string() {
                return None;
            }
            out.push_str(kept);
            out.push_str(parts.next()?);
        }
        parts.next().is_none().then_some(out)
    }
}

fn mark(i: usize) -> String {
    format!("{EDITED}{i}{EDITED}")
}

/// An original opened again that was written in ([`read`]).
#[derive(Debug)]
pub struct Edited {
    /// Its parts as laid out.
    pub blocks: Vec<Block>,
    /// Its texts, each by its place ([`text_blocks`]), one's own paragraphs not quoted.
    pub texts: Vec<(usize, (String, Styles))>,
    /// It went out quoted ([`cited::quoted`]).
    pub quoted: bool,
}

/// The original of a reply saved with it, when something was written in it: `None` when nothing
/// was, or a text isn't where it was written any more (a server changed it).
pub fn read(html: &str) -> Option<Edited> {
    let (marked, written) = taken_out(html)?;
    let own = format!("<div class=\"{OWN_CLASS}\">");
    let quoted = cited::is_quoted(&marked) || written.iter().flatten().any(|p| p.trim_start().starts_with(&own));
    let marked = if quoted { cited::lines_off(&marked) } else { marked };
    let blocks = layout::read_back(&marked).or_else(|| laid_out(&marked))?;
    // The places of its texts that stand in it, not in a table's cell.
    let mut outer = Vec::new();
    for b in &blocks {
        let n = text_blocks(std::slice::from_ref(b)).len();
        outer.resize(outer.len() + n, matches!(b, Block::Text(_)));
    }
    let mut left: Vec<Option<Vec<&str>>> = written.into_iter().map(Some).collect();
    let mut texts = Vec::with_capacity(left.len());
    let mut lines: std::collections::HashMap<usize, crate::RichText> = std::collections::HashMap::new();
    for ((n, (block, align)), outer) in text_blocks(&blocks).into_iter().enumerate().zip(outer) {
        let here = marks_in(block)?;
        if here.is_empty() {
            continue;
        }
        let (mut text, mut styles, mut shown) = (String::new(), Styles::plain(""), crate::RichText::new());
        let mut first = true;
        for i in here {
            for piece in left.get_mut(i)?.take()? {
                let mine = piece.trim_start().strip_prefix(&own).and_then(|p| p.trim_end().strip_suffix(CLOSE));
                let html = mine.unwrap_or(piece);
                let (t, mut st) = read_back_in(html, lined_up(align)).unwrap_or_else(|| cited::written(html));
                // (In a cell nothing is, but what was quoted when it was put there.)
                if quoted && outer {
                    st.set_quoted(mine.is_none());
                }
                if !std::mem::take(&mut first) {
                    append_to_fitted(&mut text, &mut styles, "\n", &Styles::plain("\n"));
                }
                append_to_fitted(&mut text, &mut styles, &t, &st);
                // (Its layout has the text too: what measures it, or reads it, has no marks.)
                shown.extend(crate::html_to_rich(html));
            }
        }
        lines.insert(n, shown);
        texts.push((n, (text, styles)));
    }
    if left.iter().any(Option::is_some) {
        return None;
    }
    let as_it_was: Vec<crate::RichText> = text_blocks(&blocks).into_iter().map(|(l, _)| l.clone()).collect();
    let blocks = with_text(&blocks, &mut |n| lines.remove(&n).or_else(|| as_it_was.get(n).cloned()).unwrap_or_default());
    Some(Edited { blocks, texts, quoted })
}

/// The layout of an original a server wrote anew, its texts marks: read as anyone's mail.
fn laid_out(marked: &str) -> Option<Vec<Block>> {
    let marked = layout::inline_css(marked);
    let blocks = layout::html_layout(&marked);
    Some(if blocks.is_empty() { vec![Block::Text(crate::html_to_rich(&marked))] } else { blocks })
}

/// The texts whose marks are in `block`: none, one, or the few a layout read as one. `None` when
/// there's something else beside them.
fn marks_in(block: &crate::RichText) -> Option<Vec<usize>> {
    let said: String = block.iter().flatten().map(|s| s.text.as_str()).collect();
    let mut here = Vec::new();
    if said.contains(EDITED) {
        for (i, part) in said.split(EDITED).enumerate() {
            match i % 2 {
                0 => part.trim().is_empty().then_some(())?,
                _ => here.push(part.parse().ok()?),
            }
        }
    }
    Some(here)
}

/// `html` with a mark in the place of each text, and each as it was written, in its pieces;
/// `None` when it has none.
fn taken_out(html: &str) -> Option<(String, Vec<Vec<&str>>)> {
    let (first, more) = (open(CLASS), open(MORE_CLASS));
    let either = first.trim_end_matches("\">");
    if !html.contains(either) {
        return None;
    }
    let (mut out, mut written): (String, Vec<Vec<&str>>) = (String::new(), Vec::new());
    // (No mark of anyone else's in the layout.)
    let others = |html: &str| marks::without(html, |c| c == EDITED).into_owned();
    let mut rest = html;
    while let Some(at) = rest.find(either) {
        let (before, part) = rest.split_at(at);
        out.push_str(&others(before));
        let inside = if let Some(inside) = part.strip_prefix(&first) {
            out.push_str(&mark(written.len()));
            written.push(Vec::new());
            inside
        } else {
            part.strip_prefix(&more)?
        };
        let end = closed(inside)?;
        written.last_mut()?.push(inside.get(..end)?);
        rest = inside.get(end + CLOSE.len()..)?;
    }
    out.push_str(&others(rest));
    Some((out, written))
}

const CLOSE: &str = "</div>";

/// Where the `</div>` is that closes the one `inside` is in, the ones in it counted.
fn closed(inside: &str) -> Option<usize> {
    let (mut depth, mut at) = (0usize, 0usize);
    // (Each `<` looked at once: looked for by both names, the one that isn't near is looked for
    // over and over.)
    while let Some(i) = inside.get(at..)?.find('<').map(|i| at + i) {
        let tag = inside.get(i..)?;
        if tag.starts_with("<div") {
            depth += 1;
        } else if tag.starts_with(CLOSE) {
            match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return Some(i),
            }
        }
        at = i + 1;
    }
    None
}

/// What goes through each letter of a struck word in text with no styles ([`crate::html_to_text`]).
const STRUCK: char = '\u{336}';

/// A text of a received message to write in, its struck words struck by their style alone: each
/// letter's own mark stayed in what was sent, another with each time it was read.
pub fn unstruck(text: String, mut styles: Styles) -> (String, Styles) {
    if !text.contains(STRUCK) {
        return (text, styles);
    }
    styles.fit(&text);
    let keep: Vec<bool> = text.chars().enumerate().map(|(i, c)| c != STRUCK || !styles.style(i).strike).collect();
    let mut kept = keep.iter();
    styles.chars.retain(|_| kept.next().copied().unwrap_or(true));
    let text: String = text.chars().zip(keep).filter(|(_, keep)| *keep).map(|(c, _)| c).collect();
    styles.fit(&text);
    (text, styles)
}

/// [`unstruck`]'s text with the marks again, for text with no styles.
pub fn struck(text: &str, styles: &Styles) -> (String, Styles) {
    let (mut out, mut st) = (String::with_capacity(text.len()), styles.clone());
    st.fit(text);
    let was = std::mem::take(&mut st.chars);
    for (c, id) in text.chars().zip(was) {
        out.push(c);
        st.chars.push(id);
        if !c.is_whitespace() && st.palette.get(usize::from(id)).is_some_and(|s| s.strike) {
            out.push(STRUCK);
            st.chars.push(id);
        }
    }
    (out, st)
}

#[cfg(test)]
mod tests;
