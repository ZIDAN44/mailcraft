//! Style sheets whose selectors the text converter would be at for minutes: it asks every rule of
//! every element, and tries each part of `a b b b b b` on every element around the one it's asked
//! of, every way there is, and a few dozen `<b>` one in another have millions. What such a sheet says is written into the elements'
//! own styles before the converter reads them ([`crate::layout::inline_css`]), so it's read
//! without the sheet; mail as written comes nowhere near.

use std::borrow::Cow;
use std::collections::HashMap;

use super::open::Open;
use super::tags;

/// Elements a message's selectors are asked of, past which its sheets are left out: under a
/// second's.
const ASKED_MAX: f64 = 5e7;
/// Bytes of an element's classes it takes as long to look through as to ask one more element.
const CLASSES: usize = 16;
/// Elements whose end tag may be left out: the next of their kind ends them.
const ENDS_UNSAID: &[&str] = &["p", "li", "td", "th", "tr", "tbody", "thead", "tfoot", "option", "dt", "dd"];

/// A part of a selector: the name to look for it by, in lower case (its class or its tag; empty:
/// any element), and whether what follows it is right in it (`a > b`), so nowhere else tried.
struct Part {
    name: String,
    right_around: bool,
    /// It asks which of its parent's elements one is, counted again for each.
    counts: bool,
}

/// How often a name is there: one in another, at most; and in all. And the elements around those,
/// themselves among them, in all.
#[derive(Clone, Copy, Default)]
struct There {
    open: usize,
    nested: usize,
    all: usize,
    around: f64,
}

/// A message's elements, as much as there is to look at to find a class among theirs, and the
/// most there are in one.
#[derive(Clone, Copy, Default)]
struct All {
    elements: usize,
    classes: usize,
    beside: usize,
}

/// `html` as the text converter can read it: without its style sheets, when they'd take it far
/// longer than any mail's.
pub(crate) fn without_slow_sheets(html: &str) -> Cow<'_, str> {
    if !html.contains('{') {
        return Cow::Borrowed(html);
    }
    // Where the sheets are, and their selectors, each with how many declarations it's for.
    let mut sheets = Vec::new();
    let mut start = None;
    tags(html, |name, end, at| {
        if name == "style" {
            match (end, start.take()) {
                (false, _) => start = Some(at.end),
                (true, Some(from)) => sheets.push(from..at.start),
                _ => {}
            }
        }
        true
    });
    sheets.extend(start.map(|from| from..html.len()));
    let mut selectors: Vec<(Vec<Part>, usize)> = Vec::new();
    for sheet in &sheets {
        let sheet = html.get(sheet.clone()).unwrap_or("");
        for (head, block) in sheet.split('}').filter_map(|rule| rule.rsplit_once('{')) {
            let head = head.rsplit(['{', ';']).next().unwrap_or("");
            let sets = block.bytes().filter(|c| *c == b':').count();
            selectors.extend(head.split(',').map(|s| (parts(s), sets)));
        }
    }
    // Too few elements for that whatever they are: a piece of a message, its sheets with it.
    let ruled = sheets.iter().map(|s| s.len()).fold(0, usize::saturating_add);
    let bytes = html.len().saturating_sub(ruled);
    let elements = html.as_bytes().iter().filter(|c| **c == b'<').count() as f64;
    let each = elements + (bytes / CLASSES) as f64;
    let at_most = |(s, sets): &(Vec<Part>, usize)| {
        let ways = elements.powi(i32::try_from(s.len()).unwrap_or(i32::MAX).saturating_sub(1));
        let counted = s.iter().filter(|p| p.counts).fold(1.0, |n, _| n * elements);
        elements * (1.0 + *sets as f64) + ways * each * counted
    };
    if selectors.iter().map(at_most).sum::<f64>() <= ASKED_MAX {
        return Cow::Borrowed(html);
    }
    let mut there: HashMap<&str, There> = selectors.iter().flat_map(|(s, _)| s).map(|p| (p.name.as_str(), There::default())).collect();
    let all = count(html, &mut there);
    let asked: f64 = selectors.iter().map(|(s, sets)| asked(s, *sets, &there, all)).sum();
    if !crate::css::past(asked as usize, ASKED_MAX as usize) {
        return Cow::Borrowed(html);
    }
    let mut out = String::with_capacity(html.len());
    let mut from = 0;
    for sheet in sheets {
        out.push_str(html.get(from..sheet.start).unwrap_or(""));
        from = sheet.end;
    }
    out.push_str(html.get(from..).unwrap_or(""));
    Cow::Owned(out)
}

