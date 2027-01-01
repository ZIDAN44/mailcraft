//! A message's HTML made ready to read (issue #47): its style sheets' rules written into each
//! element's `style`; the message as it's shown, without what it hides from Outlook
//! (`mso-hide: all`); and the HTML its text is read from, without it too and with the tables
//! Outlook's copy is laid out with read as blocks, one cell after another (found in review: a
//! newsletter's columns came out side by side in its text, lines of spaces between them).
//!
//! Outlook's copy is read from the tree only when the tree reshapes it, and the tree is written
//! out only when all of the message is in it: one that reaches a cap, or a copy of Outlook's
//! nesting more than two dozen tables ([`MAX_COPY_TABLES`]), is read as it came, as it was
//! before Outlook's copy was read (found in review: written from a tree that left elements out,
//! paragraphs ran together, and tables past those nested deep were read a cell to a line).
//! What's hidden from Outlook is marked where it is in the HTML as it came
//! ([`crate::html::marked_hidden`]), so that a message isn't written out again just to leave it
//! out (found in review: a megabyte table with it anywhere took twice as long to read).

use std::borrow::Cow;
use std::collections::HashSet;

use super::*;
use crate::html::OutlookCopy;

/// [`ready`]'s HTML.
pub(crate) struct Ready {
    /// Style sheet rules as inline styles ([`inline_css`]): the text it hides is read from it.
    pub(crate) styled: String,
    /// As it's shown: without what's hidden from Outlook, or with it marked (`hidden`).
    pub(crate) shown: String,
    /// What its text is read from: without what's hidden from Outlook, or with it marked.
    pub(crate) text: String,
    /// What's hidden from Outlook is marked in what's shown and in the text, for the converters
    /// to leave out ([`crate::html::marked_hidden`]).
    pub(crate) hidden: bool,
    /// It's Outlook's copy; else the message as it came, Outlook's copy dropped.
    pub(crate) copy: bool,
}

/// The message made ready to read: Outlook's `copy` of it when there is one and all of it is
/// read, else the message as it came (`raw`), as it's read without Outlook's copy. The tree is
/// read only when something needs it: style sheets, or Outlook's copy laid out with tables of
/// Outlook's own (its layout tables read as blocks in its text) or leaving elements open
/// ([`crate::html::OutlookCopy::nests`]: one after another, the comments may nest what follows
/// ever deeper, past what's read, and it's read as it came then).
///
/// A message Outlook reads otherwise than it came, whose copy for Outlook isn't read, is read as
/// it was before Outlook's copy was, what it hides from Outlook shown: that's the copy standing
/// for Outlook's, dropped (found in review: a newsletter's button, in Outlook's copy and in a
/// copy hidden from Outlook, was in neither what was shown nor its text, past a cap on its tree).
pub(crate) fn ready(raw: &str, copy: &OutlookCopy) -> Ready {
    let otherwise = matches!(copy.html, Cow::Owned(_));
    if otherwise && let Some(r) = read(&copy.html, Some(copy), true) {
        return r;
    }
    let hide = !otherwise;
    read(raw, None, hide).unwrap_or_else(|| marked(as_it_came(raw), raw, None, false, hide))
}

/// A message's HTML without what it hides from its reader ([`seen`]).
pub(crate) struct Seen {
    /// What its text is read from, as [`Ready::text`].
    pub(crate) text: String,
    /// The words left out of it.
    pub(crate) hidden: usize,
    /// All that could hide something was read: not in a message too big for its style sheets to
    /// be.
    pub(crate) sure: bool,
}

/// What can hide text: a style sheet or an element's `style`, whatever they say (they can be
/// written so that no property's name is in them: `&#100;isplay:none`), an attribute, or a
/// picture's size; and what's shown only once the reader opens it, or where it can't be played.
/// With none of it, all is seen.
const HIDERS: &[&str] = &[
    "style",
    "hidden",
    "<img",
    "<details",
    "<dialog",
    "<select",
    "<datalist",
    "<video",
    "<audio",
    "<canvas",
    "<object",
    "<iframe",
    "<noembed",
    "<noframes",
    "popover",
    "<rp",
    "<meter",
    "<progress",
    "<svg",
    "<math",
    "<link",
    "<template",
];

