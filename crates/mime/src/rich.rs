//! A message being written, formatted the way the person sees it: text with a style for every
//! character (bold, italic, underline, strikethrough, size, colour, highlight, link, picture)
//! and one for every paragraph (bullets or numbers, indent, alignment, or a rule).
//!
//! The text is plain (`\n` between paragraphs, U+FFFC where a picture sits), so the editor can
//! use an ordinary text box; [`Styles`] follows the text by diffing it after each change
//! ([`Styles::edit`]). Sending turns it into HTML and a plain-text twin.

use serde::{Deserialize, Serialize};

use crate::css::hex;
use crate::html::escaped;
use crate::{RichText, Span};

pub mod cited;
pub mod edited;
pub mod markup;
mod read_back;
mod table_marks;
mod written;

pub use read_back::{no_breaks_kept, read_back, read_back_in, spaces_typed, written_in_face};
pub use written::table_in_font;
pub(crate) use written::{WRITTEN_IN, blocks_written, in_our_font};

/// Where a picture sits in the text.
pub const PICTURE: char = '\u{FFFC}';

/// Font sizes offered, in points.
pub const SIZES: [u8; 12] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36];
/// The size text has unless set.
pub const DEFAULT_SIZE: u8 = 11;
/// Most indent steps.
pub(crate) const MAX_INDENT: u8 = 8;

/// How a run of characters looks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    /// Monospace (code).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mono: bool,
    /// Points; `None` is [`DEFAULT_SIZE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u8>,
    /// A typeface (pasted from Outlook: Tahoma, Calibri…); `None` is the message's own. Sent
    /// with the message; shown in the editor's font.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The `cid:` of the picture this character stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// How wide that picture is shown and sent, in CSS pixels (its height keeps its shape);
    /// `None` at its own width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_width: Option<u16>,
    /// Which of the message's tables this character stands for ([`Styles::table_runs`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<u16>,
    /// Whether this character is the signature's, as it was put in ([`Styles::signature_run`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub signed: bool,
}

/// [`Style::default`], to lend.
static PLAIN: Style = Style {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    mono: false,
    size: None,
    font: None,
    color: None,
    highlight: None,
    link: None,
    picture: None,
    picture_width: None,
    table: None,
    signed: false,
};

impl Style {
    pub fn size(&self) -> u8 {
        self.size.unwrap_or(DEFAULT_SIZE)
    }

    /// The same look without what belongs to one spot only (a picture).
    pub fn for_typing(&self) -> Style {
        Style { picture: None, picture_width: None, table: None, signed: false, ..self.clone() }
    }

