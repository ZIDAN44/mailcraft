//! The original under a reply or forward as it goes out: its own HTML after the reply's text, as
//! Outlook sends it, so its columns, colours and pictures come through as they were.

use super::*;

/// The class of the `<div>` the original goes out in, after the reply's own text: how a message
/// saved or taken back to change finds it again ([`split_marked`]).
pub const QUOTE_CLASS: &str = "mailcraft-quote";

/// The class of the `<div>` a signature written as HTML code goes out in, in its place in the
/// text ([`split_marked`]).
pub const SIGNATURE_CLASS: &str = "mailcraft-signature";

/// The class of the `<div>` a table goes out in: a draft opened again has its tables back.
pub const TABLE_CLASS: &str = "mailcraft-table";

/// The class of the `<div>` in that one that holds the code, which says whether the line above it
/// is the signature's own `-- ` (#354). Until 0.47 there was none.
const UNDER_LINE: &str = "mailcraft-signature-under-line";
const ALONE: &str = "mailcraft-signature-alone";

/// A signature's `code` as it goes in the message (`line`: under its `-- ` line).
pub fn mark_signature(code: &str, line: bool) -> String {
    format!("<div class=\"{SIGNATURE_CLASS}\"><div class=\"{}\">{code}</div></div>", if line { UNDER_LINE } else { ALONE })
}

/// HTML with a signature's code in it ([`mark_signature`]): what's before it, the code, whether
/// it's under its `-- ` line (`None`: it doesn't say), and what follows.
pub fn split_signature(html: &str) -> Option<(String, String, Option<bool>, String)> {
    let (before, code, after) = split_marked(html, SIGNATURE_CLASS)?;
    for (class, line) in [(UNDER_LINE, true), (ALONE, false)] {
        if code.trim_start().starts_with(&format!("<div class=\"{class}\">"))
            && let Some((_, code, _)) = split_marked(&code, class)
        {
            return Some((before, code, Some(line), after));
        }
    }
    Some((before, code, None, after))
}

/// `html` with each tag that `which` picks on one line: a server that keeps lines short breaks
/// one where it has a space, and MailCraft's own marks are looked for as they're written.
pub fn tags_in_line(html: &str, which: impl Fn(&str) -> bool) -> std::borrow::Cow<'_, str> {
    if !html.contains('\n') {
        return html.into();
    }
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let Some((tag, after)) = crate::html::tag_end(from.as_bytes(), 1).and_then(|e| from.split_at_checked(e + 1)) else {
            rest = from;
            break;
        };
        if tag.contains('\n') && which(tag) {
            for (i, line) in tag.split('\n').enumerate() {
                let line = if i == 0 { line } else { line.trim_start_matches([' ', '\t']) };
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(line.trim_end_matches([' ', '\t', '\r']));
            }
        } else {
            out.push_str(tag);
        }
        rest = after;
    }
    out.push_str(rest);
    out.into()
}

/// A saved message's HTML without the page a server put around MailCraft's own
/// (`<html><head>…<body>`): as it is when it isn't that.
pub fn out_of_page(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    let start = lower.trim_start();
    if !["<!doctype", "<html", "<head", "<body"].iter().any(|t| start.starts_with(t)) {
        return html;
    }
    let Some(body) = lower.find("<body").and_then(|b| crate::html::tag_end(lower.as_bytes(), b + 1)) else { return html };
    let end = lower.rfind("</body").filter(|e| *e > body).unwrap_or(html.len());
    let inside = html.get(body + 1..end).unwrap_or(html);
    let ours = ["<div class=\"mailcraft-", rich::WRITTEN_IN];
    if ours.iter().any(|t| inside.trim_start().starts_with(t)) { inside } else { html }
}

/// HTML MailCraft wrote with a part marked `class` in it (the original under a reply, a
/// signature's code): the HTML before it, the part's own and what follows it. `None` when there's
/// none. The part ends at the `</div>` that closes its `<div>`, the ones in it counted.
pub fn split_marked(html: &str, class: &str) -> Option<(String, String, String)> {
    let mark = format!("<div class=\"{class}\">");
    let start = html.find(&mark)?;
    let inner = start + mark.len();
    let lower = html.to_ascii_lowercase();
    let (mut depth, mut at) = (1usize, inner);
    let end = loop {
        let rest = lower.get(at..)?;
        let open = rest.find("<div").map(|i| at + i);
        let close = rest.find("</div").map(|i| at + i);
        match (open, close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                at = o + 4;
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    break c;
                }
                at = c + 5;
            }
            // Never closed: it runs to the end.
            (_, None) => break html.len(),
        }
    };
    let after = html.get(end..).map(|r| r.find('>').map_or("", |e| r.get(e + 1..).unwrap_or(""))).unwrap_or("");
    Some((html.get(..start)?.to_string(), html.get(inner..end)?.to_string(), after.to_string()))
}