/// Whether `lower`, a message's HTML in lower case, has a title among its text, where browsers
/// show none and the text has it.
fn title_in_text(lower: &str) -> bool {
    lower.rfind("<title").is_some_and(|t| lower.find("</head").or_else(|| lower.find("<body")).is_none_or(|b| b < t))
}

/// The message as [`ready`] reads its text, without the text it hides from its reader (issue
/// #255), whatever hides it: a style sheet's rule as an element's own style.
pub(crate) fn seen(raw: &str, copy: &OutlookCopy) -> Seen {
    let otherwise = matches!(copy.html, Cow::Owned(_));
    if otherwise && let Some(s) = read_seen(&copy.html, Some(copy), true) {
        return s;
    }
    let hide = !otherwise;
    read_seen(raw, None, hide).unwrap_or_else(|| {
        let left = crate::html::hidden::without_hidden(&as_it_came(raw), hide);
        Seen { text: left.html, hidden: left.words, sure: false }
    })
}

/// [`seen`] for `html`, as [`read`] reads it.
fn read_seen(html: &str, outlook: Option<&OutlookCopy>, hide: bool) -> Option<Seen> {
    let copy = outlook.is_some();
    // What's hidden from Outlook is left out: silently in a message that gives Outlook a copy of
    // its own, where it's the copy for the others, and as anything hidden in another.
    let (outlooks, nests, own) = outlook.map_or((false, false, false), |c| (c.tables, c.nests, c.own));
    let lower = html.to_ascii_lowercase();
    let styles = sets_styles(&lower);
    let titled = title_in_text(&lower);
    let undrawn = drawn::has_undrawn(&lower);
    if !(outlooks || nests || titled || undrawn || HIDERS.iter().any(|h| lower.contains(h))) {
        return Some(Seen { text: as_it_came(html), hidden: 0, sure: true });
    }
    let long = |s: &str| s.len() > crate::WRITTEN_MAX && s.chars().count() > crate::WRITTEN_MAX;
    if long(html) {
        return None;
    }
    let done = std::panic::catch_unwind(|| {
        let tree = parse_as(html, copy)?;
        if copy && tables_nested(&tree.root) > MAX_COPY_TABLES {
            return None;
        }
        let mut root = tree.root;
        let mut names = HashSet::new();
        let mut sheet = None;
        if styles || titled {
            root = settled::settled(root);
        }
        let mut sheets = Vec::new();
        let others = settled::sheets(&root, &mut sheets, false, 0);
        if styles {
            let sheet = sheet.insert(crate::css::Sheet::parse_all(&sheets, crate::html::hidden::could_hide));
            each_name(&root, &mut names, 0);
            apply_css(&mut root, sheet, &mut Family::default(), 0);
        }
        let crossed = !tree.tidy && settled::crossed_hides(&root, sheet.as_ref(), false, false, 0);
        if undrawn {
            drawn::drawn(&mut root, 0);
        }
        let mut out = String::with_capacity(html.len() + html.len() / 4);
        write_as(&Kid::El(root), &mut out, How { leave_hidden: hide && own, styles: true, ..How::text(outlooks) });
        if long(&out) {
            return None;
        }
        let left = crate::html::hidden::without_hidden(&out, hide && !own);
        // (Outlook's copy has elements of its own among the others.)
        let unsure = crossed || others || left.unsure || sheet.is_some_and(|s| s.unsure(&names, tree.tidy && !copy, left.words > 0));
        Some(Seen { text: left.html, hidden: left.words, sure: !unsure })
    });
    done.ok().flatten()
}

