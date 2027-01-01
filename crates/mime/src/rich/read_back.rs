//! The HTML a text was written as ([`super::to_html_in`]) read back as it was: its lists, indents,
//! sides, rules, quoted paragraphs, empty lines and every space. The reader of received mail
//! ([`crate::written_rich`]) makes text of those, as it must of anyone's HTML: a draft opened
//! again came back with "• one" for a bulleted line, and nothing indented or lined up.
//!
//! Only what MailCraft writes is read here, a page a server put around it aside; anything else
//! in it, or a part missing, is `None`, for that reader.

use std::collections::HashMap;

use super::*;
use crate::css::{Decl, declarations, pick};
use crate::html::{attributes, fonts, tag_end};

/// The `<div>` MailCraft's text is in names these typefaces, after the message's own.
const FACES: [&str; 5] = ["aptos", "calibri", "segoe ui", "arial", "sans-serif"];

/// The most marks around one word (MailCraft writes seven).
const DEEPEST: usize = 16;

/// The most bytes of links copied into the looks of the words in them, one look for each mark: far
/// past any message's, and what a long one around thousands of marks would take the memory of.
const LINKS_MAX: usize = 16 << 20;

/// The longest character reference read (`#x10FFFF`).
const REFERENCE_MAX: usize = 8;

/// `html`, one text as [`super::to_html_in`] wrote it, as text and styles; `None` when it's
/// anything else. What the message's own typeface and size were is said on each word, as
/// [`super::from_written`] says it.
pub fn read_back(html: &str) -> Option<(String, Styles)> {
    read_back_in(html, Align::Left)
}

/// [`read_back`], where what it's in lines up its text as `within` ([`super::to_html_within`]).
pub fn read_back_in(html: &str, within: Align) -> Option<(String, Styles)> {
    let mut r = Reader { within, ..Default::default() };
    let mut rest = html;
    while !rest.is_empty() {
        let at = rest.find('<').unwrap_or(rest.len());
        r.text(rest.get(..at)?)?;
        rest = rest.get(at..)?;
        if rest.is_empty() {
            break;
        }
        let end = tag_end(rest.as_bytes(), 1)?;
        r.tag(rest.get(..end)?)?;
        rest = rest.get(end + 1..)?;
    }
    if r.place != Place::After || r.styles.paras.is_empty() {
        return None;
    }
    r.styles.fit(&r.out);
    Some((spaces(&r.out, &r.nbsp), r.styles))
}

/// `html` as MailCraft wrote it before it wrote spaces as no-break ones: each of those in its
/// text told from them ([`written::KEPT`]).
pub fn no_breaks_kept(html: &str) -> String {
    let kept = format!("<span style=\"{}\">\u{a0}</span>", written::KEPT);
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let (words, tag) = rest.split_at(at);
        out.push_str(&words.replace('\u{a0}', &kept));
        let end = tag_end(tag.as_bytes(), 1).map_or(tag.len(), |e| e + 1);
        let (tag, after) = tag.split_at_checked(end).unwrap_or((tag, ""));
        out.push_str(tag);
        rest = after;
    }
    out.push_str(&rest.replace('\u{a0}', &kept));
    out
}

/// Text read from a message, to copy: with a space for each no-break one that stands for one, as a
/// browser copies it ("one  two" goes out with one of each, [`written::words`]).
pub fn spaces_typed(text: &str) -> String {
    let places: Vec<usize> = text.chars().enumerate().filter(|(_, c)| *c == '\u{a0}').map(|(i, _)| i).collect();
    spaces(text, &places)
}

/// `text` with each no-break space at `places` a space where one is written so ([`written::words`]:
/// at a paragraph's start, or with another after it), else what it says: a server may write one
/// that was typed by its name.
fn spaces(text: &str, places: &[usize]) -> String {
    if places.is_empty() {
        return text.to_string();
    }
    let mut out: Vec<char> = text.chars().collect();
    for i in places.iter().rev().copied() {
        let first = i.checked_sub(1).and_then(|b| out.get(b)).is_none_or(|c| *c == '\n');
        if (first || out.get(i + 1) == Some(&' '))
            && let Some(c) = out.get_mut(i)
        {
            *c = ' ';
        }
    }
    out.into_iter().collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    /// Before the message's `<div>`: a server's `<html>`, `<head>` and `<body>` at most.
    #[default]
    Before,
    In,
    After,
}

/// The paragraph being read.
struct Open {
    /// A list's (`<li>`), else a `<div>`.
    item: bool,
    /// How an empty one is written.
    br: bool,
    /// Anything in it.
    any: bool,
}