    /// Whether it looks as `other` does: whose signature it is in shows nowhere.
    fn looks_as(&self, other: &Style) -> bool {
        self == other || (self.signed != other.signed && Style { signed: other.signed, ..self.clone() } == *other)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum List {
    #[default]
    None,
    Bullet,
    Number,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// How a paragraph is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Para {
    pub list: List,
    pub indent: u8,
    pub align: Align,
    /// A horizontal rule (the line above the original under a reply); its text is empty.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rule: bool,
    /// Quoted from the message answered ([`cited`]): a line at its left.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quote: bool,
}

/// The styles of a text: an index into `palette` per character, and a [`Para`] per paragraph.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Styles {
    pub chars: Vec<u16>,
    pub palette: Vec<Style>,
    pub paras: Vec<Para>,
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

impl Styles {
    /// Styles for `text` with nothing set.
    pub fn plain(text: &str) -> Styles {
        let mut s = Styles::default();
        s.fit(text);
        s
    }

    /// Make the styles match `text` (lengths), whatever happened to either.
    pub fn fit(&mut self, text: &str) {
        if self.palette.is_empty() {
            self.palette.push(Style::default());
        }
        let n = char_len(text);
        self.chars.resize(n, 0);
        let max = u16::try_from(self.palette.len().saturating_sub(1)).unwrap_or(u16::MAX);
        for c in &mut self.chars {
            if *c > max {
                *c = 0;
            }
        }
        let lines = text.split('\n').count();
        self.paras.resize(lines, Para::default());
    }

    /// The palette index of a style (added when new).
    pub fn intern(&mut self, s: Style) -> u16 {
        if self.palette.is_empty() {
            self.palette.push(Style::default());
        }
        if let Some(i) = self.palette.iter().position(|p| *p == s) {
            return u16::try_from(i).unwrap_or(0);
        }
        // A full palette (a long-lived message can collect many; restyling forgets the unused
        // ones, [`Styles::compact`]) gives what's new the plain style.
        if self.palette.len() >= usize::from(u16::MAX) {
            return 0;
        }
        self.palette.push(s);
        u16::try_from(self.palette.len() - 1).unwrap_or(0)
    }

    pub fn style(&self, i: usize) -> Style {
        self.look(i).clone()
    }

    /// The style of character `i`, not copied.
    fn look(&self, i: usize) -> &Style {
        self.chars.get(i).and_then(|c| self.palette.get(usize::from(*c))).unwrap_or(&PLAIN)
    }

    /// Whether characters `i` and `j` look the same (the same palette entry, most often).
    fn same(&self, i: usize, j: usize) -> bool {
        self.chars.get(i) == self.chars.get(j) || self.look(i).looks_as(self.look(j))
    }

    pub fn para(&self, line: usize) -> Para {
        self.paras.get(line).copied().unwrap_or_default()
    }

    /// Whether anything is styled (else the text alone says it all).
    pub fn is_plain(&self) -> bool {
        let used_plain = self.chars.iter().all(|c| self.palette.get(usize::from(*c)).is_none_or(|s| s.looks_as(&PLAIN)));
        used_plain && self.paras.iter().all(|p| *p == Para::default())
    }

    /// Follow a change of the text from `old` to `new`: the characters typed take `typing`, and
    /// new paragraphs the layout of the one they were split from.
    pub fn edit(&mut self, old: &str, new: &str, typing: &Style) {
        self.edit_at(old, new, typing, None);
    }

    /// [`Styles::edit`] knowing where the cursor ended up: typing the same character as its
    /// neighbour (a second Enter) is then put where it was typed rather than guessed.
    pub fn edit_at(&mut self, old: &str, new: &str, typing: &Style, cursor: Option<usize>) {
        self.fit(old);
        let a: Vec<char> = old.chars().collect();
        let b: Vec<char> = new.chars().collect();
        let mut prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let max_suffix = a.len().min(b.len()) - prefix;
        let mut suffix = a.iter().rev().zip(b.iter().rev()).take(max_suffix).take_while(|(x, y)| x == y).count();
        // Of the places the same change could be, the one that ends at the cursor (one of two lines
        // that read the same taken out is the one that was, not the other, which may be a table).
        // Never a bigger change than there was: the cursor may be past it (Shift+Tab at a line's
        // end takes the tab at its start, and the words between kept nothing of their look). It's
        // the editor's, so it's checked: one past the end of the text (egui 0.37 puts it there
        // after Arabic text) ran the lengths below under zero (found by the window's soak test).
        if let Some(c) = cursor
            && let Some(after) = b.len().checked_sub(c)
            && let Some(before) = (prefix + suffix).checked_sub(after).filter(|before| *before <= prefix)
            && b.get(c..) == a.get(a.len() - after..)
        {
            (prefix, suffix) = (before, after);
        }
        let removed = prefix..a.len().saturating_sub(suffix).max(prefix);
        let inserted = b.get(prefix..b.len().saturating_sub(suffix).max(prefix)).unwrap_or_default();
        let id = self.intern(typing.for_typing());
        let ids = std::iter::repeat_n(id, inserted.len());
        self.chars.splice(removed.clone(), ids);
        // Paragraphs: the line the change starts on, the breaks it removed and added.
        let line = a.get(..prefix).map_or(0, |s| s.iter().filter(|c| **c == '\n').count());
        let gone = a.get(removed).map_or(0, |s| s.iter().filter(|c| **c == '\n').count());
        let added = inserted.iter().filter(|c| **c == '\n').count();
        let base = Para { rule: false, ..self.para(line) };
        let at = (line + 1).min(self.paras.len());
        let end = (at + gone).min(self.paras.len());
        self.paras.splice(at..end, std::iter::repeat_n(base, added));
        self.fit(new);
    }

    /// Set (or with `f` returning the new style) the style of characters `range`.
    pub fn restyle(&mut self, text: &str, range: std::ops::Range<usize>, f: impl Fn(&Style) -> Style) {
        self.fit(text);
        let end = range.end.min(self.chars.len());
        // Each style used in the range is changed (and looked up in the palette) once.
        let mut changed: Vec<Option<u16>> = vec![None; self.palette.len()];
        for i in range.start.min(end)..end {
            let old = self.chars.get(i).copied().unwrap_or(0);
            let id = match changed.get(usize::from(old)).copied().flatten() {
                Some(id) => id,
                None => {
                    // A table stays one, and the signature, whatever their text would look like.
                    let next = Style { table: self.look(i).table, signed: self.look(i).signed, ..f(self.look(i)) };
                    let id = self.intern(next);
                    if let Some(slot) = changed.get_mut(usize::from(old)) {
                        *slot = Some(id);
                    }
                    id
                }
            };
            if let Some(c) = self.chars.get_mut(i) {
                *c = id;
            }
        }
        self.compact();
    }

    /// Change the paragraphs that characters `range` touch.
    pub fn relayout(&mut self, text: &str, range: std::ops::Range<usize>, f: impl Fn(&mut Para)) {
        self.fit(text);
        let (first, last) = lines_of(text, range);
        for p in self.paras.iter_mut().take(last + 1).skip(first) {
            f(p);
            p.indent = p.indent.min(MAX_INDENT);
        }
    }

    /// Forget palette entries no character uses.
    fn compact(&mut self) {
        if self.palette.len() < 64 {
            return;
        }
        let mut used = vec![false; self.palette.len()];
        used[0] = true;
        for c in &self.chars {
            if let Some(u) = used.get_mut(usize::from(*c)) {
                *u = true;
            }
        }
        let mut map = vec![0u16; self.palette.len()];
        let mut kept = Vec::new();
        for (i, s) in self.palette.iter().enumerate() {
            if used.get(i).copied().unwrap_or(false) {
                map[i] = u16::try_from(kept.len()).unwrap_or(0);
                kept.push(s.clone());
            }
        }
        for c in &mut self.chars {
            *c = map.get(usize::from(*c)).copied().unwrap_or(0);
        }
        self.palette = kept;
    }
}

/// The first and last paragraph (line) indices characters `range` touch.
pub fn lines_of(text: &str, range: std::ops::Range<usize>) -> (usize, usize) {
    let mut line = 0;
    let (mut first, mut last) = (None, 0);
    for (i, c) in text.chars().enumerate() {
        if i >= range.start && first.is_none() {
            first = Some(line);
        }
        if i < range.end.max(range.start + 1) {
            last = line;
        }
        if c == '\n' {
            line += 1;
        }
    }
    let first = first.unwrap_or(line);
    (first, last.max(first))
}

/// Whether every character in `range` passes `f` (for toggles: all bold → unbold).
pub fn all(text: &str, styles: &Styles, range: std::ops::Range<usize>, f: impl Fn(&Style) -> bool) -> bool {
    let n = char_len(text);
    let range = range.start.min(n)..range.end.min(n);
    !range.is_empty() && range.clone().all(|i| f(styles.look(i)))
}

/// The next size up (or down) from `size` in [`SIZES`].
pub fn step_size(size: u8, up: bool) -> u8 {
    if up { SIZES.iter().copied().find(|s| *s > size).unwrap_or(size) } else { SIZES.iter().rev().copied().find(|s| *s < size).unwrap_or(size) }
}

/// Whether a link will do to write: a web or mail address ([`crate::markup::safe_scheme`]), with
/// nothing in it that could end its attribute.
fn safe_link(u: &str) -> bool {
    crate::markup::safe_scheme(u.trim()) && !u.contains(['"', '<', '>'])
}

/// Paragraphs as (text, first char index).
fn paragraphs(text: &str) -> Vec<(&str, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        out.push((line, at));
        at += char_len(line) + 1;
    }
    out
}

/// One paragraph's runs as HTML, in a message whose text is `base` points and in typeface `own`
/// (as [`font_name`] writes it) where none is set.
fn para_html(line: &str, start: usize, styles: &Styles, base: Option<u8>, own: Option<&str>) -> String {
    let mut out = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let st = styles.look(start + i);
        let mut j = i + 1;
        while j < chars.len() && styles.same(start + j, start + i) && chars.get(j) != Some(&PICTURE) && chars.get(i) != Some(&PICTURE) {
            j += 1;
        }
        let run: String = chars.get(i..j).map(|c| c.iter().collect()).unwrap_or_default();
        if let Some(cid) = st.picture.as_ref().filter(|_| run.starts_with(PICTURE)) {
            let width = st.picture_width.map(|w| format!(" width=\"{w}\"")).unwrap_or_default();
            // One on the web (quoted from a message) by its address; the message's own by `cid:`.
            let src = if web_picture(cid) { escaped(cid) } else { format!("cid:{}", escaped(cid)) };
            out.push_str(&format!("<img src=\"{src}\"{width} style=\"max-width:100%\">"));
            i = j;
            continue;
        }
        let mut h = written::words(&chars, i..j);
        if st.mono {
            h = format!("<code>{h}</code>");
        }
        if st.strike {
            h = format!("<s>{h}</s>");
        }
        if st.underline {
            h = format!("<u>{h}</u>");
        }
        if st.italic {
            h = format!("<i>{h}</i>");
        }
        if st.bold {
            h = format!("<b>{h}</b>");
        }
        let mut css = Vec::new();
        // The message's own typeface isn't written again (a draft opened again has it on every
        // word, issue #323).
        if let Some(f) = st
            .font
            .as_ref()
            .map(|f| f.replace(|c: char| !(c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')), ""))
            .filter(|f| !f.trim().is_empty() && Some(f.trim()) != own)
        {
            css.push(format!("font-family:'{}',sans-serif", f.trim()));
        }
        if let Some(sz) = st.size.filter(|s| Some(*s) != base) {
            css.push(format!("font-size:{sz}pt"));
        }
        if let Some(c) = st.color {
            css.push(format!("color:{}", hex(c)));
        }
        if let Some(c) = st.highlight {
            css.push(format!("background-color:{}", hex(c)));
        }
        if !css.is_empty() {
            h = format!("<span style=\"{}\">{h}</span>", css.join("; "));
        }
        if let Some(l) = st.link.as_ref().filter(|l| safe_link(l)) {
            h = format!("<a href=\"{}\">{h}</a>", escaped(l.trim()));
        }
        out.push_str(&h);
        i = j;
    }
    out
}

/// A typeface's name as it goes in a style: letters, digits, spaces, `-` and `_` (nothing that
/// could end the quotes or the attribute), at most [`FONT_NAME_MAX`] characters; `None` if
/// nothing's left.
pub fn font_name(name: &str) -> Option<String> {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(FONT_NAME_MAX).collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_string())
}

/// The longest typeface name kept.
pub const FONT_NAME_MAX: usize = 64;

/// A size text can be written in: one of [`SIZES`], else `None`.
pub fn font_size(size: Option<u8>) -> Option<u8> {
    size.filter(|z| SIZES.contains(z))
}

/// How paragraph `p` is laid out, in what lines up its text as `within`.
fn para_css(p: &Para, within: Align) -> String {
    let mut css = Vec::new();
    if p.indent > 0 {
        css.push(format!("margin-left:{}em", u32::from(p.indent) * 2));
    }
    match p.align {
        Align::Left if within == Align::Left => {}
        Align::Left => css.push("text-align:left".into()),
        Align::Center => css.push("text-align:center".into()),
        Align::Right => css.push("text-align:right".into()),
    }
    if css.is_empty() { String::new() } else { format!(" style=\"{}\"", css.join("; ")) }
}

/// The message as HTML: a `<div>` per paragraph (as Outlook writes them), lists grouped, rules
/// as `<hr>`, pictures by `cid:`.
pub fn to_html(text: &str, styles: &Styles) -> String {
    to_html_in(text, styles, None, None)
}

/// [`to_html`], its text in typeface `font` and `size` points where none is set on it (issues
/// #166 and #267: the font and size chosen for new messages), else in MailCraft's own.
pub fn to_html_in(text: &str, styles: &Styles, font: Option<&str>, size: Option<u8>) -> String {
    let base = font_size(size).unwrap_or(DEFAULT_SIZE);
    lines_html(text, styles, written::open(font, size), Some(base), font.and_then(font_name), Align::Left)
}

/// [`to_html`], where what it goes in lines up its text as `within` (a cell of the original under
/// a reply): a paragraph lined up otherwise says so, one at the left too.
pub fn to_html_within(text: &str, styles: &Styles, within: Align) -> String {
    lines_html(text, styles, written::open(None, None), Some(DEFAULT_SIZE), None, within)
}

/// A text in a table's cell as HTML, in MailCraft's own typeface and size until the message it's
/// in goes out ([`table_in_font`]): each size set on it written, MailCraft's own too. The cell
/// lines up its text as `within`.
pub(crate) fn cell_html(text: &str, styles: &Styles, within: Align) -> String {
    lines_html(text, styles, written::open(None, None), None, None, within)
}

/// The lines of `text` as HTML in the `<div>` that `out` opens. The typeface `own` and the size
/// `base` are the `<div>`'s: not written on a word again.
fn lines_html(text: &str, styles: &Styles, mut out: String, base: Option<u8>, own: Option<String>, within: Align) -> String {
    let mut st = styles.clone();
    st.fit(text);
    let mut open: Option<(List, u8)> = None;
    let mut quoted = false;
    for (n, (line, start)) in paragraphs(text).into_iter().enumerate() {
        let p = st.para(n);
        let want = (p.list != List::None).then_some((p.list, p.indent));
        if p.quote != quoted {
            if let Some((l, _)) = open.take() {
                out.push_str(if l == List::Number { "</ol>\n" } else { "</ul>\n" });
            }
            out.push_str(&if p.quote { cited::open() } else { cited::CLOSE.to_string() });
            quoted = p.quote;
        }
        if want != open {
            if let Some((l, _)) = open.take() {
                out.push_str(if l == List::Number { "</ol>\n" } else { "</ul>\n" });
            }
            if let Some((l, ind)) = want {
                let margin = if ind > 0 { format!(" style=\"margin-left:{}em\"", u32::from(ind) * 2) } else { String::new() };
                out.push_str(&format!("{}{margin}>\n", if l == List::Number { "<ol" } else { "<ul" }));
                open = want;
            }
        }
        let body = para_html(line, start, &st, base, own.as_deref());
        if p.rule {
            out.push_str("<hr style=\"border:none; border-top:1px solid #e1e1e1; margin:0.5em 0\">\n");
        } else if open.is_some() {
            out.push_str(&format!("<li{}>{}</li>\n", para_css(&Para { indent: 0, ..p }, within), if body.is_empty() { "<br>".into() } else { body }));
        } else {
            out.push_str(&format!("<div{}>{}</div>\n", para_css(&p, within), if body.is_empty() { "<br>".into() } else { body }));
        }
    }
    if let Some((l, _)) = open {
        out.push_str(if l == List::Number { "</ol>\n" } else { "</ul>\n" });
    }
    if quoted {
        out.push_str(cited::CLOSE);
    }
    out.push_str("</div>\n");
    out
}

/// The message as plain text: bullets and numbers written out, indents as spaces, rules as a
/// line of underscores, links after their text, pictures by name, `> ` before what's quoted.
pub fn to_text(text: &str, styles: &Styles) -> String {
    let mut st = styles.clone();
    st.fit(text);
    let mut out = Vec::new();
    let mut number = 0u32;
    for (n, (line, start)) in paragraphs(text).into_iter().enumerate() {
        let p = st.para(n);
        if p.rule {
            out.push(crate::markup::RULE.to_string());
            continue;
        }
        number = if p.list == List::Number { number + 1 } else { 0 };
        let indent = "    ".repeat(usize::from(p.indent));
        let mark = match p.list {
            List::None => String::new(),
            List::Bullet => "• ".into(),
            List::Number => format!("{number}. "),
        };
        let mut s = String::new();
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let style = st.look(start + i);
            let mut j = i + 1;
            while j < chars.len() && st.same(start + j, start + i) {
                j += 1;
            }
            let run: String = chars.get(i..j).map(|c| c.iter().collect()).unwrap_or_default();
            s.push_str(&run.replace(PICTURE, "[picture]"));
            if let Some(l) = style.link.as_ref().filter(|l| safe_link(l) && l.trim() != run.trim() && l.strip_prefix("mailto:") != Some(run.trim())) {
                s.push_str(&format!(" <{}>", l.trim()));
            }
            i = j;
        }
        let quote = if p.quote { "> " } else { "" };
        out.push(format!("{quote}{indent}{mark}{s}"));
    }
    out.join("\n")
}

/// [`to_text`] without its pictures, nor its links' addresses: a signature's own text.
pub fn words_alone(text: &str, styles: &Styles) -> String {
    let mut st = styles.clone();
    st.palette.iter_mut().for_each(|s| s.link = None);
    to_text(&text.replace(PICTURE, "\0"), &st).replace('\0', "")
}

/// A received message's formatted body as editable text and styles (to reply or carry on a
/// draft with its formatting).
pub fn from_rich(lines: &RichText) -> (String, Styles) {
    editable(lines, false)
}

/// [`from_rich`] for a message MailCraft wrote ([`crate::written_rich`]: a draft opened again),
/// each run in the typeface and size it was written in (issue #323: it came back in MailCraft's
/// own font).
pub fn from_written(lines: &RichText) -> (String, Styles) {
    editable(lines, true)
}

/// `lines` as editable text and styles, in their typefaces and sizes when `fonts`.
fn editable(lines: &RichText, fonts: bool) -> (String, Styles) {
    let mut text = String::new();
    let mut styles = Styles::plain("");
    styles.chars.clear();
    styles.paras.clear();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            text.push('\n');
            styles.chars.push(0);
        }
        styles.paras.push(Para::default());
        for sp in line {
            let mut st = span_style(sp, fonts);
            // A picture in the message stays one (a reply or forward sends it on); one on the
            // web stays one by its address, never loaded (issue #10).
            let cid = sp
                .image
                .as_deref()
                .and_then(|s| match s.get(..4) {
                    Some(p) if p.eq_ignore_ascii_case("cid:") => s.get(4..),
                    _ if web_picture(s) => Some(s),
                    _ => None,
                })
                .filter(|c| !c.is_empty());
            if let Some(cid) = cid {
                st.picture = Some(cid.to_string());
                st.picture_width = match sp.image_size.as_ref().and_then(|s| s.width) {
                    Some(crate::layout::Width::Px(w)) => u16::try_from(w).ok(),
                    _ => None,
                };
            }
            let id = styles.intern(st);
            let t = if cid.is_some() {
                PICTURE.to_string()
            } else if sp.image.is_some() && sp.text.trim().is_empty() {
                "[picture]".to_string()
            } else if sp.rise == crate::Rise::Sup && sp.text.chars().all(|c| c.is_ascii_digit()) {
                // Digits raised stay so in text that has no raised words (a price's cents).
                sp.text.chars().filter_map(|c| c.to_digit(10)).filter_map(|d| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(d as usize)).collect()
            } else {
                sp.text.replace(['\n', PICTURE], " ")
            };
            for _ in t.chars() {
                styles.chars.push(id);
            }
            text.push_str(&t);
        }
    }
    styles.fit(&text);
    (text, styles)
}