/// The tags, `.class`es and `#id`s of the elements under `n`, in lower case.
fn each_name(n: &Node, names: &mut HashSet<String>, depth: usize) {
    if depth > MAX_OPEN + 2 {
        return;
    }
    names.insert(n.tag.to_ascii_lowercase());
    names.extend(n.attr("id").map(|id| format!("#{}", id.to_ascii_lowercase())));
    names.extend(n.attr("class").unwrap_or("").split_whitespace().map(|c| format!(".{}", c.to_ascii_lowercase())));
    for k in &n.kids {
        if let Kid::El(kid) = k {
            each_name(kid, names, depth + 1);
        }
    }
}

/// `html` to show as it came, read without its tree: without the marks a size is given with,
/// which only [`sized_html`] writes (written by a sender, one set the size of the text after it).
fn as_it_came(html: &str) -> String {
    use crate::html::marks;
    marks::without_written(&marks::without(html, marks::is_size)).into_owned()
}

/// [`ready`] for `html`, Outlook's copy or not (`outlook`), what it hides from Outlook hidden or
/// shown (`hide`); `None` when its tree reaches a cap.
fn read(html: &str, outlook: Option<&OutlookCopy>, hide: bool) -> Option<Ready> {
    let copy = outlook.is_some();
    let (outlooks, nests) = outlook.map_or((false, false), |c| (c.tables, c.nests));
    let lower = html.to_ascii_lowercase();
    let styles = sets_styles(&lower);
    let undrawn = drawn::has_undrawn(&lower);
    if !(styles || outlooks || nests || undrawn) {
        return Some(marked(as_it_came(html), html, None, copy, hide));
    }
    // What's written from it is read up to a multiple of the cap on what's read; past it, it's
    // read as it came.
    if html.len() > crate::WRITTEN_MAX && html.chars().count() > crate::WRITTEN_MAX {
        return None;
    }
    let done = std::panic::catch_unwind(|| {
        let tree = parse_as(html, copy)?;
        // Outlook's copy nesting more than two dozen tables is read as the message came, without
        // it: each table nested in another costs the text converter more, and none of them
        // is made blocks to spare it (found in review: a copy of tables left open, two dozen deep,
        // took a second and a half to read; then, its outermost tables made blocks, a table of
        // columns or of values around a deep one lost its columns).
        if copy && tables_nested(&tree.root) > MAX_COPY_TABLES {
            return None;
        }
        let mut root = tree.root;
        let mut sheet_hides = false;
        if styles {
            without_others_sheets(&mut root, false, 0);
            let mut text = String::new();
            style_text(&root, &mut text, 0);
            sheet_hides = hide && text.to_ascii_lowercase().contains("mso-hide");
            let sheet = crate::css::Sheet::parse(&text).hiding_by(crate::html::hidden::could_hide);
            apply_css(&mut root, &sheet, &mut Family::default(), 0);
        }
        let undrawn = undrawn && drawn::drawn(&mut root, 0);
        let mut root = Kid::El(root);
        // The text written from the tree when Outlook's copy lays the message out with tables
        // (read as blocks), or the style sheet hides something from Outlook (only the tree knows
        // what): before titles are made headings (the text converter would mark them), and
        // without the styles, which the text converter doesn't read (found in review: written
        // into every element, they made a long newsletter's text longer than is read).
        let text = (outlooks || sheet_hides || undrawn).then(|| {
            let mut out = String::with_capacity(html.len());
            write_as(&root, &mut out, How::text(outlooks));
            out
        });
        // Written from the tree when its styles are, or it reads otherwise than as it came; as it
        // came else, not written out a second time (found in review: every copy was, and a
        // newsletter of 4 MB took longer to read).
        let styled = if styles || tree.reshaped || undrawn {
            if let Kid::El(n) = &mut root
                && styles
            {
                make_headings(n, 0);
            }
            let mut out = String::with_capacity(html.len() + html.len() / 4);
            // (How words in its tables line up goes by it: [`blocks::lined::quirks`].)
            if !quirks(html) {
                out.push_str("<!doctype html>");
            }
            write_as(&root, &mut out, How::as_written());
            out
        } else {
            html.to_string()
        };
        let long = |s: &str| s.len() > crate::WRITTEN_MAX && s.chars().count() > crate::WRITTEN_MAX;
        if long(&styled) || text.as_deref().is_some_and(long) {
            return None;
        }
        Some(marked(styled, html, text, copy, hide))
    });
    done.ok().flatten()
}

