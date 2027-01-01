//! HTML mail as text and as rich text: pasted and received HTML, its pictures, headings, links.

use super::*;
use std::collections::{HashMap, VecDeque};

mod body;
mod deep;
mod entities;
pub(crate) mod fonts;
mod footers;
pub(crate) mod hidden;
mod lines;
pub(crate) mod link_color;
pub(crate) mod marks;
mod outlook;
mod page;
mod plain;
mod quote;
mod scripts;
mod signature;
mod tags;
pub use body::SeenText;
pub(crate) use body::{html_bodies, seen_text, shown_text};
pub(crate) use deep::COPIED;
pub(crate) use entities::{Refs, decode_refs, escaped};
pub use entities::{decode_xml_refs, xml_ref_char};
pub(crate) use footers::footers_last;
use lines::{bullet, heading_gap, heading_of, line_spans, table_rules};
use mailcraft_model::work;
#[doc(hidden)]
pub use outlook::as_outlook_reads;
pub(crate) use outlook::{HIDDEN_RULE, OUTLOOK_MARK, OUTLOOK_TABLE, OutlookCopy, marked_hidden, mso_hidden, outlook_copy};
use page::no_page_background;
pub use plain::{draft_text, written_by};
pub(crate) use plain::{html_whole, joined_lines, plain_body, readable_headers};
pub use quote::*;
use scripts::scripts_split;
pub(crate) use scripts::{SIZE_END, TYPEFACE_END, mark_scripts, plain_scripts, size_mark, typeface_mark};
pub use signature::*;
pub(crate) use tags::{Attribute, attribute, attributes, number, tag_end, void};

/// Most lines kept of a rich rendering (the rest is shown as text).
pub(super) const RICH_MAX_LINES: usize = 20_000;

/// A picture's size as the message sets it, by its `width` and `height` or its style's (CSS
/// pixels; a width can be a share of the space it's in), as Outlook and browsers show it: a
/// picture twice as big as it says (a sharp one for screens that have the pixels) shows at the
/// size it says, and the layout around it stays as it was made (issue #10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ImageSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<layout::Width>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// `max-width` in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u32>,
}

/// Most pictures whose sizes are read from one piece of HTML.
const MAX_SIZED: usize = 2000;

/// A length in CSS pixels (`300`, `300px`, `225pt`, `3.125in`), at most 4000; `None` for anything
/// else (`auto`, `50%`).
fn css_px(v: &str) -> Option<u32> {
    layout::length_px(v).map(|n| n.min(4000.0) as u32)
}

/// The size each `<img>` of `html` sets, in order, with its address (`src`).
pub(super) fn picture_sizes(html: &str) -> Vec<(String, ImageSize)> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        from = end + 1;
        let tag = html.get(start..end).unwrap_or("");
        let Some(src) = tag_attr(tag, "src").map(str::trim).filter(|s| !s.is_empty()) else { continue };
        let style = tag_attr(tag, "style").map(css::declarations).unwrap_or_default();
        let css = |prop: &str| css::pick(&style, prop);
        // The style's size wins over the attributes', as in a browser.
        let width = css("width").and_then(|w| {
            let w = w.trim();
            match w.strip_suffix('%') {
                Some(p) => p.trim().parse::<f32>().ok().filter(|p| p.is_finite() && *p > 0.0).map(|p| layout::Width::Percent(p.min(100.0) as u8)),
                None => css_px(w).map(layout::Width::Px),
            }
        });
        let width = width.or_else(|| {
            let w = tag_attr(tag, "width")?.trim();
            match w.strip_suffix('%') {
                Some(p) => p.trim().parse::<f32>().ok().filter(|p| p.is_finite() && *p > 0.0).map(|p| layout::Width::Percent(p.min(100.0) as u8)),
                None => css_px(w).map(layout::Width::Px),
            }
        });
        let height = css("height").and_then(css_px).or_else(|| tag_attr(tag, "height").and_then(css_px));
        let max_width = css("max-width").and_then(css_px);
        out.push((src.to_string(), ImageSize { width, height, max_width }));
        if out.len() >= MAX_SIZED {
            break;
        }
    }
    out
}