/// `p` (a message as parsed) with `html`, a part of its HTML (the original under a reply it
/// sent), as its formatted text: that part's layout, lines, pictures and text.
pub fn with_html(p: &Parsed, html: &str) -> Parsed {
    let h = layout::inline_css(html);
    let layout = layout::html_layout(&h);
    let mut images = html_images(&h);
    for src in layout::background_pictures(&layout) {
        if !images.contains(&src) && images.len() < 200 {
            images.push(src);
        }
    }
    Parsed { rich: html_to_rich(&h), layout, images, text: html_to_text(&h), had_html: true, ..p.clone() }
}

/// Elements left out of a quoted message with all they hold: what runs or sends, and its head
/// and style sheets (their rules are written into its tags first, so they don't restyle the reply).
const QUOTE_DROPPED: [&str; 11] = ["script", "iframe", "object", "embed", "form", "head", "title", "meta", "link", "base", "style"];

/// `html` (a message's body, as written) as it goes under a reply or forward: its style sheet's
/// rules written into its tags, then what's in its `<body>` without scripts, frames, forms, its
/// head and `on…` handlers. Each picture it shows from the message goes by the reply's own `cid:`
/// (`given`: the picture's address as written, or as the converter gave it, and its `cid:`); a
/// tracking picture (`trackers`) goes; one on the web stays at its address, as Outlook keeps it.
pub fn quote_html(html: &str, given: &[(String, String)], trackers: &[String]) -> String {
    let html = match html.char_indices().nth(HTML_MAX) {
        Some((i, _)) => html.get(..i).unwrap_or(html),
        None => html,
    };
    let code = harmless_code(&layout::inline_css(html), &QUOTE_DROPPED);
    let code = if layout::quirks(html) { code } else { tables_go_on(code) };
    let lower = code.to_ascii_lowercase();
    let mut out = String::with_capacity(code.len());
    let (mut last, mut from) = (0, 0);
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<img")) {
        let start = from + i;
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1).map(|e| e + 1) else { break };
        from = end;
        let tag = code.get(start..end).unwrap_or("");
        let Some(src) = tag_attr(tag, "src") else { continue };
        let plain = decode_refs(src.trim(), Refs::Value).into_owned();
        let is = |s: &String| *s == plain || s.trim() == src.trim();
        if trackers.iter().any(is) {
            out.push_str(code.get(last..start).unwrap_or(""));
            last = end;
        } else if let Some((_, cid)) = given.iter().find(|(s, _)| is(s))
            && let Some(at) = tag.find(src).map(|a| start + a)
        {
            out.push_str(code.get(last..at).unwrap_or(""));
            out.push_str(&format!("cid:{}", cid.replace(['"', '\'', '<', '>'], "")));
            last = at + src.len();
        }
    }
    out.push_str(code.get(last..).unwrap_or(""));
    // Pictures behind boxes, by the same `cid:`s (one kept under its own `cid:` needs none; of
    // two given for one address, the first).
    let mut behind: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    for (src, cid) in given {
        let own = format!("cid:{cid}");
        if src.trim().is_empty() || *src == own || src.contains(['"', '\'', '(', ')']) {
            continue;
        }
        behind.entry(src.as_str()).or_insert_with(|| own.replace(['"', '\'', '<', '>', '(', ')'], ""));
    }
    if behind.is_empty() { out } else { pictures_behind(&out, &behind) }
}

