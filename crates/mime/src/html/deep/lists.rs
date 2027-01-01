//! Lists as the text converter takes them. Of an `<ol>` it reads the items, of a `<dl>` its terms
//! and what's said of them, and nothing else in it: words beside them, a list straight in a list
//! (as old mail programs set one in) and the `<div>`s HTML lets a `<dl>` group its terms in were
//! left out of the message. (In a `<ul>` each had a bullet of its own.) A browser shows them all.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use html2text::{Element, Handle, RcDom};
use html5ever::tendril::StrTendril;
use html5ever::{Attribute, LocalName, QualName, local_name, ns};
use mailcraft_model::work;

use crate::html::number;

type Node = <Handle as Deref>::Target;

/// How deep what holds an item is looked through (`<ol><b><li>`).
const DEEPEST: usize = 8;

/// The most bytes of attributes written again around each of the items in what holds them, in all
/// of a message: what would take more is left as it is, read as it stands between the items (120 KB
/// of style around twenty thousand items took two gigabytes).
pub(crate) const COPIED: usize = 1 << 20;

/// A message's lists, as they're gone through.
struct Lists<'a> {
    dom: &'a RcDom,
    /// Whether a style sheet in it may hide something ([`sheets_hide`]), once asked for.
    hides: Option<bool>,
    /// Whether anything in an element is seen, once looked through: what's in a list in a list was
    /// looked through again for each. (Each element kept, so that its place stays its own.)
    says: HashMap<*const Node, (Handle, bool)>,
    /// The bytes written again so far ([`COPIED`]).
    copied: usize,
}

/// Sets what's in a list of `dom`, but in none of its items, between lists of those, in a browser's
/// order and with its numbers (`<li value>`, `<ol reversed>`). Whether there was any.
pub(super) fn keep_all(dom: &RcDom) -> bool {
    let mut any = false;
    let mut lists = Lists { dom, hides: None, says: HashMap::new(), copied: 0 };
    let mut todo = vec![dom.document.clone()];
    while let Some(node) = todo.pop() {
        work::steps(1);
        let parted: Vec<Option<Handle>> = node.children.borrow().iter().map(|k| lists.parted(k)).collect();
        if parted.iter().any(Option::is_some) {
            any = true;
            for (kid, new) in node.children.borrow_mut().iter_mut().zip(parted) {
                if let Some(new) = new {
                    new.parent.set(Some(Rc::downgrade(&node)));
                    *kid = new;
                }
            }
        }
        todo.extend(node.children.borrow().iter().cloned());
    }
    any
}

/// Whether a style sheet in `dom` may hide something: a list isn't put in an item then, where a
/// rule (`li ul`) might find it.
fn sheets_hide(dom: &RcDom) -> bool {
    let mut todo = vec![dom.document.clone()];
    while let Some(n) = todo.pop() {
        work::steps(1);
        if is(&n, &[local_name!("style")]) && n.children.borrow().iter().any(|t| super::built::words(t).to_ascii_lowercase().contains("none")) {
            return true;
        }
        todo.extend(n.children.borrow().iter().cloned());
    }
    false
}