/// Each picture of `lines` given the size its `<img>` sets: the pictures with one address in
/// turn, in order (the converter keeps them in the order they're written).
fn size_pictures(lines: &mut RichText, sizes: Vec<(String, ImageSize)>) {
    if sizes.is_empty() {
        return;
    }
    let mut by_src: HashMap<String, VecDeque<ImageSize>> = HashMap::new();
    for (src, size) in sizes {
        by_src.entry(src).or_default().push_back(size);
    }
    let mut last: HashMap<String, ImageSize> = HashMap::new();
    for sp in lines.iter_mut().flatten() {
        let Some(src) = sp.image.as_deref().map(str::trim) else { continue };
        let size = by_src.get_mut(src).and_then(VecDeque::pop_front).or_else(|| last.get(src).copied());
        if let Some(size) = size {
            last.insert(src.to_string(), size);
            sp.image_size = (size != ImageSize::default()).then_some(size);
        }
    }
}

/// Word's and Outlook's paragraphs (`class=MsoNormal`) have no space between them (their style
/// sheet, which a copied fragment leaves behind, says so): as lines, not paragraphs.
pub(super) fn word_paragraphs(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("mso") {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(off) = lower.get(i..).and_then(|rest| rest.find('<')) {
        let at = i + off;
        out.push_str(html.get(i..at).unwrap_or(""));
        let tag = lower.get(at..).unwrap_or("");
        let after = |n: usize| tag.as_bytes().get(n).is_none_or(|c| c.is_ascii_whitespace() || matches!(c, b'>' | b'/'));
        if tag.starts_with("<p") && after(2) {
            out.push_str("<div");
            i = at + 2;
        } else if tag.starts_with("</p") && after(3) {
            out.push_str("</div");
            i = at + 3;
        } else {
            out.push('<');
            i = at + 1;
        }
    }
    out.push_str(html.get(i..).unwrap_or(""));
    out
}

/// HTML pasted from another program (a signature copied from Outlook or Word, part of a web
/// page) as text and styles to put into a message: its formatting and links, without pictures
/// (they'd point at the other program's files or the web) or the empty lines around it.
pub fn pasted_html(html: &str) -> (String, rich::Styles) {
    let (marked, fonts) = fonts::mark(&word_paragraphs(html));
    let mut lines = pasted_rich(&marked);
    for line in &mut lines {
        line.retain(|sp| sp.image.is_none());
    }
    let blank = |l: &Vec<Span>| l.iter().all(|sp| sp.text.trim().is_empty());
    while lines.last().is_some_and(blank) {
        lines.pop();
    }
    let first = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
    lines.drain(..first);
    let (text, styles) = rich::from_rich(&lines);
    fonts::apply(&text, &styles, &fonts)
}

/// Most pictures a signature keeps, each at most [`SIGNATURE_PICTURE_MAX`] bytes.
pub const SIGNATURE_PICTURES: usize = 10;
pub const SIGNATURE_PICTURE_MAX: usize = 1 << 20;
/// The kinds of picture a signature can hold: those mail programs show (#16).
pub const SIGNATURE_PICTURE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Where a signature's picture stands while its HTML becomes text.
const SIGNATURE_MARK: char = marks::SIGNATURE;

/// The pictures written into a signature's HTML (`<img src="data:image/png;base64,…">`, as a
/// signature keeps them with it), each given a `cid:` of its own in their place: the HTML with
/// those, and the pictures. Pictures only (PNG, JPEG, GIF, WebP), each at most
/// [`SIGNATURE_PICTURE_MAX`] bytes, at most [`SIGNATURE_PICTURES`]; others are left as written.
fn data_pictures(html: &str) -> (String, Vec<InlinePicture>) {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len().min(1 << 20));
    let mut pictures: Vec<InlinePicture> = Vec::new();
    let (mut last, mut from) = (0, 0);
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        from = end + 1;
        let tag = html.get(start..end).unwrap_or("");
        let Some(src) = tag_attr(tag, "src").filter(|_| pictures.len() < SIGNATURE_PICTURES) else { continue };
        // Read as a reply reads one it quotes ([`attachments::data_url`]).
        let Some((mime, data)) = attachments::data_url(src, SIGNATURE_PICTURE_MAX) else { continue };
        let Some(ext) = SIGNATURE_PICTURE_TYPES.contains(&mime.as_str()).then(|| crate::files::ext_for_mime(&mime).trim_start_matches('.')) else {
            continue;
        };
        let n = pictures.len() + 1;
        let cid = signature_cid(n);
        // The address alone changes, where it's written in the tag.
        let Some(at) = tag.find(src).map(|a| start + a) else { continue };
        out.push_str(html.get(last..at).unwrap_or(""));
        out.push_str(&format!("cid:{cid}"));
        last = at + src.len();
        pictures.push(InlinePicture { cid, name: format!("signature{n}.{ext}"), mime: mime_from_name(&format!("x.{ext}")).to_string(), data });
    }
    out.push_str(html.get(last..).unwrap_or(""));
    (out, pictures)
}