#[derive(Default)]
struct Reader {
    out: String,
    styles: Styles,
    /// Each style's place in the palette.
    ids: HashMap<Style, u16>,
    place: Place,
    /// The look of a word with none of its own, and how a paragraph that doesn't say is lined up.
    base: Style,
    within: Align,
    quote: bool,
    list: Option<(List, u8)>,
    para: Option<Open>,
    /// The marks open in it, each with the look inside it.
    marks: Vec<(String, Style)>,
    /// The places in `out` of the no-break spaces that can stand for spaces ([`spaces`]).
    nbsp: Vec<usize>,
    /// In a tab's or no-break space's `<span>` ([`written::KEPT`]).
    kept: bool,
    /// What was read last ends in a server's line end.
    line_end: bool,
    /// Bytes of links copied ([`LINKS_MAX`]).
    links: usize,
}

impl Reader {
    fn text(&mut self, written: &str) -> Option<()> {
        let Some(open) = self.para.as_mut() else {
            // Between paragraphs: the line ends MailCraft writes.
            return written.trim_ascii().is_empty().then_some(());
        };
        if written.is_empty() {
            return Some(());
        }
        // A line end in a paragraph is a server's, which laid its HTML out in lines: with the
        // spaces beside it a space, as HTML reads it, and nothing where a paragraph starts.
        let mut read = String::new();
        if written.contains(['\r', '\n']) {
            for (i, piece) in written.split_inclusive(|c: char| !matches!(c, ' ' | '\t' | '\r' | '\n')).enumerate() {
                let words = piece.trim_start_matches([' ', '\t', '\r', '\n']);
                let gap = piece.get(..piece.len() - words.len())?;
                match gap.contains(['\r', '\n']) {
                    true if i == 0 && !open.any => {}
                    true => read.push(' '),
                    false => read.push_str(gap),
                }
                read.push_str(words);
            }
            self.line_end = written.trim_end_matches([' ', '\t']).ends_with(['\r', '\n']) && !read.is_empty();
        } else {
            read.push_str(written);
            self.line_end = false;
        }
        if open.br || read.is_empty() {
            return read.trim_ascii().is_empty().then(|| self.line_end = false);
        }
        open.any = true;
        let read = unescaped(&read)?;
        let look = self.look()?;
        let at = self.styles.chars.len();
        let mut said = String::with_capacity(read.len());
        for (n, c) in read.chars().enumerate() {
            if c == '\u{a0}' && !self.kept {
                self.nbsp.push(at + n);
            }
            said.push(if matches!(c, '\r' | '\n' | PICTURE) { ' ' } else { c });
        }
        self.push(&said, look);
        Some(())
    }

    /// How words here look; `None` past what's copied of links.
    fn look(&mut self) -> Option<Style> {
        let look = self.marks.last().map_or(&self.base, |(_, s)| s);
        self.links += look.link.as_ref().map_or(0, String::len);
        (self.links <= LINKS_MAX).then(|| look.clone())
    }

    fn push(&mut self, said: &str, look: Style) {
        let id = match self.ids.get(&look) {
            Some(id) => *id,
            None => {
                if self.styles.palette.is_empty() {
                    self.styles.palette.push(Style::default());
                    self.ids.insert(Style::default(), 0);
                }
                // A full palette gives what's new the plain style, as [`Styles::intern`].
                let next = u16::try_from(self.styles.palette.len()).ok().filter(|n| *n < u16::MAX);
                let id = if look == Style::default() { Some(0) } else { next };
                if let Some(id) = id.filter(|id| *id > 0) {
                    self.styles.palette.push(look.clone());
                    self.ids.insert(look, id);
                }
                id.unwrap_or(0)
            }
        };
        self.styles.chars.extend(said.chars().map(|_| id));
        self.out.push_str(said);
    }

    fn paragraph(&mut self, para: Para) {
        if !self.styles.paras.is_empty() {
            self.push("\n", Style::default());
        }
        self.styles.paras.push(Para { quote: self.quote, ..para });
    }

    /// A tag, `<` to before its `>`.
    fn tag(&mut self, tag: &str) -> Option<()> {
        let closing = tag.starts_with("</");
        let named = tag.get(if closing { 2 } else { 1 }..)?;
        let end = named.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(named.len());
        let name = named.get(..end).filter(|n| !n.is_empty())?.to_ascii_lowercase();
        match (closing, self.para.is_some()) {
            (true, true) => self.close_mark(&name),
            (true, false) => self.close(&name),
            (false, true) => self.mark(name, tag),
            (false, false) => self.open(&name, tag),
        }
    }