impl Lists<'_> {
    /// A list with something in it that's in no item, or numbers of its own, as a `<div>` of its parts.
    fn parted(&mut self, list: &Handle) -> Option<Handle> {
        let (items, numbered): (&[LocalName], bool) = match name(list)? {
            n if *n == local_name!("ol") => (&[local_name!("li")], true),
            n if *n == local_name!("ul") => (&[local_name!("li")], false),
            n if *n == local_name!("dl") => (&[local_name!("dt"), local_name!("dd")], false),
            _ => return None,
        };
        let attrs = attributes(list);
        let back = numbered && attrs.iter().any(|a| &*a.name.local == "reversed");
        // (A number with something after it, `4x`, is that to a browser, and none to the converter.)
        let first = attrs.iter().find(|a| a.name.local == local_name!("start")).map(|a| (number(&a.value), a.value.parse().ok()));
        let unread = numbered && first.is_some_and(|(seen, read)| seen != read);
        // (A line break between items was a bullet with nothing after it.)
        let breaks = |k: &Handle| is(k, &[local_name!("br")]);
        let mut odd = |k: &Handle| if is(k, items) { numbered && value(k).is_some() } else { breaks(k) || self.says(k) };
        if !back && !unread && !list.children.borrow().iter().any(&mut odd) {
            return None;
        }
        let others = attrs.into_iter().filter(|a| !matches!(&*a.name.local, "reversed" | "start")).collect();
        // (Its style is the whole's: what's in it has it from there.)
        let same = |number: i32| {
            let start = Attribute { name: QualName::new(None, ns!(), local_name!("start")), value: StrTendril::from(number.to_string()) };
            element(name(list).cloned().unwrap_or(local_name!("ol")), vec![start])
        };
        let whole = element(local_name!("div"), others);
        let kids = std::mem::take(&mut *list.children.borrow_mut());
        let kids: Vec<Handle> = kids.iter().flat_map(|k| self.parts(k, items, 0)).collect();
        let counted = || i32::try_from(kids.iter().filter(|k| is(k, items) && !unseen(k)).count()).unwrap_or(i32::MAX);
        let mut number = first.and_then(|(seen, _)| seen).unwrap_or_else(|| if back { counted() } else { 1 });
        // The list its items go in now, and the number the next in it has; and what the words beside
        // them go in, each put in the whole once it's made.
        let (mut run, mut next): (Option<Handle>, i32) = (None, number);
        let mut loose: Option<Handle> = None;
        for part in kids {
            if is(&part, items) {
                loose = None;
                number = value(&part).filter(|_| numbered && !unseen(&part)).unwrap_or(number);
                // (Read once: the list it goes in is gone through for lists in it, and would be parted
                // for it again, for ever.)
                if let Element { attrs, .. } = &part.data {
                    attrs.borrow_mut().retain(|a| &*a.name.local != "value");
                }
                if numbered && number != next {
                    run = None;
                }
                put(run.get_or_insert_with(|| added(&whole, same(number))), part.clone());
                next = number;
                if !unseen(&part) {
                    next = number.saturating_add(1);
                    number = if back { number.saturating_sub(1) } else { next };
                }
                continue;
            }
            // (A list straight after an item stands under it, as one in it does.)
            let item = run.as_ref().and_then(|r| r.children.borrow().last().cloned()).filter(|i| is(i, items) && !unseen(i));
            let inner = is(&part, &[local_name!("ol"), local_name!("ul")]) && self.says(&part);
            if let Some(item) = item.filter(|_| inner)
                && !*self.hides.get_or_insert_with(|| sheets_hide(self.dom))
            {
                put(&item, part);
            } else if let Some(loose) = &loose {
                put(loose, part);
            } else if self.says(&part) {
                run = None;
                // (Set in as the items are, where those are.)
                let into = if items.contains(&local_name!("li")) {
                    added(&added(&whole, element(local_name!("dl"), Vec::new())), element(local_name!("dd"), Vec::new()))
                } else {
                    added(&whole, element(local_name!("div"), Vec::new()))
                };
                put(&into, part);
                loose = Some(into);
            } else if !breaks(&part) {
                // (Nothing seen: a style sheet, spaces.)
                put(run.as_ref().unwrap_or(&whole), part);
            }
        }
        Some(whole)
    }

    /// `kid` of a list as it is, or, when it holds items itself (`<b><li>`), each of those with it
    /// inside, and what's between them in one of its own.
    fn parts(&mut self, kid: &Handle, items: &[LocalName], depth: usize) -> Vec<Handle> {
        // (One that's hidden is no item's look: it's left whole, and none of its items counts.)
        let held = if is(kid, items) || unseen(kid) { 0 } else { held(kid, items, depth) };
        let attrs = attributes(kid);
        let copied = attrs.iter().map(|a| a.name.local.len() + a.value.len()).sum::<usize>().saturating_mul(held);
        let Some(tag) = name(kid).filter(|_| held > 0 && copied <= COPIED.saturating_sub(self.copied)) else { return vec![kid.clone()] };
        self.copied += copied;
        let shell = || element(tag.clone(), attrs.clone());
        let inside = std::mem::take(&mut *kid.children.borrow_mut());
        let each: Vec<Handle> = inside.iter().flat_map(|k| self.parts(k, items, depth + 1)).collect();
        let each = each.into_iter();
        each.map(|part| {
            let shell = shell();
            if !is(&part, items) {
                put(&shell, part);
                return shell;
            }
            for k in std::mem::take(&mut *part.children.borrow_mut()) {
                put(&shell, k);
            }
            put(&part, shell);
            part
        })
        .collect()
    }

    /// Whether anything in `node` is seen: words, or a picture.
    fn says(&mut self, node: &Handle) -> bool {
        // What's to be looked at, and, after what's in each, that there was nothing in it.
        let mut todo = vec![(node.clone(), false)];
        while let Some((n, done)) = todo.pop() {
            let at = Rc::as_ptr(&n);
            if done {
                self.says.insert(at, (n, false));
                continue;
            }
            work::steps(1);
            match self.says.get(&at).map(|(_, says)| *says).or_else(|| says_itself(&n)) {
                Some(true) => {
                    self.says.insert(at, (n, true));
                    self.says.extend(todo.into_iter().filter(|(_, in_it)| *in_it).map(|(n, _)| (Rc::as_ptr(&n), (n, true))));
                    return true;
                }
                Some(false) => {}
                None => {
                    todo.push((n.clone(), true));
                    todo.extend(n.children.borrow().iter().map(|k| (k.clone(), false)));
                }
            }
        }
        false
    }
}