/// A signature's HTML as text and styles, as [`pasted_html`] makes it, with its pictures kept
/// (issue #11): those written into it as `data:` (see [`embed_pictures`]), as pictures in the
/// text, at the widths it gives them; any other picture is left out.
pub fn signature_html(html: &str) -> (String, rich::Styles, Vec<InlinePicture>) {
    let (html, pictures) = data_pictures(&html.replace(SIGNATURE_MARK, ""));
    if let Some((text, styles)) = own_signature(&html, &pictures) {
        let used = rich::pictures(&text, &styles);
        let pictures = pictures.into_iter().filter(|p| used.contains(&p.cid)).collect();
        return (text, styles, pictures);
    }
    let (marked, fonts) = fonts::mark(&word_paragraphs(&cells_in_turn(&html)));
    let mut lines = pasted_rich(&marked);
    // The pictures in the order they're in the text, with their widths.
    let mut order: Vec<(String, Option<u16>)> = Vec::new();
    for line in &mut lines {
        line.retain(|sp| sp.image.as_deref().is_none_or(|src| src.strip_prefix("cid:").is_some_and(|c| pictures.iter().any(|p| p.cid == c))));
        for sp in line.iter_mut() {
            if let Some(src) = sp.image.take() {
                let width = match sp.image_size.and_then(|z| z.width) {
                    Some(layout::Width::Px(px)) => u16::try_from(px).ok(),
                    _ => None,
                };
                order.push((src.trim_start_matches("cid:").to_string(), width));
                sp.text = SIGNATURE_MARK.to_string();
                sp.link = None;
            }
        }
    }
    let blank = |l: &Vec<Span>| l.iter().all(|sp| sp.text.trim().is_empty());
    while lines.last().is_some_and(blank) {
        lines.pop();
    }
    let first = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
    lines.drain(..first);
    let (text, styles) = rich::from_rich(&lines);
    let (text, mut styles) = fonts::apply(&text, &styles, &fonts);
    // Each mark a picture (the text keeps its length), then given its picture's style.
    let marks: Vec<usize> = text.chars().enumerate().filter(|(_, ch)| *ch == SIGNATURE_MARK).map(|(i, _)| i).collect();
    let out: String = text.chars().map(|ch| if ch == SIGNATURE_MARK { rich::PICTURE } else { ch }).collect();
    let mut used: Vec<String> = Vec::new();
    for (i, (cid, width)) in marks.into_iter().zip(order) {
        styles.restyle(&out, i..i + 1, |s| rich::Style { picture: Some(cid.clone()), picture_width: width, ..s.clone() });
        if !used.contains(&cid) {
            used.push(cid);
        }
    }
    let pictures = pictures.into_iter().filter(|p| used.contains(&p.cid)).collect();
    (out, styles, pictures)
}

/// A signature as MailCraft's editor wrote it (`pictures`, those written into it), with its lists,
/// indents, sides and spaces, without the empty lines around it; `None` for any other HTML.
fn own_signature(html: &str, pictures: &[InlinePicture]) -> Option<(String, rich::Styles)> {
    let (text, mut styles) = rich::read_back(html)?;
    if text.trim().is_empty() || rich::pictures(&text, &styles).iter().any(|cid| !pictures.iter().any(|p| p.cid == *cid)) {
        return None;
    }
    // (MailCraft's own size is none, as it's read from any HTML.)
    for s in &mut styles.palette {
        s.size = s.size.filter(|z| *z != rich::DEFAULT_SIZE);
    }
    let lines: Vec<(&str, bool)> = text.split('\n').enumerate().map(|(n, l)| (l, l.trim().is_empty() && !styles.para(n).rule)).collect();
    let first = lines.iter().take_while(|(_, blank)| *blank).map(|(l, _)| l.chars().count() + 1).sum();
    let last: usize = lines.iter().rev().take_while(|(_, blank)| *blank).map(|(l, _)| l.chars().count() + 1).sum();
    let end = text.chars().count().saturating_sub(last);
    Some(rich::slice(&text, &styles, first..end))
}

