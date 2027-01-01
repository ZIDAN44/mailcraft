//! The original under a reply or forward written in HTML, kept as it came: shown under the text
//! as the reading pane shows it (its columns, colours and pictures) and edited where it stands,
//! each block of its text (a table's cell, a box over a picture) a text of its own, as Outlook
//! lets the original be changed in place. Sent after the text: as its own HTML while nothing in
//! it was changed, else its layout written out again around the changed text.

use std::collections::BTreeMap;

use mime::layout::{Block, cell_text, lined_up, text_blocks};
use mime::rich::{self, Styles, cited, edited};

use super::*;

/// The original under a reply or forward, as it came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    /// The message quoted: its pictures, those behind its boxes too, are shown from it.
    pub key: MessageKey,
    /// That message as the reading pane shows it.
    pub parsed: mime::Parsed,
    /// Its parts as laid out (its tables and the text in them, or its text as one block), the
    /// pictures in its text under this message's `cid:`s ([`Compose::inline`]).
    pub blocks: Vec<Block>,
    /// Its HTML as it came ([`mime::quote_html`]), sent while nothing in it was changed.
    pub html: String,
    /// Each picture's address in the message, and the `cid:` it goes under.
    pub given: Vec<(String, String)>,
    /// The blocks of text changed here, by their place ([`text_blocks`]): text and styles.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub edits: BTreeMap<usize, (String, Styles)>,
    /// It's quoted (issue #572): a line at its left, but beside what's written between its
    /// paragraphs ([`mime::rich::cited`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quoted: bool,
}

impl Quote {
    /// The quote of message `key` (`original` as it's shown, `parsed` its copy whose pictures
    /// were given this message's `cid:`s, `given` the addresses they were given for), from its
    /// HTML as written; `None` for mail with no HTML.
    pub fn of(key: MessageKey, original: mime::Parsed, parsed: &mime::Parsed, given: &[(String, String)], html: &str) -> Option<Quote> {
        if !parsed.had_html || parsed.rich.is_empty() || html.trim().is_empty() {
            return None;
        }
        let blocks = if parsed.layout.is_empty() { vec![Block::Text(parsed.rich.clone())] } else { parsed.layout.clone() };
        Some(Quote {
            key,
            parsed: original,
            blocks,
            html: cited::unmarked(&mime::quote_html(html, given, &parsed.trackers.pictures)),
            given: given.to_vec(),
            edits: BTreeMap::new(),
            quoted: false,
        })
    }

    /// The original of a reply saved with it (`html`, what [`Quote::html`] gave), of message
    /// `key` parsed as `p`.
    pub(crate) fn reopened(key: MessageKey, p: &mime::Parsed, html: String) -> Quote {
        if let Some(changed) = edited::read(&html) {
            let parsed = mime::with_html(p, &html);
            let edits = changed.texts.into_iter().collect();
            return Quote { key, parsed, blocks: changed.blocks, html, quoted: changed.quoted, edits, ..Default::default() };
        }
        let (html, quoted, own) = match cited::unquoted(&html) {
            Some((html, own)) => (html, true, own),
            None => (html, false, false),
        };
        let parsed = mime::with_html(p, &html);
        let blocks = if parsed.layout.is_empty() { vec![Block::Text(parsed.rich.clone())] } else { parsed.layout.clone() };
        let mut q = Quote { key, parsed, blocks, html, quoted, ..Default::default() };
        if own {
            // One's own words in it, marked in its text.
            for (n, (text, styles)) in q.cell_texts().into_iter().enumerate() {
                if let Some((text, mut styles, lines)) = cited::take_marks(&text, &styles) {
                    for (para, mine) in styles.paras.iter_mut().zip(lines) {
                        para.quote &= !mine;
                    }
                    q.edits.insert(n, (text, styles));
                }
            }
            q.html = q.html.replace(cited::MARK, "");
        }
        q
    }

    /// Which blocks of text stand in the original itself, not in a table's cell: what's written
    /// between their paragraphs can stand outside the quote.
    pub fn outer(&self) -> Vec<bool> {
        let mut out = Vec::new();
        for b in &self.blocks {
            match b {
                Block::Text(_) => out.push(true),
                Block::Table(_) => out.resize(out.len() + text_blocks(std::slice::from_ref(b)).len(), false),
            }
        }
        out
    }

