//! Web and mail addresses written out in a message, with no link around them, are links all the
//! same: in a plain message, and in a formatted one.

use std::ops::Range;

use super::*;

/// A link in a message's text, drawn: hovered, it says where it will open (cleaned, when links
/// are); a click opens it.
pub(in crate::reading) fn opens(r: egui::Response, link: &str, clean: bool, acts: &mut Vec<Action>) {
    // Written only when it's shown, or a screen reader is told it (not for every link every frame).
    let shown = || if clean { mime::clean_link(link) } else { link.to_string() };
    let r = if r.ctx.has_accesskit_node(r.id) {
        r.on_hover_text(shown())
    } else {
        // As `on_hover_text` draws it.
        r.on_hover_ui(|ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.add(egui::Label::new(shown()));
        })
    };
    if r.clicked() {
        acts.push(Action::OpenUrl(link.to_string()));
    }
}

/// A formatted line with the addresses written out in it as links in `accent`
/// (the message's own colour would hide them; on a coloured box it's made to read, as a message's
/// colours are); `None` when it has none. The line is read whole, as an address may be in two runs (a word of
/// it in bold, or marked by a search).
pub(super) fn linked(line: &[mime::Span], accent: Color32) -> Option<Vec<mime::Span>> {
    let free = |sp: &mime::Span| sp.link.is_none() && sp.image.is_none();
    let text: std::borrow::Cow<'_, str> = match line {
        [one] if free(one) => one.text.as_str().into(),
        // A link or a picture ends an address, as a line break does.
        _ => line.iter().map(|sp| if free(sp) { sp.text.as_str() } else { "\n" }).collect::<String>().into(),
    };
    let found = written_links(&text);
    if found.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(line.len() + 2 * found.len());
    let mut at = 0usize;
    for sp in line {
        if !free(sp) {
            out.push(sp.clone());
            at += 1;
            continue;
        }
        let (start, end) = (at, at + sp.text.len());
        at = end;
        let mut push = |from: usize, to: usize, url: Option<&str>| {
            let Some(piece) = sp.text.get(from - start..to - start).filter(|p| !p.is_empty()) else { return };
            let color = if url.is_some() { Some([accent.r(), accent.g(), accent.b()]) } else { sp.color };
            out.push(mime::Span { text: piece.to_string(), link: url.map(str::to_string), color, ..sp.clone() });
        };
        let mut done = start;
        for w in within(&found, &(start..end)) {
            let (from, to) = (w.at.start.max(start), w.at.end.min(end));
            push(done, from, None);
            push(from, to, Some(&w.url));
            done = to;
        }
        push(done, end, None);
    }
    Some(out)
}

/// Those of `all` (in order) with a part in `piece` of the text.
fn within<'a>(all: &'a [WrittenLink], piece: &Range<usize>) -> &'a [WrittenLink] {
    let first = all.partition_point(|w| w.at.end <= piece.start);
    let last = all.partition_point(|w| w.at.start < piece.end);
    all.get(first..last).unwrap_or_default()
}

/// A plain message's text.
pub(in crate::reading) struct PlainText<'a> {
    pub text: &'a str,
    /// The addresses written out in it.
    pub links: &'a [WrittenLink],
    /// It has right-to-left letters.
    pub rtl: bool,
    /// Links open cleaned.
    pub clean: bool,
}

/// Plain text (the `piece` of it) as one run, the addresses in it as links. Right-to-left text
/// goes against the right edge where it starts; it's selected with the pointer as it reads, and
/// right-click copies it as written too.
pub(in crate::reading) fn plain(st: &mut UiState, ui: &mut Ui, p: &PlainText<'_>, piece: Range<usize>, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let font = theme::regular(crate::sizes::BODY);
    let shown = p.text.get(piece.clone()).unwrap_or_default();
    let here = within(p.links, &piece);
    let ranges: Vec<Range<usize>> = here.iter().map(|w| w.at.start.max(piece.start) - piece.start..w.at.end.min(piece.end) - piece.start).collect();
    let mut job = egui::text::LayoutJob::default();
    let mut done = 0;
    for r in &ranges {
        job.append(shown.get(done..r.start).unwrap_or_default(), 0.0, egui::TextFormat::simple(font.clone(), t.text));
        job.append(shown.get(r.clone()).unwrap_or_default(), 0.0, egui::TextFormat::simple(font.clone(), t.accent));
        done = r.end;
    }
    job.append(shown.get(done..).unwrap_or_default(), 0.0, egui::TextFormat::simple(font, t.text));
    let run = if p.rtl {
        let r = text_selection::rtl_run(st, ui, job);
        rtl_copy_menu(&r, None, p.text);
        r
    } else {
        text_selection::run(st, ui, job, None)
    };
    for (r, w) in text_selection::links(st, ui, &run, &ranges, t.accent).into_iter().zip(here) {
        if let Some(r) = r {
            opens(r, &w.url, p.clean, acts);
        }
    }
}