/// The number an item says it has.
fn value(item: &Handle) -> Option<i32> {
    attributes(item).iter().find(|a| &*a.name.local == "value").and_then(|a| number(&a.value))
}

/// How many parts `node` comes apart in, when an item of the list is in it, in what only says how it
/// looks or groups it; `0` when none is.
fn held(node: &Handle, items: &[LocalName], depth: usize) -> usize {
    let groups = |n: &LocalName| {
        matches!(
            &**n,
            "div"
                | "section"
                | "article"
                | "aside"
                | "header"
                | "footer"
                | "main"
                | "nav"
                | "form"
                | "p"
                | "span"
                | "font"
                | "a"
                | "b"
                | "strong"
                | "i"
                | "em"
                | "u"
                | "s"
                | "strike"
                | "del"
                | "ins"
                | "small"
                | "big"
                | "center"
        )
    };
    work::steps(1);
    if depth >= DEEPEST || !name(node).is_some_and(groups) {
        return 0;
    }
    let (mut parts, mut any) = (0usize, false);
    for k in node.children.borrow().iter() {
        let inside = if is(k, items) { 1 } else { held(k, items, depth + 1) };
        any |= inside > 0;
        parts = parts.saturating_add(inside.max(1));
    }
    if any { parts } else { 0 }
}

/// Whether something in `node` is seen, or nothing is, by itself alone; `None`: what's in it says.
fn says_itself(node: &Handle) -> Option<bool> {
    match &node.data {
        _ if unseen(node) => Some(false),
        Element { name, .. } => match &*name.local {
            "img" | "svg" => Some(true),
            "style" | "script" | "template" | "title" | "head" => Some(false),
            _ => None,
        },
        html2text::Comment { .. } => Some(false),
        _ if super::built::has_words(node) => Some(true),
        _ => None,
    }
}

fn name(node: &Handle) -> Option<&LocalName> {
    match &node.data {
        Element { name, .. } => Some(&name.local),
        _ => None,
    }
}

fn is(node: &Handle, names: &[LocalName]) -> bool {
    name(node).is_some_and(|n| names.contains(n))
}

fn attributes(node: &Handle) -> Vec<Attribute> {
    match &node.data {
        Element { attrs, .. } => attrs.borrow().clone(),
        _ => Vec::new(),
    }
}

/// What's hidden where it's written: an item takes no number then.
fn unseen(node: &Handle) -> bool {
    let Element { attrs, .. } = &node.data else { return false };
    attrs.borrow().iter().filter(|a| a.name.local == local_name!("style")).any(|a| {
        let hides =
            |d: &str| d.split_once(':').is_some_and(|(p, v)| p.trim().eq_ignore_ascii_case("display") && v.trim().eq_ignore_ascii_case("none"));
        work::steps(a.value.len());
        crate::css::pieces(&a.value).any(hides)
    })
}

fn element(name: LocalName, attrs: Vec<Attribute>) -> Handle {
    Node::new(Element {
        name: QualName::new(None, ns!(html), name),
        attrs: RefCell::new(attrs),
        template_contents: RefCell::new(None),
        mathml_annotation_xml_integration_point: false,
    })
}

/// `kid`, put in `into`.
fn added(into: &Handle, kid: Handle) -> Handle {
    put(into, kid.clone());
    kid
}

fn put(into: &Handle, kid: Handle) {
    kid.parent.set(Some(Rc::downgrade(into)));
    into.children.borrow_mut().push(kid);
}

#[cfg(test)]
mod tests {
    use crate::html_to_rich;