    /// How many blocks of text it has.
    pub fn cells(&self) -> usize {
        text_blocks(&self.blocks).len()
    }

    /// Block of text `n` as text and styles to edit: as changed here, else as it came.
    pub fn cell(&self, n: usize) -> Option<(String, Styles)> {
        if let Some(e) = self.edits.get(&n) {
            return Some(e.clone());
        }
        let (lines, align) = *text_blocks(&self.blocks).get(n)?;
        let (text, mut styles) = unedited(lines, align);
        styles.set_quoted(self.quoted && self.outer().get(n) == Some(&true));
        Some((text, styles))
    }

    /// Every block of text as [`Quote::cell`] gives it, in one walk of its layout (the editor
    /// draws them all each frame: a walk for each took 4 ms a frame for 600 of them).
    pub fn cell_texts(&self) -> Vec<(String, Styles)> {
        text_blocks(&self.blocks)
            .into_iter()
            .zip(self.outer())
            .enumerate()
            .map(|(n, ((lines, align), outer))| {
                self.edits.get(&n).cloned().unwrap_or_else(|| {
                    let (text, mut styles) = unedited(lines, align);
                    styles.set_quoted(self.quoted && outer);
                    (text, styles)
                })
            })
            .collect()
    }

    /// Its text, for the plain-text twin: each block of text on lines of its own.
    pub fn text(&self) -> String {
        let cells = self.cell_texts().into_iter().zip(self.outer()).filter(|((t, _), _)| !t.trim().is_empty());
        cells
            .map(|((t, mut s), outer)| {
                if self.quoted && !outer {
                    s.set_quoted(true);
                }
                let (t, s) = edited::struck(&t, &s);
                rich::to_text(&t, &s)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Its HTML as it goes out: as it came, or with its changed text written into its layout.
    pub fn html(&self) -> String {
        if self.edits.is_empty() {
            return if self.quoted { cited::quoted(&self.html) } else { self.html.clone() };
        }
        // Pictures behind its boxes under this message's `cid:`s, as the HTML that came; its texts
        // kept apart from that, as they're written, to be read again ([`edited`]).
        let mut apart = edited::Apart::default();
        let out = self.changed_html(&mut |html, more| apart.keep(html, more));
        apart.back(&mime::quote_html(&out, &self.given, &[])).unwrap_or_else(|| {
            let out = self.changed_html(&mut |html, _| html.to_string());
            mime::quote_html(&out, &self.given, &[])
        })
    }

    /// Its layout written out around its texts, each as `put` gives it: its HTML, and whether it's
    /// more of the same text.
    fn changed_html(&self, put: Put) -> String {
        let cells = self.cell_texts();
        let aligned: Vec<rich::Align> = text_blocks(&self.blocks).into_iter().map(|(_, align)| lined_up(align)).collect();
        let text = |n: usize, put: Put| {
            let Some((t, s)) = cells.get(n) else { return String::new() };
            put(&rich::to_html_within(t, s, aligned.get(n).copied().unwrap_or_default()), false)
        };
        if !self.quoted {
            return mime::layout::to_html(&self.blocks, &mut |n| text(n, put));
        }
        // Quoted, one's own words between its paragraphs outside the quote.
        let (mut out, mut part, mut n) = (String::new(), String::new(), 0usize);
        for b in &self.blocks {
            let here = std::slice::from_ref(b);
            if matches!(b, Block::Table(_)) {
                part.push_str(&mime::layout::to_html(here, &mut |i| text(n + i, put)));
            } else if let Some((t, s)) = cells.get(n) {
                for (i, (quoted, t, s)) in cited::runs(t, s).into_iter().enumerate() {
                    let html = rich::to_html(&t, &s);
                    if quoted {
                        part.push_str(&put(&html, i > 0));
                        continue;
                    }
                    if !part.is_empty() {
                        out.push_str(&cited::quoted(&std::mem::take(&mut part)));
                    }
                    out.push_str(&put(&cited::own_words(&html), i > 0));
                }
            }
            n += text_blocks(here).len();
        }
        if !part.is_empty() {
            out.push_str(&cited::quoted(&part));
        }
        out
    }

    /// The `cid:`s of the pictures it shows (their pictures go with the message).
    pub fn picture_cids(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        let edited = self.edits.values().flat_map(|(t, s)| rich::pictures(t, s));
        for cid in self.given.iter().map(|(_, c)| c.clone()).chain(edited) {
            if !v.contains(&cid) {
                v.push(cid);
            }
        }
        v
    }
}

/// A text of the original as it came, to write in.
fn unedited(lines: &mime::RichText, align: mime::layout::Align) -> (String, Styles) {
    let (text, styles) = cell_text(lines, align);
    edited::unstruck(text, styles)
}

/// What a text goes out as, from its HTML and whether it's more of the same text.
type Put<'a> = &'a mut dyn FnMut(&str, bool) -> String;

/// Whether two texts with their styles read and look the same (their styles' palettes may be
/// laid out differently).
pub fn same((a, sa): &(String, Styles), (b, sb): &(String, Styles)) -> bool {
    let n = a.chars().count();
    let lines = a.split('\n').count();
    a == b && (0..n).all(|i| sa.style(i) == sb.style(i)) && (0..lines).all(|l| sa.para(l) == sb.para(l))
}

impl Compose {
    /// What [`Compose::bodies`] gives (`text`, `html`, `pictures`), with the quote after it: its
    /// HTML and pictures, and its text in the plain-text twin.
    pub(super) fn with_quote(
        &self,
        (text, html, mut pictures): (String, Option<String>, Vec<mime::InlinePicture>),
    ) -> (String, Option<String>, Vec<mime::InlinePicture>) {
        let Some(q) = &self.quote else { return (text, html, pictures) };
        let text = format!("{text}\n\n{}", q.text());
        if self.plain {
            return (text, None, Vec::new());
        }
        let mut out = html.unwrap_or_else(|| {
            let mut styles = self.styles.clone();
            styles.fit(&self.body);
            rich::to_html_in(&self.body, &styles, self.font.as_deref(), self.size)
        });
        let quoted = q.html();
        // Marked, so a message taken back to change (from the Outbox) has it as it was.
        out.push_str(&format!("<div class=\"{}\">{quoted}</div>\n", mime::QUOTE_CLASS));
        for p in self.inline.iter().filter(|p| quoted.contains(&format!("cid:{}", p.cid))) {
            if !pictures.iter().any(|x| x.cid == p.cid) {
                pictures.push(p.clone());
            }
        }
        (text, Some(out), pictures)
    }

    /// Do `f` with block of text `n` of the quote standing in for the text (as the editor and
    /// commands change the text), then keep what it changed in it. `None` when there's no such
    /// block.
    pub fn in_quote_cell<R>(&mut self, n: usize, f: impl FnOnce(&mut Compose) -> R) -> Option<R> {
        let q = self.quote.take()?;
        let Some((text, styles)) = q.cell(n) else {
            self.quote = Some(q);
            return None;
        };
        let body = std::mem::replace(&mut self.body, text);
        let own = std::mem::replace(&mut self.styles, styles);
        // None of the message's tables stands in it.
        let tables = std::mem::take(&mut self.tables);
        let r = f(self);
        self.tables = tables;
        let text = std::mem::replace(&mut self.body, body);
        let styles = std::mem::replace(&mut self.styles, own);
        self.quote = Some(q);
        self.set_quote_cell(n, text, styles);
        Some(r)
    }

    /// Block of text `n` of the quote is now `text` with `styles` (kept only when it changed).
    pub fn set_quote_cell(&mut self, n: usize, text: String, styles: Styles) {
        self.set_quote_cells(vec![(n, text, styles)]);
    }

    /// [`Compose::set_quote_cell`] for each of these blocks (each drawn in the editor, every
    /// frame): what's there read once, and one exactly as it was taken for unchanged at once.
    pub fn set_quote_cells(&mut self, cells: Vec<(usize, String, Styles)>) {
        let Some(q) = self.quote.as_ref() else { return };
        let was = q.cell_texts();
        let mut changed = Vec::new();
        for (n, text, mut styles) in cells {
            styles.fit(&text);
            let now = (text, styles);
            if was.get(n).is_some_and(|was| *was != now && !same(was, &now)) {
                changed.push((n, now));
            }
        }
        if changed.is_empty() {
            return;
        }
        if let Some(q) = self.quote.as_mut() {
            Arc::make_mut(q).edits.extend(changed);
        }
    }
}