/// `html` with each picture of `pictures` it shows by `cid:` written into it (`data:…;base64`),
/// so the HTML keeps its pictures with it: as a signature is kept.
pub fn embed_pictures(html: &str, pictures: &[InlinePicture]) -> String {
    let mut out = html.to_string();
    for p in pictures.iter().filter(|p| SIGNATURE_PICTURE_TYPES.contains(&p.mime.as_str())) {
        let b64 = mailcraft_model::base64::encode(&p.data);
        out = out.replace(&format!("src=\"cid:{}\"", p.cid), &format!("src=\"data:{};base64,{b64}\"", p.mime));
    }
    out
}

/// Most pictures [`local_pictures`] writes into one piece of HTML.
pub const LOCAL_PICTURES: usize = 10;

/// `html` with the pictures its `<img>`s take from files (`src="file:…"`) written into it
/// (`data:`), each as `read` gives it (its type and bytes, `None` to leave it as it is), at most
/// [`LOCAL_PICTURES`]: for HTML copied from older Word and Outlook, whose logos point at their
/// own files (issue #11). Who may be read is `read`'s to say.
pub fn local_pictures(html: &str, mut read: impl FnMut(&str) -> Option<(String, Vec<u8>)>) -> String {
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<(std::ops::Range<usize>, InlinePicture)> = Vec::new();
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        from = end + 1;
        if found.len() >= LOCAL_PICTURES {
            break;
        }
        let tag = html.get(start..end).unwrap_or("");
        let Some(src) = tag_attr(tag, "src").filter(|s| s.trim().get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))) else { continue };
        let Some(at) = tag.find(src).map(|a| start + a) else { continue };
        let Some((mime, data)) = read(src.trim()) else { continue };
        if !SIGNATURE_PICTURE_TYPES.contains(&mime.as_str()) {
            continue;
        }
        let n = found.len() + 1;
        found.push((at..at + src.len(), InlinePicture { cid: format!("local{n}@mailcraft"), name: format!("local{n}"), mime, data }));
    }
    if found.is_empty() {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    for (range, p) in &found {
        out.push_str(html.get(last..range.start).unwrap_or(""));
        out.push_str(&format!("cid:{}", p.cid));
        last = range.end;
    }
    out.push_str(html.get(last..).unwrap_or(""));
    let pictures: Vec<InlinePicture> = found.into_iter().map(|(_, p)| p).collect();
    // Written in wherever the address is quoted; an unquoted one gets its quotes first.
    for p in &pictures {
        out = out
            .replace(&format!("src=cid:{}", p.cid), &format!("src=\"cid:{}\"", p.cid))
            .replace(&format!("src='cid:{}'", p.cid), &format!("src=\"cid:{}\"", p.cid));
    }
    embed_pictures(&out, &pictures)
}

/// HTML → lines of formatted spans: paragraphs, emphasis, links, list bullets, quotes, tables
/// laid out as text, and pictures by reference. No scripts, styles or remote loads: what comes
/// out is plain data. Never panics; empty when conversion fails.
pub fn html_to_rich(html: &str) -> RichText {
    // A size is marked before ([`crate::layout::sized_html`]): none the HTML writes itself.
    html_to_rich_within(&marks::without_written(&marks::without(html, marks::is_size)), HTML_MAX, false, &[])
}

/// [`html_to_rich`], for HTML another program gives, its style sheets in it.
pub fn pasted_rich(html: &str) -> RichText {
    html_to_rich(&crate::layout::hidden_written(html))
}

/// A message MailCraft wrote (a draft opened again) as rich text, each run in the size and
/// typeface it was written in (issue #323: [`html_to_rich`] reads neither, and the draft came
/// back in MailCraft's own font).
pub fn written_rich(html: &str) -> RichText {
    match crate::layout::sized_html(html) {
        Some((sized, faces)) => html_to_rich_within(&sized, HTML_MAX, false, &faces),
        None => html_to_rich(html),
    }
}

/// [`html_to_rich`], up to `max` characters of `html` (more for what MailCraft wrote from a
/// message cut at the cap, [`crate::WRITTEN_MAX`]), what's marked hidden from Outlook left out
/// when `hidden` ([`marked_hidden`]); `faces`, the typefaces its marks are of ([`typeface_mark`]).
pub(crate) fn html_to_rich_within(html: &str, max: usize, hidden: bool, faces: &[String]) -> RichText {
    let html = flat_if_too_deep(crate::capped(html, max));
    let flat = matches!(html, std::borrow::Cow::Owned(_));
    rich_of(&deep::without_slow_sheets(&html), flat, hidden, faces)
}