fn parts(selector: &str) -> Vec<Part> {
    let named = |part: &str| {
        let to = |c: char| !(c.is_alphanumeric() || c == '-' || c == '_');
        match part.split_once('.') {
            Some((_, class)) => format!(".{}", class.split(to).next().unwrap_or("").to_ascii_lowercase()),
            None => part.split(to).next().unwrap_or("").to_ascii_lowercase(),
        }
    };
    let mut found: Vec<Part> = Vec::new();
    // (`:nth-child(2n + 1)` is one part: what's in brackets parts nothing.)
    let nested = std::cell::Cell::new(0usize);
    let outside = |c: char| {
        nested.set(match c {
            '(' | '[' => nested.get() + 1,
            ')' | ']' => nested.get().saturating_sub(1),
            _ => nested.get(),
        });
        nested.get() == 0
    };
    for (i, of) in selector.split(|c: char| outside(c) && c == '>').enumerate() {
        if let Some(last) = found.last_mut().filter(|_| i > 0) {
            last.right_around = true;
        }
        let each = of.split(|c: char| outside(c) && (c.is_whitespace() || matches!(c, '+' | '~'))).filter(|p| !p.is_empty());
        found.extend(each.map(|p| Part { name: named(p), right_around: false, counts: p.contains(":nth") }));
    }
    found
}

/// An element open: where the names it has begin among those of all that are, how much there is
/// to look at from it out, and how many elements are in it so far.
struct Element {
    names: usize,
    around: usize,
    holds: usize,
}

/// Counts what's `there` in `html`.
fn count(html: &str, there: &mut HashMap<&str, There>) -> All {
    let mut all = All::default();
    // What's there of each name, found once for each tag; the classes', without their `.`.
    let mut those: Vec<There> = vec![There::default(); there.len()];
    let place: HashMap<&str, usize> = there.keys().enumerate().map(|(i, n)| (*n, i)).collect();
    let classes: HashMap<&str, usize> = place.iter().filter_map(|(n, i)| Some((n.strip_prefix('.')?, *i))).collect();
    let any = place.get("").copied();
    let mut open: Open<Element> = Open::default();
    let mut names: Vec<usize> = Vec::new();
    let close = |open: &mut Open<Element>, names: &mut Vec<usize>, to: usize, those: &mut [There]| {
        while let Some(e) = open.pop(to) {
            for n in names.drain(e.names.min(names.len())..) {
                if let Some(t) = those.get_mut(n) {
                    t.open = t.open.saturating_sub(1);
                }
            }
        }
    };
    // (Those right in the page.)
    let mut outermost = 0usize;
    tags(html, |name, end, at| {
        if end {
            if let Some(i) = open.last(name) {
                close(&mut open, &mut names, i, &mut those);
            }
            return true;
        }
        if ENDS_UNSAID.contains(&name) && open.is_in(name) {
            let last = open.len() - 1;
            close(&mut open, &mut names, last, &mut those);
        }
        let from = names.len();
        names.extend(any.into_iter().chain(place.get(name).copied()));
        let class = html.get(at.start..at.end.saturating_sub(1)).and_then(|t| crate::html::tag_attr(t, "class")).unwrap_or("");
        if !classes.is_empty() {
            let lower = class.to_ascii_lowercase();
            names.extend(lower.split_whitespace().filter_map(|c| classes.get(c)).copied());
        }
        let holder = open.innermost();
        let own = 1 + class.len() / CLASSES;
        let around = own.saturating_add(holder.as_ref().map_or(0, |e| e.around));
        let holds = holder.map_or(&mut outermost, |e| &mut e.holds);
        *holds += 1;
        all.elements += 1;
        all.classes = all.classes.saturating_add(own);
        all.beside = all.beside.max(*holds);
        for n in names.get(from..).unwrap_or_default() {
            if let Some(t) = those.get_mut(*n) {
                t.open += 1;
                t.nested = t.nested.max(t.open);
                t.all += 1;
                t.around += around as f64;
            }
        }
        open.push(name, Element { names: from, around, holds: 0 });
        if crate::html::void(name) {
            let last = open.len() - 1;
            close(&mut open, &mut names, last, &mut those);
        }
        true
    });
    for (n, i) in place {
        if let Some(found) = those.get(i) {
            there.insert(n, *found);
        }
    }
    all
}