fn span_style(sp: &Span, fonts: bool) -> Style {
    let heading = match sp.heading {
        1 => Some(20),
        2 => Some(16),
        3 => Some(14),
        4..=6 => Some(12),
        _ => None,
    };
    Style {
        bold: sp.bold || sp.heading > 0,
        italic: sp.italic,
        strike: sp.strike,
        mono: sp.code,
        color: sp.color,
        highlight: sp.background,
        link: sp.link.clone().filter(|l| safe_link(l)),
        // In the typeface and size it was written in, when asked (issue #323: a draft opened
        // again came back in MailCraft's own).
        font: sp.font.as_deref().and_then(font_name).filter(|_| fonts),
        size: heading.or_else(|| sp.size.filter(|_| fonts).and_then(|px| crate::html::fonts::points(f32::from(px)))),
        ..Default::default()
    }
}

/// Text written with light marks (`**bold**`, `*italic*`, `~~struck~~`, `` `code` ``,
/// `[text](url)`, `![name](cid:…)`, `# ` headings, `- ` bullets, `1. ` numbers, `> ` quotes, a
/// line of underscores for a rule), as text and styles: for agents and the command line.
pub fn from_markup(marked: &str) -> (String, Styles) {
    use crate::markup::{Block, Inline, block, inlines};
    let mut text = String::new();
    let mut styles = Styles::plain("");
    styles.chars.clear();
    styles.paras.clear();
    let push = |text: &mut String, styles: &mut Styles, s: &str, st: Style| {
        let id = styles.intern(st);
        for _ in s.chars() {
            styles.chars.push(id);
        }
        text.push_str(s);
    };
    for (n, line) in marked.replace("\r\n", "\n").split('\n').enumerate() {
        if n > 0 {
            push(&mut text, &mut styles, "\n", Style::default());
        }
        let (b, start) = block(line);
        let mut para = Para::default();
        let mut base = Style::default();
        match b {
            Block::Heading(h) => {
                base.bold = true;
                base.size = Some(match h {
                    1 => 20,
                    2 => 16,
                    _ => 14,
                });
            }
            Block::Bullet => para.list = List::Bullet,
            Block::Numbered => para.list = List::Number,
            Block::Quote => {
                para.indent = 1;
                base.color = Some([0x55, 0x55, 0x55]);
            }
            Block::Rule => para.rule = true,
            Block::Para | Block::SigDash | Block::Blank => {}
        }
        styles.paras.push(para);
        if para.rule {
            continue;
        }
        let content = if b == Block::SigDash { line } else { line.get(start..).unwrap_or("") };
        for piece in inlines(content) {
            let (s, st) = match piece {
                Inline::Text(s) => (s.to_string(), base.clone()),
                Inline::Bold(s) => (s.to_string(), Style { bold: true, ..base.clone() }),
                Inline::Italic(s) => (s.to_string(), Style { italic: true, ..base.clone() }),
                Inline::Strike(s) => (s.to_string(), Style { strike: true, ..base.clone() }),
                Inline::Code(s) => (s.to_string(), Style { mono: true, ..base.clone() }),
                Inline::Link { text, url } => (text.to_string(), Style { link: Some(url.to_string()), ..base.clone() }),
                Inline::Url(u) => (u.to_string(), Style { link: Some(u.to_string()), ..base.clone() }),
                Inline::Picture { src, .. } => match src.strip_prefix("cid:") {
                    Some(cid) => (PICTURE.to_string(), Style { picture: Some(cid.to_string()), ..base.clone() }),
                    None => (String::new(), base.clone()),
                },
            };
            push(&mut text, &mut styles, &s, st);
        }
    }
    styles.fit(&text);
    (text, styles)
}