/// [`html_to_rich_within`] for a piece of a message that's quick to read ([`too_deep`],
/// [`slow_sheets`]): it isn't looked through for that again, once for each piece.
pub(crate) fn piece_to_rich(html: &str, faces: &[String]) -> RichText {
    rich_of(crate::capped(html, HTML_MAX), false, false, faces)
}

/// Whether the text converter would be at a message's style sheets for longer than any mail's.
pub(crate) fn slow_sheets(html: &str) -> bool {
    matches!(deep::without_slow_sheets(html), std::borrow::Cow::Owned(_))
}

/// How many columns a paragraph may have before it's cut into lines: some sixteen pages. (One line
/// of 1 MB took 70 ms to draw on every frame.)
const PARAGRAPH_MAX: usize = 50_000;
/// And in a message with a table in its text.
const TABLES_WIDE: usize = 2_000;

fn rich_of(html: &str, flat: bool, hidden: bool, faces: &[String]) -> RichText {
    or_flat(html, flat, TABLES_WIDE, |html, flat| rich_as_written(html, flat, hidden, faces)).unwrap_or_default()
}

fn rich_as_written(html: &str, flat: bool, hidden: bool, faces: &[String]) -> Option<RichText> {
    let marked = close_css_rules(&mark_pictures(&mark_scripts(&mark_headings(&no_page_background(&footers_last(html))))));
    // What the text converter is given: no mark written as a number in it ([`marks`]).
    let marked = lines::styles::styles_used(&marked);
    let marked = marks::without_written(&marked);
    // (A tag may be made of what's on either side of one left out.)
    if !flat && deep::too_deep(&marked) {
        return None;
    }
    // Wide enough that paragraphs stay one line each (the UI wraps them to the pane). A table's
    // lines are as wide as they may be, so a message with one in it has less.
    let width = if marked.as_bytes().windows(6).any(|w| w.eq_ignore_ascii_case(b"<table")) { TABLES_WIDE } else { PARAGRAPH_MAX };
    // The message's own CSS is read for colours and hidden parts (`display: none`), nothing else.
    // The rule is MailCraft's own and is read; were it not, links would have their text's colour.
    let result = std::panic::catch_unwind(|| {
        let all = std::rc::Rc::default();
        let plain = || html2text::config::with_decorator(lines::said::Marks::new(&all));
        let rich = || plain().add_agent_css(link_color::RULE).unwrap_or_else(|_| plain()).use_doc_css();
        let config = with_hidden(rich, hidden);
        let lines = config.render_to_lines(deep::built(&config, &marked, (!flat).then_some(TABLES_WIDE))?, width).ok()?;
        Some((lines, all.take()))
    });
    let (lines, said) = result.ok()??;
    let mut out: RichText = Vec::new();
    let mut blank = 0;
    let mut size = 0u16;
    let mut face: Option<String> = None;
    let mut justifying = false;
    // The heading the line before is a line of (0: none).
    let mut heading = 0u8;
    for line in lines.into_iter().take(RICH_MAX_LINES) {
        let mut spans = line_spans(&line, &said);
        let justify = lines::justified(&mut spans, &mut justifying);
        if !heading_gap(&mut spans, heading) {
            heading_of(&mut spans);
            heading = spans.iter().map(|s| s.heading).max().unwrap_or(0);
        }
        for sp in &mut spans {
            sp.text = sp.text.replace([HEADING_MARK, PICTURE_MARK], "");
        }
        let mut spans = scripts_split(spans, &mut size, &mut face, faces);
        bullet(&mut spans);
        table_rules(&mut spans);
        spans.retain(|s| !s.text.is_empty() || s.image.is_some());
        spans.iter_mut().for_each(|s| s.justify = justify);
        if spans.is_empty() {
            blank += 1;
            if blank > 1 || out.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push(spans);
    }
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    size_pictures(&mut out, picture_sizes(html));
    Some(out)
}

/// Marks where a heading starts, so a paragraph that just begins with `#` isn't taken for one.
pub(super) const HEADING_MARK: char = marks::HEADING;

/// The description given to pictures that have none (a report's charts, a logo), which the
/// converter would otherwise leave out: removed again once they're pictures.
pub(super) const PICTURE_MARK: char = marks::PICTURE;

/// An attribute's value in a tag's text (`<img alt="x" …>`), as written; `Some("")` when it's
/// there and empty.
pub(super) fn tag_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attribute(tag, name)
}