    /// A tag between paragraphs.
    fn open(&mut self, name: &str, tag: &str) -> Option<()> {
        if self.place != Place::In {
            if self.place == Place::Before && name == "div" {
                self.base = written_in(&style_alone(tag)?)?;
                self.place = Place::In;
                return Some(());
            }
            return matches!(name, "html" | "head" | "meta" | "body").then_some(());
        }
        match name {
            "div" | "li" => {
                let item = name == "li";
                let (list, indent) = match self.list {
                    Some(l) if item => l,
                    None if !item => (List::None, 0),
                    _ => return None,
                };
                let css = style_alone(tag)?;
                let own = indent_of(&css)?;
                if css.iter().any(|d| !matches!(d.prop.as_str(), "margin-left" | "text-align")) || (item && own > 0) {
                    return None;
                }
                let align = match pick(&css, "text-align") {
                    None => self.within,
                    Some("left") => Align::Left,
                    Some("center") => Align::Center,
                    Some("right") => Align::Right,
                    Some(_) => return None,
                };
                self.paragraph(Para { list, indent: indent.max(own), align, ..Default::default() });
                self.para = Some(Open { item, br: false, any: false });
            }
            "ul" | "ol" if self.list.is_none() => {
                let css = style_alone(tag)?;
                if css.iter().any(|d| d.prop != "margin-left") {
                    return None;
                }
                self.list = Some((if name == "ol" { List::Number } else { List::Bullet }, indent_of(&css)?));
            }
            // (One in a list, all of a reply made one, is of it: its numbers go on after it.)
            "hr" if only(tag, &["style"]) => {
                let (list, indent) = self.list.unwrap_or_default();
                self.paragraph(Para { rule: true, list, indent, ..Default::default() });
            }
            "blockquote" if !self.quote && self.list.is_none() && value(tag, "class").as_deref() == Some(cited::CITE_CLASS) => {
                self.quote = only(tag, &["class", "type", "style"]);
                return self.quote.then_some(());
            }
            _ => return None,
        }
        Some(())
    }

    fn close(&mut self, name: &str) -> Option<()> {
        match name {
            "html" | "head" | "body" if self.place != Place::In => {}
            "ul" if matches!(self.list, Some((List::Bullet, _))) => self.list = None,
            "ol" if matches!(self.list, Some((List::Number, _))) => self.list = None,
            "blockquote" if self.quote && self.list.is_none() => self.quote = false,
            "div" if self.place == Place::In && self.list.is_none() && !self.quote => self.place = Place::After,
            _ => return None,
        }
        Some(())
    }

    /// A tag in a paragraph: how the words after it look, a picture, or an empty line.
    fn mark(&mut self, name: String, tag: &str) -> Option<()> {
        let open = self.para.as_mut()?;
        if open.br || self.marks.len() >= DEEPEST {
            return None;
        }
        if name == "br" {
            open.br = !open.any && self.marks.is_empty() && only(tag, &[]);
            return open.br.then_some(());
        }
        open.any = true;
        self.line_end = false;
        let has: &[&str] = match name.as_str() {
            "span" => &["style"],
            "a" => &["href"],
            "img" => &["src", "width", "style"],
            _ => &[],
        };
        if !only(tag, has) {
            return None;
        }
        let mut look = self.look()?;
        match name.as_str() {
            "b" => look.bold = true,
            "i" => look.italic = true,
            "u" => look.underline = true,
            "s" => look.strike = true,
            "code" => look.mono = true,
            "span" if value(tag, "style").is_some_and(|s| s.replace(' ', "").trim_end_matches(';') == written::KEPT) => self.kept = true,
            "span" => {
                for d in &style_alone(tag)? {
                    match d.prop.as_str() {
                        "font-family" => look.font = Some(first_face(&d.value)?),
                        "font-size" => look.size = Some(points(&d.value)?),
                        "color" => look.color = Some(crate::layout::color(&d.value)?),
                        "background-color" => look.highlight = Some(crate::layout::color(&d.value)?),
                        _ => return None,
                    }
                }
            }
            "a" => look.link = Some(value(tag, "href").filter(|l| safe_link(l))?),
            "img" => {
                let src = value(tag, "src")?;
                let cid = if web_picture(&src) { src.as_str() } else { src.strip_prefix("cid:").filter(|c| !c.is_empty())? };
                look.picture = Some(cid.to_string());
                look.picture_width = value(tag, "width").and_then(|w| w.trim().parse().ok());
                self.push(&PICTURE.to_string(), look);
                return Some(());
            }
            _ => return None,
        }
        self.marks.push((name, look));
        Some(())
    }

    fn close_mark(&mut self, name: &str) -> Option<()> {
        self.kept = false;
        match self.marks.pop() {
            Some((open, _)) => (open == name).then_some(()),
            None => {
                if std::mem::take(&mut self.line_end) && self.out.ends_with(' ') {
                    self.out.pop();
                    self.styles.chars.pop();
                }
                let item = self.para.take()?.item;
                (name == if item { "li" } else { "div" }).then_some(())
            }
        }
    }
}

