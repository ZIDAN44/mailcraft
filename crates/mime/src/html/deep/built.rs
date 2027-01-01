//! The limits on nesting held against what the text converter's parser made of a message, before
//! the slow part: whatever its HTML is read as elsewhere, this is what takes the time.

use std::io::Write;

use html2text::config::Config;
use html2text::render::TextDecorator;
use html2text::{Comment, Element, Handle, RcDom, RenderTree};
use html5ever::{Attribute, QualName, local_name, ns};

use super::{ENOUGH, MAX_BOXES, MAX_TABLES, MAX_THROUGH, marks, open};

/// What `config` makes of `html`; `None` when it's nested past the limits for lines of `width`
/// letters ([`super::too_deep`], [`super::leaves_room`]), to be read flat.
pub(crate) fn built<D: TextDecorator>(config: &Config<D>, html: &str, width: Option<usize>) -> Option<RenderTree> {
    let dom = config.parse_html(html.as_bytes()).ok()?;
    hide(&dom);
    let within = |dom: &RcDom| width.is_none_or(|width| within(dom, width));
    (within(&dom) && (!super::lists::keep_all(&dom) || within(&dom))).then(|| config.dom_to_render_tree(&dom).ok()).flatten()
}

/// Hides what has the attribute `hidden`, which the converter shows: as a browser does, unless its
/// style says how it's shown.
fn hide(dom: &RcDom) {
    let mut todo = vec![dom.document.clone()];
    while let Some(node) = todo.pop() {
        mailcraft_model::work::steps(1);
        if let Element { name, attrs, .. } = &node.data
            && &*name.local != "marquee"
        {
            let mut attrs = attrs.borrow_mut();
            let shows =
                |style: &str| crate::css::pieces(style).any(|d| d.split_once(':').is_some_and(|(p, _)| p.trim().eq_ignore_ascii_case("display")));
            if attrs.iter().any(|a| &*a.name.local == "hidden") && !attrs.iter().any(|a| &*a.name.local == "style" && shows(&a.value)) {
                attrs.retain(|a| &*a.name.local != "style");
                let name = QualName::new(None, ns!(), local_name!("style"));
                attrs.push(Attribute { name, value: "display:none".into() });
            }
        }
        todo.extend(node.children.borrow().iter().cloned());
    }
}

/// What's around an element, itself included: tables, boxes, quotes and lists, and the letters
/// those take of a line; those that strike its words out, and those that say how they look.
#[derive(Clone, Copy, Default)]
struct Around {
    tables: usize,
    boxes: usize,
    quotes: usize,
    taken: usize,
    struck: usize,
    styled: usize,
}

/// Whether the tree is nested within the limits.
fn within(dom: &RcDom, width: usize) -> bool {
    let most = width.saturating_sub(ENOUGH);
    let mut takes = 0usize;
    let mut todo: Vec<(Handle, Around)> = vec![(dom.document.clone(), Around::default())];
    while let Some((node, mut a)) = todo.pop() {
        match &node.data {
            Element { name, attrs, .. } => {
                let name = &*name.local;
                let says = || attrs.borrow().iter().any(|at| matches!(&*at.name.local, "style" | "color" | "bgcolor" | "href"));
                a.tables += usize::from(name == "table");
                a.boxes += usize::from(matches!(name, "div" | "blockquote"));
                a.quotes += usize::from(open::QUOTES.contains(&name));
                a.taken += marks(name);
                a.struck += usize::from(matches!(name, "s" | "del"));
                a.styled += usize::from(open::styled(name, "") || says());
            }
            Comment { .. } => {}
            _ if a.struck > 0 || (a.quotes > 0 && a.styled > 0) => {
                let long = length(&node);
                takes = takes.saturating_add(open::STRUCK.saturating_mul(a.struck).saturating_mul(long));
                takes = takes.saturating_add(open::QUOTED.saturating_mul(a.quotes).saturating_mul(a.styled));
            }
            _ => {}
        }
        if a.tables > MAX_TABLES || a.boxes > MAX_BOXES || a.taken > most || takes > MAX_THROUGH {
            return false;
        }
        todo.extend(node.children.borrow().iter().map(|kid| (kid.clone(), a)));
    }
    true
}

/// Whether a text has more than spaces.
pub(super) fn has_words(text: &Handle) -> bool {
    words(text).bytes().any(|b| !b.is_ascii_whitespace())
}

/// What a text says, as it would be written.
pub(super) fn words(text: &Handle) -> String {
    let mut out = Vec::new();
    // (Written to memory, which takes all.)
    let _ = text.serialize(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// The bytes of a text. (The converter's crate keeps the text itself to itself, but writes it.)
fn length(text: &Handle) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, written: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(written.len());
            Ok(written.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    // (Written to a count, which takes all.)
    let _ = text.serialize(&mut count);
    count.0
}