/// `html` with a description on every picture that has none, except tracking pixels (1 by 1).
pub(super) fn mark_pictures(html: &str) -> String {
    let html = marks::blanked(html, &[PICTURE_MARK]);
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() + 64);
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        let tag = html.get(start..end).unwrap_or("");
        let tiny = |a: &str| tag_attr(tag, a).is_some_and(|v| v.trim().trim_end_matches("px").trim().parse::<f32>().is_ok_and(|n| n <= 2.0));
        // (One of no width is no more than a space: the converter leaves the picture out.)
        let described = tag_attr(tag, "alt").is_some_and(|a| !a.trim_matches(|c: char| c.is_whitespace() || c == '\u{200B}').is_empty());
        if !described && !tiny("width") && !tiny("height") && tag_attr(tag, "src").is_some_and(|s| !s.trim().is_empty()) {
            out.push_str(html.get(last..start + 4).unwrap_or(""));
            out.push_str(&format!(" alt=\"{PICTURE_MARK}\""));
            last = start + 4;
        }
        from = end + 1;
    }
    out.push_str(html.get(last..).unwrap_or(""));
    out
}

/// The name in a `cid:` address, as written and with its %-escapes decoded; `None` for another.
fn cid_of(address: &str) -> Option<(&str, String)> {
    let cid = address.get(..4).filter(|s| s.eq_ignore_ascii_case("cid:")).and_then(|_| address.get(4..))?;
    let cid = cid.trim().trim_matches(['<', '>']);
    Some((cid, attachments::percent_decoded(cid)))
}

/// The attachment a picture of the HTML is, by its address: `cid:` (RFC 2392, %-escapes
/// decoded) matched to a `Content-ID`, or to a file name when there's no such id; any other
/// address that isn't on the web (`logo.png`, `images/chart.png`) matched to a part's
/// `Content-Location` (RFC 2557) or its file name, as Outlook finds them.
pub fn picture_attachment(p: &Parsed, src: &str) -> Option<usize> {
    let src = src.trim();
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") || src.is_empty() || src.len() > 4096 {
        return None;
    }
    // Decoded and cut as the paperclip reads the HTML ([`HtmlRefs`]), so that the two agree.
    use attachments::percent_decoded;
    use mailcraft_model::file_name;
    let name_is = |a: &AttachmentInfo, n: &str| !n.is_empty() && a.name.eq_ignore_ascii_case(n);
    if let Some((cid, plain)) = cid_of(src) {
        let by_id = |id: &str| p.attachments.iter().find(|a| a.content_id.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(id)));
        return by_id(cid)
            .or_else(|| by_id(&plain))
            .or_else(|| p.attachments.iter().find(|a| name_is(a, &plain)))
            .or_else(|| p.attachments.iter().find(|a| a.content_location.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&plain))))
            .map(|a| a.index);
    }
    let path = percent_decoded(src.split(['?', '#']).next().unwrap_or(src));
    let file = file_name(&path);
    p.attachments
        .iter()
        .find(|a| a.content_location.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&path) || file_name(l).eq_ignore_ascii_case(file)))
        .or_else(|| p.attachments.iter().find(|a| name_is(a, file) || a.content_id.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(file))))
        .map(|a| a.index)
}

/// End every CSS declaration block in `<style>` elements with a `;` (the last declaration may
/// lack one, which html2text's parser would otherwise skip with the whole rule), and every
/// `<style>` with an empty rule: html2text 0.17 panics on a style sheet that stops inside an
/// attribute selector (`[s=`), which a cut-off or hostile message can end with.
pub(super) fn close_css_rules(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() + 64);
    let mut at = 0;
    while let Some(start) = lower.get(at..).and_then(|r| work::scanned(r, r.find("<style"))).map(|i| i + at) {
        // An unclosed `<style>` runs to the end of the document.
        let end = lower.get(start..).and_then(|r| work::scanned(r, r.find("</style"))).map_or(html.len(), |i| i + start);
        out.push_str(html.get(at..start).unwrap_or(""));
        out.push_str(&html.get(start..end).unwrap_or("").replace('}', ";}"));
        out.push_str("\n*{}");
        at = end;
    }
    out.push_str(html.get(at..).unwrap_or(""));
    out
}