/// An attribute's value, its references read; `None` when it isn't there.
fn value(tag: &str, name: &str) -> Option<String> {
    let found = attributes(tag).1.into_iter().find(|a| a.name == name)?;
    unescaped(tag.get(found.value)?)
}

/// Whether a tag has no attribute but these.
fn only(tag: &str, names: &[&str]) -> bool {
    attributes(tag).1.iter().all(|a| names.contains(&a.name.as_str()))
}

/// The declarations of a tag that has a `style` or nothing; `None` for one with more, or with a
/// declaration that isn't read.
fn style_alone(tag: &str) -> Option<Vec<Decl>> {
    if !only(tag, &["style"]) {
        return None;
    }
    // (A server may write a typeface's quotes as `&quot;`.)
    let style = value(tag, "style").unwrap_or_default().replace('"', "'");
    let css = declarations(&style);
    (css.len() == style.split(';').filter(|d| !d.trim().is_empty()).count()).then_some(css)
}

/// The steps of indent a `margin-left` is: none without one, `None` for one MailCraft doesn't
/// write.
fn indent_of(css: &[Decl]) -> Option<u8> {
    let Some(margin) = pick(css, "margin-left") else { return Some(0) };
    let em: u32 = margin.strip_suffix("em")?.parse().ok()?;
    em.is_multiple_of(2).then(|| u8::try_from(em / 2).map_or(MAX_INDENT, |n| n.min(MAX_INDENT)))
}

fn points(size: &str) -> Option<u8> {
    crate::layout::font_px(size).and_then(fonts::points)
}

/// The first typeface of a list, by its name.
fn first_face(list: &str) -> Option<String> {
    font_name(list.split(',').next()?.trim().trim_matches('\''))
}

/// The typeface and size a message's text is written in ([`super::to_html_in`]), `None` for
/// MailCraft's own each: the text's own, else its tables', whose cells are written in them.
/// `None` for HTML with no such text but in its signature.
pub fn written_in_face(html: &str) -> Option<(Option<String>, Option<u8>)> {
    face_outside(html, &[crate::TABLE_CLASS, crate::SIGNATURE_CLASS]).or_else(|| face_outside(html, &[crate::SIGNATURE_CLASS]))
}

/// The typeface and size of the first text in `html` that isn't in a part marked one of `classes`.
fn face_outside(html: &str, classes: &[&str]) -> Option<(Option<String>, Option<u8>)> {
    let mut rest = std::borrow::Cow::Borrowed(html);
    let start = loop {
        let start = rest.find(written::WRITTEN_IN)?;
        let card = classes.iter().filter_map(|class| {
            let (before, _, after) = crate::split_marked(&rest, class)?;
            Some((before.len(), after))
        });
        match card.min_by_key(|(at, _)| *at) {
            Some((at, after)) if at < start => rest = after.into(),
            _ => break start,
        }
    };
    let part = rest.get(start..)?;
    let look = written_in(&style_alone(part.get(..tag_end(part.as_bytes(), 1)?)?)?)?;
    Some((look.font, look.size))
}

/// The look of the words in the `<div>` a text is written in ([`written::open`]); `None` when
/// this isn't one.
fn written_in(css: &[Decl]) -> Option<Style> {
    if css.iter().any(|d| !matches!(d.prop.as_str(), "font-family" | "font-size")) {
        return None;
    }
    let family = pick(css, "font-family")?;
    let faces: Vec<String> = family.split(',').map(|f| f.trim().trim_matches('\'').to_ascii_lowercase()).collect();
    let own = faces.len().checked_sub(FACES.len()).filter(|own| *own <= 1)?;
    if !faces.iter().skip(own).eq(FACES.iter()) {
        return None;
    }
    // (MailCraft's own typeface, chosen, is MailCraft's own.)
    let font = if own == 1 { fonts::family(family) } else { None };
    let size = font_size(Some(points(pick(css, "font-size")?)?))?;
    Some(Style { size: Some(size).filter(|s| *s != DEFAULT_SIZE), font, ..Default::default() })
}

/// `s` with its character references read: those MailCraft writes, and numbers. `None` for an `&`
/// that starts none of them.
fn unescaped(s: &str) -> Option<String> {
    let mut parts = s.split('&');
    let mut out = parts.next()?.to_string();
    for part in parts {
        let end = part.bytes().take(REFERENCE_MAX + 1).position(|b| b == b';')?;
        let name = part.get(..end)?;
        out.push(if name == "nbsp" { '\u{a0}' } else { crate::html::xml_ref_char(name)? });
        out.push_str(part.get(end + 1..)?);
    }
    Some(out)
}

#[cfg(test)]
pub(super) mod tests;