/// The message ready to read from its `styled` HTML and the HTML it `came` as, its `text`
/// written from the tree, or read from `came`: what's hidden from Outlook marked in what's
/// shown, and in its text read as it came, when it's hidden (`hide`). Neither, if the sender
/// wrote the mark.
fn marked(styled: String, came: &str, text: Option<String>, copy: bool, hide: bool) -> Ready {
    // Each marked: `None` with the sender's mark, `Some(None)` with nothing to mark.
    let owned = |c: Cow<'_, str>| match c {
        Cow::Owned(s) => Some(s),
        Cow::Borrowed(_) => None,
    };
    let both = hide.then(|| {
        let shown = crate::html::marked_hidden(&styled).map(owned);
        let text_marked = match text {
            Some(_) => Some(None),
            None => crate::html::marked_hidden(came).map(owned),
        };
        (shown, text_marked)
    });
    match both {
        Some((Some(shown), Some(text_marked))) => Ready {
            hidden: shown.is_some() || text_marked.is_some(),
            shown: shown.unwrap_or_else(|| styled.clone()),
            text: text.or(text_marked).unwrap_or_else(|| came.to_string()),
            styled,
            copy,
        },
        _ => Ready { shown: styled.clone(), styled, text: text.unwrap_or_else(|| came.to_string()), hidden: false, copy },
    }
}

/// `html` for the rich text with the size and typeface of its text, and what's justified, marked, when it sets any and
/// all of it can be read, and the typefaces its marks are of; `None` to read it as it is.
pub(crate) fn sized_html(html: &str) -> Option<(String, Vec<String>)> {
    let lower = html.to_ascii_lowercase();
    if !sets_marks(&lower) || html.len() > crate::WRITTEN_MAX {
        return None;
    }
    std::panic::catch_unwind(|| {
        let tree = parse_as(html, false)?;
        let mut out = String::with_capacity(html.len() + html.len() / 8);
        let faces = std::cell::RefCell::new(Vec::new());
        write_as(&Kid::El(tree.root), &mut out, How { sizing: true, faces: Some(&faces), ..How::as_written() });
        Some((out, faces.into_inner()))
    })
    .ok()
    .flatten()
}

/// `html` with what its style sheets hide hidden where it is, for what's read of it before those
/// are (pasted text: a list's parts are put right first, and a rule no longer found them).
pub(crate) fn hidden_written(html: &str) -> Cow<'_, str> {
    /// Hides in `n` what's hidden in `styled`, the same elements with their sheets' rules. Whether
    /// any was.
    fn hide(n: &mut Node, styled: &Node, depth: usize) -> bool {
        if depth > MAX_OPEN + 2 {
            return false;
        }
        if styled.hidden() && !n.hidden() {
            n.attrs.retain(|(name, _)| name != "style");
            n.attrs.push(("style".into(), "display:none".into()));
            return true;
        }
        let pairs = n.kids.iter_mut().zip(&styled.kids);
        pairs.fold(false, |any, (k, s)| if let (Kid::El(k), Kid::El(s)) = (k, s) { hide(k, s, depth + 1) || any } else { any })
    }
    let lower = html.to_ascii_lowercase();
    if !(lower.contains("<style") && lower.contains("none")) || html.len() > crate::WRITTEN_MAX {
        return html.into();
    }
    let done = std::panic::catch_unwind(|| {
        let (mut root, mut styled) = (parse_as(html, false)?.root, parse_as(html, false)?.root);
        // (Read from a tree of its own: those for other media are taken out of it.)
        let mut sheets = parse_as(html, false)?.root;
        without_others_sheets(&mut sheets, false, 0);
        let mut text = String::new();
        style_text(&sheets, &mut text, 0);
        apply_css(&mut styled, &crate::css::Sheet::parse(&text), &mut Family::default(), 0);
        hide(&mut root, &styled, 0).then(|| {
            let mut out = String::with_capacity(html.len());
            write_as(&Kid::El(root), &mut out, How::as_written());
            out
        })
    });
    done.ok().flatten().map_or(html.into(), Cow::Owned)
}