/// `html` with a mark before each run of text in every `<h1>`…`<h6>`, or after its start tag
/// when it has none (a picture), and any mark already in it removed. The text converter starts
/// every line of a heading with its `##`: a heading in lines of its own (`<h2><div>`, as MJML
/// writes one, or `<br>`) kept the `##` of all but the first (issue #47).
pub(super) fn mark_headings(html: &str) -> String {
    let html = marks::blanked(html, &[HEADING_MARK]);
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() + 64);
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| work::scanned(r, r.find("<h"))) {
        let start = from + i;
        let is_heading = lower.as_bytes().get(start + 2).is_some_and(|b| (b'1'..=b'6').contains(b))
            && lower.as_bytes().get(start + 3).is_some_and(|b| *b == b'>' || b.is_ascii_whitespace());
        // Only a heading is looked through for its end: each of a million `<h` to the end of the
        // message took as long as the message.
        if !is_heading {
            from = start + 2;
            continue;
        }
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        from = end + 1;
        let closing = format!("</{}", lower.get(start + 1..start + 3).unwrap_or("h1"));
        let stop = lower.get(end + 1..).and_then(|r| work::scanned(r, r.find(&closing))).map_or(lower.len(), |e| end + 1 + e);
        // Each run of text in it; `from` goes on past it, so that each part is looked through once.
        let mut marked = false;
        let mut at = end + 1;
        while at < stop {
            let run_end = lower.get(at..stop).and_then(|r| work::scanned(r, r.find('<'))).map_or(stop, |l| at + l);
            let run = html.get(at..run_end).unwrap_or("");
            // (Each line of it: in a `<pre>` they stay lines.)
            let mut line = at;
            for written in run.split_inclusive('\n') {
                if let Some(word) = written.find(|c: char| !c.is_whitespace()) {
                    out.push_str(html.get(last..line + word).unwrap_or(""));
                    out.push(HEADING_MARK);
                    last = line + word;
                    marked = true;
                }
                line += written.len();
            }
            at = lower.get(run_end..stop).and_then(|r| work::scanned(r, r.find('>'))).map_or(stop, |g| run_end + g + 1);
        }
        if !marked {
            out.push_str(html.get(last..=end).unwrap_or(""));
            out.push(HEADING_MARK);
            last = end + 1;
        }
        from = stop.max(from);
    }
    out.push_str(html.get(last..).unwrap_or(""));
    out
}

/// Every `<img src>` of an HTML body, in order, without repeats (at most 200). Pictures without
/// a description (tracking pixels, mostly) leave no trace in the formatted text, so they are
/// found here, to be blocked or shown like the rest.
pub fn html_images(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let end = crate::html::tag_end(lower.as_bytes(), start + 1).unwrap_or(lower.len());
        let tag = html.get(start..end).unwrap_or("");
        // Its `src` read as the other passes read it ([`attributes`]: after a tab, `src = …`; not
        // one in another's quoted value).
        if let Some(a) = attributes(tag).1.into_iter().find(|a| a.name == "src") {
            let v = tag.get(a.value.clone()).unwrap_or("");
            // Unquoted, to the next space: an address has slashes (cut at the first, `src=https://…`
            // was `https:`), and the `/` of a `/>` after it isn't its.
            let src = if a.quoted { v } else { v.strip_suffix('/').filter(|b| !b.ends_with('/')).unwrap_or(v) };
            let src = decode_refs(src.trim(), Refs::Value).into_owned();
            if !src.is_empty() && src.len() < 4096 && !out.contains(&src) {
                out.push(src);
            }
        }
        from = end.max(start + 4);
        if out.len() >= 200 {
            break;
        }
    }
    out
}

/// An HTML body's words for a preview: as [`html_to_text`] reads it, without its marks for bold
/// and the like.
pub(crate) fn html_to_words(html: &str) -> String {
    let html = footers_last(html);
    let html = plain_scripts(&html);
    let read = |html: &str, flat| written(html2text::config::plain_no_decorate().no_table_borders(), html, flat);
    text_of(&html, read)
}

/// HTML → readable text. Never panics; returns an empty string when conversion fails.
pub fn html_to_text(html: &str) -> String {
    html_to_text_within(html, HTML_MAX, false)
}

/// [`html_to_text`], up to `max` characters of `html`, what's marked hidden from Outlook left
/// out when `hidden` (as [`html_to_rich_within`]).
pub(crate) fn html_to_text_within(html: &str, max: usize, hidden: bool) -> String {
    let html = footers_last(crate::capped(html, max));
    let html = plain_scripts(&html);
    // Without table borders: mail lays itself out with tables, which came out boxed in `─` and
    // `│` rules (issue #41).
    let plain = || html2text::config::plain().no_table_borders();
    text_of(&html, |html, flat| written(with_hidden(plain, hidden), html, flat))
}

/// The letters of a line of a message's plain text.
const TEXT_WIDE: usize = 400;