/// How many elements `selector`, of a rule that `sets` so much, may be asked of: each, and for
/// those its last part is for, the ones around it, once for each way to choose the others from
/// them.
fn asked(selector: &[Part], sets: usize, there: &HashMap<&str, There>, all: All) -> f64 {
    let of = |p: &Part| there.get(p.name.as_str()).copied().unwrap_or_default();
    let counted = |p: &Part| if p.counts { all.beside as f64 } else { 1.0 };
    let Some((last, around)) = selector.split_last() else { return 0.0 };
    let here = of(last);
    // (One that's nowhere is looked for in each all the same.)
    let looked = if last.name.starts_with('.') { all.classes } else { all.elements } as f64;
    if here.all == 0 {
        return looked;
    }
    let mut times: HashMap<&str, usize> = HashMap::new();
    let mut ways = here.all as f64;
    let each = here.around / ways;
    let mut asked = looked + ways * counted(last) + ways * sets as f64 / 4.0;
    // From the element out: once a part is nowhere, no other is tried.
    for part in around.iter().rev() {
        asked += ways * if part.right_around { 1.0 } else { each } * counted(part);
        let had = times.entry(&part.name).or_default();
        let there = of(part).nested.saturating_sub(*had);
        ways *= if part.right_around { there.min(1) as f64 } else { there as f64 / (*had + 1) as f64 };
        *had += 1;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A few dozen elements one in another, and a selector of eight parts none of them meets:
    /// each four levels took four times as long, and fifty would have taken minutes.
    #[test]
    fn a_selector_tried_every_way_is_left_out() {
        for sel in ["a b b b b b b b", "a[x] b b b b b b b", ".y b .z b .z b", "a > b * * * * *"] {
            let html = |n: usize| format!("<style>{sel}{{color:red}} .r{{color:#f00}}</style>{}<i class=r>Seen</i>", "<b class=z>".repeat(n));
            let began = std::time::Instant::now();
            let got = crate::html::html_to_rich(&html(200));
            assert!(got.iter().flatten().any(|s| s.text.contains("Seen")), "{sel}");
            let raw = format!("Content-Type: text/html\r\n\r\n{}", html(200));
            let read = crate::parse(raw.as_bytes()).unwrap();
            // (What the sheet says is in the elements' own styles by then.)
            assert!(read.rich.iter().flatten().any(|s| s.text.contains("Seen") && s.color.is_some()), "{sel}: {:?}", read.rich);
            assert!(began.elapsed().as_secs() < 5, "{sel}: {:?}", began.elapsed());
            assert!(matches!(without_slow_sheets(&html(4)), Cow::Borrowed(_)), "{sel}");
        }
    }

    /// Mail as programs write it keeps its sheets: a newsletter's tables one in another, and
    /// paragraphs whose ends are left out.
    #[test]
    fn a_templates_sheets_are_kept() {
        let tables = format!("{}{}", "<table class=t><tbody><tr><td class=c>".repeat(12), "<p>a".repeat(2_000));
        let sheet = "<style>.t .t td{color:red} table table td p{margin:0} .t td.c > table .c p{color:blue} body table tr td p a{color:red}</style>";
        assert!(matches!(without_slow_sheets(&format!("{sheet}{tables}")), Cow::Borrowed(_)));
        assert!(matches!(without_slow_sheets("<style>a b c{x:y"), Cow::Borrowed(_)));
    }
}