/// Whether a picture's address is on the web (`https:`), not in the message.
pub fn web_picture(src: &str) -> bool {
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The `cid:`s of the pictures in a text (and the addresses of pictures on the web it quotes).
pub fn pictures(text: &str, styles: &Styles) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if c == PICTURE
            && let Some(cid) = styles.style(i).picture
            && !v.contains(&cid)
        {
            v.push(cid);
        }
    }
    v
}

/// Characters `range` of a styled text, with their styles and their paragraphs' layout.
pub fn slice(text: &str, styles: &Styles, range: std::ops::Range<usize>) -> (String, Styles) {
    let n = char_len(text);
    let range = range.start.min(n)..range.end.min(n).max(range.start.min(n));
    let part: String = text.chars().skip(range.start).take(range.end - range.start).collect();
    let mut out = Styles { chars: Vec::new(), palette: styles.palette.clone(), paras: Vec::new() };
    let mut full = styles.clone();
    full.fit(text);
    out.chars = full.chars.get(range.clone()).map(<[u16]>::to_vec).unwrap_or_default();
    let (first, _) = lines_of(text, range.start..range.start);
    let lines = part.split('\n').count();
    out.paras = (first..first + lines).map(|l| full.para(l)).collect();
    out.fit(&part);
    (part, out)
}