/// What `read` makes of `html`, tidied.
fn text_of(html: &str, read: impl Fn(&str, bool) -> Option<String>) -> String {
    let html = flat_if_too_deep(html);
    let flat = matches!(html, std::borrow::Cow::Owned(_));
    or_flat(&html, flat, TEXT_WIDE, read).map(|s| tidy_text(&s)).unwrap_or_default()
}

/// What `config` writes of `html`; `None` when it can't, or, not read `flat`, it's nested too deep
/// ([`deep::built`]).
fn written<D: html2text::render::TextDecorator>(config: html2text::config::Config<D>, html: &str, flat: bool) -> Option<String> {
    let write = std::panic::AssertUnwindSafe(|| {
        let tree = deep::built(&config, html, (!flat).then_some(TEXT_WIDE))?;
        config.render_to_string(tree, TEXT_WIDE).ok()
    });
    std::panic::catch_unwind(write).ok()?
}

/// What `read` makes of `html` in lines of `width` letters, or of its words and links flat when it
/// can't: the text converter gives up where nothing is left of its lines (two hundred quotes or
/// lists one in another, a table of two hundred columns), and all the message says was lost with
/// it. `flat`: it's flat already, as `read` is told, for its limits not to be held against it.
fn or_flat<T>(html: &str, flat: bool, width: usize, read: impl Fn(&str, bool) -> Option<T>) -> Option<T> {
    let written = if deep::leaves_room(html, width) { read(html, flat) } else { None };
    written.or_else(|| read(&deep::flattened(html), true))
}

/// `html`, or its words and links flat when it nests deeper than any mail does
/// ([`deep::too_deep`]): the text converter's time grows with each table nested.
fn flat_if_too_deep(html: &str) -> std::borrow::Cow<'_, str> {
    if deep::too_deep(html) { std::borrow::Cow::Owned(deep::flattened(html)) } else { std::borrow::Cow::Borrowed(html) }
}

/// Whether `html` nests deeper than any mail does, and is read flat ([`deep::too_deep`]).
pub(crate) fn too_deep(html: &str) -> bool {
    deep::too_deep(html)
}

/// The text converter `config` makes, leaving out what's marked hidden from Outlook when
/// `hidden` ([`marked_hidden`]).
fn with_hidden<D: html2text::render::TextDecorator>(config: impl Fn() -> html2text::config::Config<D>, hidden: bool) -> html2text::config::Config<D> {
    match hidden {
        // The rule is MailCraft's own and is read; were it not, nothing would be left out.
        true => config().add_css(HIDDEN_RULE).unwrap_or_else(|_| config()),
        false => config(),
    }
}

/// The web addresses an HTML body links to (`href`), once each and in order: whole, however
/// long, where [`html_to_text`] keeps them as footnotes it wraps at its line width (a long Teams
/// join link came out cut). Only `http` and `https`; bounded in what it reads and returns.
pub fn html_links(html: &str) -> Vec<String> {
    let html = match html.char_indices().nth(HTML_MAX) {
        Some((i, _)) => html.get(..i).unwrap_or(html),
        None => html,
    };
    let lower = html.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while out.len() < 50 {
        let Some(rel) = lower.get(at..).and_then(|r| r.find("href")) else { break };
        let mut i = at + rel + 4;
        at = i;
        let rest = html.get(i..).unwrap_or("");
        let trimmed = rest.trim_start();
        let Some(after_eq) = trimmed.strip_prefix('=') else { continue };
        i += rest.len() - trimmed.len() + 1;
        let value = after_eq.trim_start();
        i += after_eq.len() - value.len();
        let (quote, body) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => (Some(q), value.get(1..).unwrap_or("")),
            _ => (None, value),
        };
        let end = match quote {
            Some(q) => body.find(q),
            None => body.find(|c: char| c.is_whitespace() || c == '>'),
        }
        .unwrap_or(body.len());
        at = i + end.max(1);
        let raw = body.get(..end).unwrap_or("").trim();
        if raw.len() > 8192 {
            continue;
        }
        let url = decode_refs(raw, Refs::Value).into_owned();
        let lower_url = url.to_ascii_lowercase();
        if (lower_url.starts_with("https://") || lower_url.starts_with("http://")) && !url.contains(char::is_whitespace) && !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

/// Trim trailing spaces and collapse runs of blank lines.
pub(super) fn tidy_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.lines() {
        let l = line.trim_end();
        if l.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(l);
        out.push('\n');
    }
    out.trim_matches('\n').to_string()
}