/// How the tree is written: nothing of it (the default) writes it as it is, without its styles.
#[derive(Clone, Copy, Default)]
pub(super) struct How<'a> {
    /// What's hidden from Outlook left out.
    pub(super) leave_hidden: bool,
    /// Layout tables written as blocks.
    pub(super) blocks: bool,
    /// Elements' styles written (the text converter reads none for the text).
    pub(super) styles: bool,
    /// In a table written as a table: no table in its cells is written as blocks, so its rows
    /// stay a row to a line (found in review: an item's picture and name in a table of
    /// `role="presentation"`, the name went to a line of its own under each row).
    pub(super) in_values: bool,
    /// Every table written as blocks (one past what a layout draws).
    pub(super) flat: bool,
    /// Text marked with its size for the rich text ([`crate::html::size_mark`]).
    pub(super) sizing: bool,
    /// The size of the text here, in pixels (`0`: not set).
    pub(super) size: u16,
    /// The text here is bold (`font-weight` on a box around it: the text converter reads bold
    /// from `<b>` alone, and a step's name or a total set bold by its cell came out plain).
    pub(super) bold: bool,
    /// The text here is in italics (`font-style` on a box around it, as `bold`: a total Excel
    /// sets in italics by its cell's class came out upright).
    pub(super) italic: bool,
    /// The text here is justified (`text-align`, on it or a box around it), marked for the rich
    /// text ([`crate::html::marks::JUSTIFY`]).
    pub(super) justify: bool,
    /// The typefaces of the text here, as the box around it writes them (issue #323: the first
    /// marked around it, [`crate::html::typeface_mark`]).
    pub(super) face: Option<&'a str>,
    /// The typefaces marked so far, by their places (none: typefaces aren't marked).
    pub(super) faces: Option<&'a std::cell::RefCell<Vec<String>>>,
    /// Inside a layout table written as blocks: its table parts are written as blocks too.
    pub(super) layout: bool,
}

impl<'a> How<'a> {
    /// As it was written, styles and all (to hand to the text converter).
    pub(super) fn as_written() -> How<'a> {
        How { styles: true, ..How::default() }
    }

    /// Without what's hidden from Outlook (a layout's text, as it's shown), the size of its text
    /// marked, and bold, in italics, justified or in a typeface where the boxes around it are
    /// (`ctx`).
    pub(super) fn shown(ctx: &'a Ctx) -> How<'a> {
        How {
            leave_hidden: true,
            styles: true,
            sizing: true,
            size: ctx.size,
            bold: ctx.bold,
            italic: ctx.italic,
            justify: ctx.justify,
            face: ctx.face.as_deref(),
            faces: Some(&ctx.faces),
            ..How::default()
        }
    }

    /// [`How::shown`], every table in it written as blocks.
    pub(super) fn flat(ctx: &'a Ctx) -> How<'a> {
        How { blocks: true, flat: true, ..How::shown(ctx) }
    }

    /// What a message's text is read from: without what's hidden from Outlook nor the styles,
    /// layout tables written as blocks when `blocks`.
    pub(super) fn text(blocks: bool) -> How<'a> {
        How { leave_hidden: true, blocks, ..How::default() }
    }
}