/// Put `add` (text and styles) in place of characters `range` of `text`: the paragraph it goes
/// into keeps its layout, as text pasted into a line does.
pub fn splice(text: &mut String, styles: &mut Styles, range: std::ops::Range<usize>, add: &str, add_styles: &Styles) {
    let n = char_len(text);
    let (start, end) = (range.start.min(n), range.end.min(n).max(range.start.min(n)));
    let (mut out, mut out_styles) = slice(text, styles, 0..start);
    let (rest, rest_styles) = slice(text, styles, end..n);
    append(&mut out, &mut out_styles, add, add_styles);
    append(&mut out, &mut out_styles, &rest, &rest_styles);
    *text = out;
    *styles = out_styles;
}

/// Append `add` (text and styles) to `text` and `styles`.
pub fn append(text: &mut String, styles: &mut Styles, add: &str, add_styles: &Styles) {
    styles.fit(text);
    append_to_fitted(text, styles, add, add_styles);
}

/// [`append`] to `styles` that fit `text` already (as [`append`] leaves them): only what's added
/// is fitted, and they fit what they make. Many pieces appended one after another (a quoted
/// newsletter's cells) fitted all of what was gathered twice for each: 0.14 s for 1,500 cells.
pub fn append_to_fitted(text: &mut String, styles: &mut Styles, add: &str, add_styles: &Styles) {
    if styles.palette.is_empty() {
        styles.palette.push(Style::default());
    }
    let mut other = add_styles.clone();
    other.fit(add);
    let map: Vec<u16> = other.palette.iter().map(|s| styles.intern(s.clone())).collect();
    // The paragraph `text` ends in continues with `add`'s first: an empty, unformatted one takes
    // its layout, any other keeps its own.
    let mut paras = other.paras.into_iter();
    if let (Some(first), Some(last)) = (paras.next(), styles.paras.last_mut())
        && (text.ends_with('\n') || text.is_empty())
        && *last == Para::default()
    {
        *last = first;
    }
    styles.paras.extend(paras);
    styles.chars.extend(other.chars.iter().map(|c| map.get(usize::from(*c)).copied().unwrap_or(0)));
    text.push_str(add);
}

#[cfg(test)]
mod tests;
