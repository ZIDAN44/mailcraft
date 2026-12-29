//! Style sheets whose selectors the text converter would be at for minutes: it tries each part of
//! `a b b b b b` on every element around the one it's asked of, every way there is, and a few
//! dozen `<b>` one in another have millions. What such a sheet says is written into the elements'
//! own styles before the converter reads them ([`crate::layout::inline_css`]), so it's read
//! without the sheet; mail as written comes nowhere near.

use std::borrow::Cow;
use std::collections::HashMap;

use super::tags;

/// Ways to try a message's selectors, past which its sheets are left out: under a second's.
const WAYS_MAX: f64 = 1e8;
/// Elements whose end tag may be left out: the next of their kind ends them.
const ENDS_UNSAID: &[&str] = &["p", "li", "td", "th", "tr", "tbody", "thead", "tfoot", "option", "dt", "dd"];

/// A part of a selector: the name to look for it by, in lower case (its class or its tag; empty:
/// any element), and whether what follows it is right in it (`a > b`), so nowhere else tried.
struct Part {
    name: String,
    right_around: bool,
}

/// How often a name is there: one in another, at most; and in all.
#[derive(Clone, Copy, Default)]
struct There {
    open: usize,
    nested: usize,
    all: usize,
}

/// `html` as the text converter can read it: without its style sheets, when they'd take it far
/// longer than any mail's.
pub(crate) fn without_slow_sheets(html: &str) -> Cow<'_, str> {
    if !html.contains('{') {
        return Cow::Borrowed(html);
    }
    // Where the sheets are, and their selectors of three parts and more.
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
    let mut selectors: Vec<Vec<Part>> = Vec::new();
    for sheet in &sheets {
        let sheet = html.get(sheet.clone()).unwrap_or("");
        for head in sheet.split(['}', ';']).filter_map(|rule| rule.rsplit_once('{')) {
            let head = head.0.rsplit('{').next().unwrap_or("");
            selectors.extend(head.split(',').map(parts).filter(|p| p.len() > 2));
        }
    }
    if selectors.is_empty() {
        return Cow::Borrowed(html);
    }
    let mut there: HashMap<&str, There> = selectors.iter().flatten().map(|p| (p.name.as_str(), There::default())).collect();
    count(html, &mut there);
    let ways: f64 = selectors.iter().map(|s| ways(s, &there)).sum();
    if ways <= WAYS_MAX {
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
    for (i, of) in selector.split('>').enumerate() {
        if let Some(last) = found.last_mut().filter(|_| i > 0) {
            last.right_around = true;
        }
        let each = of.split(|c: char| c.is_whitespace() || matches!(c, '+' | '~')).filter(|p| !p.is_empty());
        found.extend(each.map(|p| Part { name: named(p), right_around: false }));
    }
    found
}

/// Counts what's `there` in `html`.
fn count(html: &str, there: &mut HashMap<&str, There>) {
    let classes = there.keys().any(|n| n.starts_with('.'));
    // The elements open: the tag, and the names it has.
    let mut open: Vec<(String, Vec<String>)> = Vec::new();
    let close = |open: &mut Vec<(String, Vec<String>)>, to: usize, there: &mut HashMap<&str, There>| {
        for (_, names) in open.drain(to..) {
            for n in names {
                if let Some(t) = there.get_mut(n.as_str()) {
                    t.open = t.open.saturating_sub(1);
                }
            }
        }
    };
    tags(html, |name, end, at| {
        if end {
            if let Some(i) = open.iter().rposition(|(n, _)| n == name) {
                close(&mut open, i, there);
            }
            return true;
        }
        if ENDS_UNSAID.contains(&name) && open.last().is_some_and(|(n, _)| n == name) {
            let last = open.len() - 1;
            close(&mut open, last, there);
        }
        let mut names = vec![String::new(), name.to_string()];
        if classes && let Some(class) = html.get(at.start..at.end.saturating_sub(1)).and_then(|t| crate::html::tag_attr(t, "class")) {
            names.extend(class.split_whitespace().map(|c| format!(".{}", c.to_ascii_lowercase())));
        }
        names.retain(|n| there.contains_key(n.as_str()));
        for n in &names {
            if let Some(t) = there.get_mut(n.as_str()) {
                t.open += 1;
                t.nested = t.nested.max(t.open);
                t.all += 1;
            }
        }
        open.push((name.to_string(), names));
        if crate::html::void(name) {
            let last = open.len() - 1;
            close(&mut open, last, there);
        }
        true
    });
}

/// How many ways there may be to try `selector`: for each element its last part is for, the ways
/// to choose the others from those around it.
fn ways(selector: &[Part], there: &HashMap<&str, There>) -> f64 {
    let of = |p: &Part| there.get(p.name.as_str()).copied().unwrap_or_default();
    let Some((last, around)) = selector.split_last() else { return 0.0 };
    let mut times: HashMap<&str, usize> = HashMap::new();
    let mut ways = of(last).all as f64;
    // From the element out: once a part is nowhere, no other is tried.
    let mut most = ways;
    for part in around.iter().rev() {
        let had = times.entry(&part.name).or_default();
        let there = of(part).nested.saturating_sub(*had);
        ways *= if part.right_around { there.min(1) as f64 } else { there as f64 / (*had + 1) as f64 };
        *had += 1;
        most = most.max(ways);
    }
    most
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