/// Parts of a table, written as blocks in a layout table read as blocks.
fn table_part(tag: &str) -> bool {
    matches!(tag, "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" | "caption")
}

/// Markup for a part of the tree, as `how` says. It goes no deeper than the tree, whose depth is
/// capped ([`MAX_OPEN`]).
pub(super) fn write_as<'a>(k: &'a Kid, out: &mut String, how: How<'a>) {
    // Counted with the passes over hostile input ([`mailcraft_model::work`]): what's in a box is
    // written again for each box around it that's read on its own.
    mailcraft_model::work::steps(match k {
        Kid::Text(t) => t.len().max(1),
        Kid::El(_) => 1,
    });
    match k {
        // Its size around the words: a space outside it stays a space between words.
        Kid::Text(t) if how.sizing && (how.size > 0 || how.bold || how.italic || how.justify || how.face.is_some()) && !t.trim().is_empty() => {
            let face = how
                .face
                .and_then(crate::html::fonts::family)
                .zip(how.faces)
                .and_then(|(f, faces)| crate::html::typeface_mark(&f, &mut faces.borrow_mut()));
            let words = t.trim();
            let before = t.len() - t.trim_start().len();
            escaped(t.get(..before).unwrap_or(""), out, false);
            if how.bold {
                out.push_str("<b>");
            }
            if how.italic {
                out.push_str("<i>");
            }
            if how.justify {
                out.push(crate::html::marks::JUSTIFY);
            }
            if how.size > 0 {
                out.push(crate::html::size_mark(how.size));
            }
            if let Some(mark) = face {
                out.push(mark);
            }
            escaped(words, out, false);
            if face.is_some() {
                out.push(crate::html::TYPEFACE_END);
            }
            if how.size > 0 {
                out.push(crate::html::SIZE_END);
            }
            if how.justify {
                out.push(crate::html::marks::JUSTIFY_END);
            }
            if how.italic {
                out.push_str("</i>");
            }
            if how.bold {
                out.push_str("</b>");
            }
            escaped(t.get(before + words.len()..).unwrap_or(""), out, false);
        }
        Kid::Text(t) => escaped(t, out, false),
        Kid::El(n) => {
            if n.tag.starts_with('#') {
                for k in &n.kids {
                    write_as(k, out, how);
                }
                return;
            }
            if how.leave_hidden && n.attr("style").is_some_and(crate::html::mso_hidden) {
                return;
            }
            let how = if how.sizing {
                How {
                    size: n.text_size(how.size),
                    bold: n.bold(how.bold),
                    italic: n.italic(how.italic),
                    justify: n.justifies(how.justify),
                    face: n.typefaces().or(how.face),
                    ..how
                }
            } else {
                how
            };
            let (tag, how) = match n.tag.as_str() {
                // Its text as it's written, in a box that ends (`<plaintext>` doesn't, and the
                // tags written after it showed as text; found in review).
                "plaintext" => ("pre", how),
                // A layout table, read as blocks in the text.
                "table" if how.flat || (how.blocks && !how.in_values && layout_table(n)) => ("div", How { layout: true, ..how }),
                // Written as a table, of columns of letters: marks would count for some.
                "table" => ("table", How { in_values: true, sizing: false, layout: false, ..how }),
                t if how.layout && table_part(t) => ("div", how),
                t => (t, how),
            };
            out.push('<');
            out.push_str(tag);
            for (k, v) in &n.attrs {
                // Outlook's tables' mark is read here, not written out again.
                if k == crate::html::OUTLOOK_TABLE
                    || (k == "style" && !how.styles)
                    || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':')
                {
                    continue;
                }
                out.push(' ');
                out.push_str(k);
                out.push_str("=\"");
                escaped(v, out, true);
                out.push('"');
            }
            out.push('>');
            if !void(&n.tag) {
                for k in &n.kids {
                    match k {
                        // A style sheet, script or text box goes back as it was (escaping would
                        // break it), only never closed early.
                        Kid::Text(t) if raw_text(&n.tag) => raw(t, &n.tag, out),
                        k => write_as(k, out, how),
                    }
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }
}

/// Text, or an attribute's value (`value`), written as markup: escaped only where it must be, so
/// that what's written is about as long as what it came from (found in review: every `&`
/// written `&amp;` made a long newsletter's HTML twice as long, and slower to read). A `&` that
/// could start a character reference (before a letter, a digit or `#`, or at the end, where
/// what's written next may follow it), a `<`, and a value's `"`.
fn escaped(t: &str, out: &mut String, value: bool) {
    // A size is marked as the text is written ([`sized_html`]): none the message writes, left out
    // first, for a `&` before one not to start a reference with what's after it.
    let mut chars = t.chars().filter(|c| !crate::html::marks::is_size(*c)).peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' if chars.peek().is_none_or(|n| n.is_ascii_alphanumeric() || *n == '#') => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if value => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// Raw text (a style sheet's, a text box's) as it was, its own closing tag kept from ending it
/// early (found in review: every `</` was dropped, and a text box showed `TAb>` for `TA</b>`):
/// only where it would, before a space, `/` or `>`, or at its end (found in review: every one
/// written `<\/`, a style sheet of them came out longer, and slower to read). A style sheet's or
/// a script's, which nothing shows, without its `</` at all, as before Outlook's copy was read:
/// what's left is quicker for the text converter to read as a style sheet (found in review: a
/// sheet of them took twice as long).
fn raw(t: &str, tag: &str, out: &mut String) {
    // None of the marks only MailCraft writes, as in [`escaped`]: first, as leaving one out may
    // make a closing tag. (A style sheet's `content` is text too.)
    let t = crate::html::marks::without(t, crate::html::marks::is_size);
    if matches!(tag, "style" | "script") {
        // Each `</` left out as it's written, so that none is left, not even one that leaving
        // another out makes (`<<//`).
        let start = out.len();
        for c in t.chars() {
            if c == '/' && out.len() > start && out.ends_with('<') {
                out.pop();
            } else {
                out.push(c);
            }
        }
        return;
    }
    let t = crate::html::marks::without_written(&t);
    let lower = t.to_ascii_lowercase();
    let closing = format!("</{tag}");
    let mut from = 0;
    for (at, _) in lower.match_indices(&closing) {
        let ends = lower.as_bytes().get(at + closing.len()).is_none_or(|c| c.is_ascii_whitespace() || *c == b'/' || *c == b'>');
        if !ends {
            continue;
        }
        out.push_str(t.get(from..at + 1).unwrap_or(""));
        out.push('\\');
        from = at + 1;
    }
    out.push_str(t.get(from..).unwrap_or(""));
}

/// Whether a table plainly lays a message out rather than holding values in rows and columns:
/// Outlook's own copy's ([`crate::html::OUTLOOK_TABLE`]), or one that says so
/// (`role="presentation"`). Every other table is read as a table, as it was before Outlook's copy
/// was read (found in review: told apart by what their cells held, an invoice's rows with a long
/// description, a receipt's with a picture of each item, and an order whose items each had their
/// picture and name in a table of their own read a cell to a line).
fn layout_table(n: &Node) -> bool {
    n.attr(crate::html::OUTLOOK_TABLE).is_some() || n.attr("role").is_some_and(|r| r.trim().eq_ignore_ascii_case("presentation"))
}

/// How many tables are nested one in another in `n`, itself counted. It goes no deeper than the
/// tree ([`MAX_OPEN`]).
fn tables_nested(n: &Node) -> usize {
    let most = n.kids.iter().map(|k| if let Kid::El(e) = k { tables_nested(e) } else { 0 }).max().unwrap_or(0);
    most.saturating_add(usize::from(n.tag == "table"))
}