    fn lines(html: &str) -> Vec<String> {
        let all = html_to_rich(html).into_iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string());
        all.filter(|l| !l.is_empty()).collect()
    }

    /// What was in a list but in no item of it was left out of the message: HTML's own groups of a
    /// `<dl>` whole. (Checked against a browser.)
    #[test]
    fn what_is_in_a_list_is_shown() {
        for (html, seen) in [
            ("<dl><div><dt>a</dt><dd>b</dd></div><div><dt>c</dt><dd>d</dd></div></dl>", vec!["a", "  b", "c", "  d"]),
            ("<dl>w<dt>a</dt>x<dd>b</dd></dl>", vec!["w", "a", "x", "  b"]),
            ("<ol>w1 text</ol>", vec!["  w1 text"]),
            ("<ol>w<li>a</li>x<li>b</li></ol>", vec!["  w", "1. a", "  x", "2. b"]),
            ("<ol start=4><li>a</li><p>x</p><li style='display:none'>no</li><li>b</li></ol>", vec!["4. a", "  x", "5. b"]),
            ("<ol><b><li>a</li></b><li>b</li></ol>", vec!["1. a", "2. b"]),
            ("<ol><a href='https://l.example/'><li>a</li>x</a><li>b</li></ol>", vec!["1. a", "  x", "2. b"]),
            ("<ul><ul><li>a</li></ul><li>b</li></ul>", vec!["  • a", "• b"]),
            ("<ul>\n<li>a</li>\n<ol><li>b</li><ul><li>c</li></ul></ol>\n<li>d</li></ul>", vec!["• a", "  1. b", "     • c", "• d"]),
            ("<ol><li style='display:none'>no</li><ul><li>a</li></ul><li>b</li></ol>", vec!["  • a", "1. b"]),
            // What's in no item is read as it stands, a sentence on one line.
            (
                "<ol><li>One</li>Hello <b>bold</b> world, see <a href='https://a.example'>this</a>.<li>Two</li></ol>",
                vec!["1. One", "  Hello bold world, see this.", "2. Two"],
            ),
            // Numbers of its own (read again in the list each was put in, for ever).
            ("<ol><li>a</li><li value=7>b</li><li>c</li></ol>", vec!["1. a", "7. b", "8. c"]),
            ("<ol reversed><li>x</li><li>y</li><li value=9>z</li><li>w</li></ol>", vec!["4. x", "3. y", "9. z", "8. w"]),
            ("<ul><li value=7>a</li></ul>", vec!["• a"]),
            ("<ul><li>a</li><br><li>b</li><br>x<br>y</ul>", vec!["• a", "• b", "  x", "  y"]),
            // A browser reads a number with something after it, and none of what's hidden.
            ("<ol><li value='3abc'>a</li><li>b</li></ol>", vec!["3. a", "4. b"]),
            ("<ol start='4x'><li>a</li><li>b</li></ol>", vec!["4. a", "5. b"]),
            ("<ol start=' 4'><li>a</li></ol>", vec!["4. a"]),
            ("<ol><li>a</li><li value=9 style='display:none'>no</li><li>c</li></ol>", vec!["1. a", "2. c"]),
            ("<ol><li>a</li><b style='display:none'><li value=9>no</li></b><li>c</li></ol>", vec!["1. a", "2. c"]),
            ("<ol><section><li>a</li></section><li>b</li></ol>", vec!["1. a", "2. b"]),
            // A rule for lists in items hides none that's only after one.
            ("<style>li ul{display:none}</style><ul><li>a</li><ul><li>b</li></ul></ul>", vec!["• a", "  • b"]),
            // As it was: nothing beside the items but what isn't seen.
            ("<ol> <!-- w --><li>a</li><br> <style>b{}</style><span></span><li>b</li></ol>", vec!["1. a", "2. b"]),
        ] {
            assert_eq!(lines(html), seen, "{html}");
        }
        // Linked and bold still, and in what's read as text and for a preview too.
        let linked = html_to_rich("<ol><a href='https://l.example/'><b><li>a</li></b></a></ol>");
        assert!(linked.iter().flatten().any(|s| s.text == "a" && s.bold && s.link.is_some()), "{linked:?}");
        assert!(crate::html_to_text("<ol>w<li>a</li></ol>").contains('w'));
        assert!(crate::html::html_to_words("<dl><div><dt>a</dt><dd>b</dd></div></dl>").contains('b'));
    }

    /// No empty line comes of what's in no item: lines set in with a list, or a hidden paragraph.
    #[test]
    fn what_is_in_no_item_adds_no_empty_line() {
        for (html, lines) in [
            ("<ul><div>Just</div><div>used as</div><div>indent</div></ul>", 3),
            ("<ol><li>One</li><p style='display:none'>no</p><li>Two</li></ol>", 2),
        ] {
            let rich = html_to_rich(html);
            assert_eq!(rich.len(), lines, "{html}: {rich:?}");
        }
    }

    /// What has the attribute `hidden` was shown where a message has no layout.
    #[test]
    fn the_attribute_hidden_hides() {
        for html in ["<b hidden>no</b>after", "<p hidden>no<b>no</b></p>after", "<div HIDDEN style='color:red'>no</div>after"] {
            assert_eq!(lines(html), ["after"], "{html}");
        }
        assert_eq!(lines("<p hidden style='display:block'>seen</p>after"), ["seen", "after"]);
    }

    /// A title written with kept line breaks lost the start of a line with something raised in it,
    /// and showed `###` before others.
    #[test]
    fn a_titles_kept_lines_are_all_its() {
        let html = "<h3><pre>one\n  two <sup>2</sup> more\r\n\r\nthree <i>3</i></pre></h3><p>after</p>";
        assert_eq!(lines(html), ["one", "  two 2 more", "three 3", "after"]);
        let rich = html_to_rich(html);
        assert!(rich.iter().take(4).flatten().all(|s| s.heading == 3), "{rich:?}");
        assert_eq!(lines("<h2>one\ntwo\n <b>three</b> # four</h2>"), ["one two three # four"]);
    }

    /// Any lists one in another, with anything between their items, keep every word, in order.
    #[test]
    fn no_list_loses_a_word() {
        let mut seed = 11u64;
        let mut any = move |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        fn part(any: &mut impl FnMut(u64) -> u64, words: &mut usize, depth: usize) -> String {
            let n = any(3) + 1;
            (0..n)
                .map(|_| {
                    let tags = ["ol", "ul", "dl", "li", "dt", "dd", "div", "b", "p", "font", "pre", "h3"];
                    match tags.get(any(20) as usize).filter(|_| depth > 0) {
                        Some(tag) => {
                            let own = ["", "", "", " value=7", " value=1", " start=3", " reversed"][any(7) as usize];
                            format!("<{tag}{own}>{}</{tag}>", part(any, words, depth - 1))
                        }
                        None => {
                            *words += 1;
                            format!("w{words} ")
                        }
                    }
                })
                .collect()
        }
        for _ in 0..3_000 {
            let mut words = 0;
            let html = part(&mut any, &mut words, 6);
            // (Stopped, should it go on for ever: it takes the computer's memory.)
            let seen = mailcraft_model::work::linear(html.len() + 2_000, || lines(&html)).join(" ");
            let seen: Vec<&str> = seen.split_whitespace().filter(|w| w.starts_with('w')).collect();
            assert_eq!(seen, (1..=words).map(|i| format!("w{i}")).collect::<Vec<_>>(), "{html}");
        }
    }

    /// What holds too much to be written again around each item is read as it stands.
    #[test]
    fn items_in_what_is_too_long_to_repeat_keep_their_words() {
        let words: Vec<String> = (0..300).map(|i| format!("w{i}")).collect();
        let items: String = words.iter().map(|w| format!("<li>{w}</li>")).collect();
        let html = format!("<ol><b style='{}'>{items}</b><li>end</li></ol>", "color:red;".repeat(1_000));
        let seen = lines(&html).join(" ");
        assert!(words.iter().chain([&"end".to_string()]).all(|w| seen.split_whitespace().any(|s| s == w)), "{seen}");
    }

    /// Hostile: items deep in what holds them, lists in lists, each with words between.
    #[test]
    fn lists_take_work_in_proportion() {
        for html in [
            format!("<ol>{}</ol>", "<b><i><u><s><li>a</li>x</s></u></i></b>".repeat(3_000)),
            format!("<ol>{}</ol>", "<li>a</li>x".repeat(8_000)),
            format!("{}{}", "<ol>x<li>".repeat(60), "<ol>y<li>a</li></ol>".repeat(3_000)),
            format!("<ol>{}{}", "<b>".repeat(200), "<li>a".repeat(8_000)),
            format!("<dl>{}</dl>", "<div><dt>a</dt><dd>b</dd></div>".repeat(5_000)),
            format!("<ol reversed>{}</ol>", "<li value=7>a</li>".repeat(8_000)),
            format!("{}a", "<ol reversed><li value=7>".repeat(60)),
            // A style written again around each item, and lists in lists looked through to their end.
            format!("<ol><b style='{}'>{}</b></ol>", "color:red;".repeat(6_000), "<li>a</li>".repeat(6_000)),
            format!("<ol>{}</ol>", format!("<b style='{}'>{}</b>", "color:red;".repeat(400), "<li>a</li>".repeat(400)).repeat(20)),
            format!("{}a", "<ul>".repeat(60) + &"<div style='color:red;background:white;margin:0'></div>".repeat(3_000)),
        ] {
            let _ = mailcraft_model::work::linear(html.len(), || html_to_rich(&html));
        }
    }
}