/// `html`, quoted without its page's doctype, with each table in it saying that its words line up as
/// those around it: in a page with a doctype they do by themselves, in the reply they'd start at
/// the left.
fn tables_go_on(html: String) -> String {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("text-align") {
        return html;
    }
    const GOES_ON: &str = "text-align:inherit";
    let mut out = String::with_capacity(html.len() + html.len() / 16);
    let (mut last, mut from) = (0, 0);
    while let Some(i) = lower.get(from..).and_then(|r| r.find("<table")) {
        let name = from + i + "<table".len();
        let Some(end) = crate::html::tag_end(lower.as_bytes(), name) else { break };
        from = end;
        let tag = lower.get(name - "table".len()..end).unwrap_or("");
        if !lower.as_bytes().get(name).is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/')) {
            continue;
        }
        let at = match tag_attr(tag, "style") {
            Some(style) if style.contains("text-align") => continue,
            // (Where its value starts, in the tag it's a part of.)
            Some(style) if !style.is_empty() => (style.as_ptr() as usize).checked_sub(tag.as_ptr() as usize).map(|at| at + name - "table".len()),
            _ => None,
        };
        out.push_str(html.get(last..at.unwrap_or(name)).unwrap_or(""));
        match at {
            Some(_) => out.push_str(&format!("{GOES_ON};")),
            None => out.push_str(&format!(" style=\"{GOES_ON}\"")),
        }
        last = at.unwrap_or(name);
    }
    out.push_str(html.get(last..).unwrap_or(""));
    out
}

/// `html` with each picture behind a box (`background="…"` or `'…'`, `url(…)`, `url('…')` or
/// `url("…")`) that `behind` has an address for given that one instead, in one pass: each
/// address looked up as it comes (a pass over the whole message for each picture and each way
/// of writing one took 0.17 s for a 2 MB newsletter with 100 of them).
fn pictures_behind(html: &str, behind: &std::collections::HashMap<&str, String>) -> String {
    const OPENERS: [&str; 2] = ["background=", "url("];
    // What ends an address: its quote and `)` for `url(`, its quote for `background=`, or `)`
    // for an unquoted `url(`.
    const CLOSERS: [&str; 5] = ["\")", "')", "\"", "'", ")"];
    let next = |from: usize, opener: &str| html.get(from..).and_then(|r| work::scanned(r, r.find(opener))).map(|i| from + i);
    let mut found = OPENERS.map(|o| next(0, o));
    // Where each closer was last looked for from, and found: it's there still for every opener
    // before it, and nowhere for any once it wasn't found (looked for again from each opener
    // left open, a message of them was read through once for each).
    let mut closed: [Option<(usize, Option<usize>)>; 5] = [None; 5];
    // No address longer than the longest given is one of them.
    let longest = behind.keys().map(|k| k.len()).max().unwrap_or(0);
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    // The nearest opener still to come, each in turn.
    while let Some((which, at)) = found.iter().enumerate().filter_map(|(w, f)| f.map(|at| (w, at))).min_by_key(|(_, at)| *at) {
        let opener = OPENERS.get(which).copied().unwrap_or("");
        // One inside an address just written over isn't one.
        if at < last {
            if let Some(f) = found.get_mut(which) {
                *f = next(last, opener);
            }
            continue;
        }
        let url = which == 1;
        let open = at + opener.len();
        let quote = html.as_bytes().get(open).copied().filter(|q| matches!(q, b'"' | b'\''));
        let start = open + usize::from(quote.is_some());
        // `background=` without a quote isn't one of them.
        let closer = match (quote, url) {
            (Some(b'"'), true) => Some(0),
            (Some(_), true) => Some(1),
            (Some(b'"'), false) => Some(2),
            (Some(_), false) => Some(3),
            (None, true) => Some(4),
            (None, false) => None,
        };
        let end = closer.and_then(|c| {
            let kept = closed.get_mut(c)?;
            match *kept {
                Some((from, at)) if from <= start && at.is_none_or(|at| at >= start) => at,
                _ => {
                    let at = next(start, CLOSERS.get(c).copied()?);
                    *kept = Some((start, at));
                    at
                }
            }
        });
        let own = end.filter(|end| end.saturating_sub(start) <= longest).and_then(|end| Some((end, behind.get(html.get(start..end)?)?)));
        // On past this one, and to the next of its kind: after an address written over, or just
        // inside one that isn't given (an opener left open runs to another's closer, and the
        // ones between are still to be read).
        let on = match own {
            Some((end, own)) => {
                out.push_str(html.get(last..start).unwrap_or(""));
                out.push_str(own);
                last = end;
                end
            }
            None => open,
        };
        if let Some(f) = found.get_mut(which) {
            *f = next(on, opener);
        }
    }
    out.push_str(html.get(last..).unwrap_or(""));
    out
}
