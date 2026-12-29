//! The rules that apply to an element made one style, its own among them, as CSS weighs them; and
//! kept, as most elements of a message have one that others have too.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Decl, El, MAX_DECLS, Rule, Sheet};

/// The styles kept at most, and the rules one was made of.
const KNOWN_MAX: usize = 512;
const RULES_MAX: usize = 4_096;

/// Styles made so far, by the rules they're made of and the element's own.
pub(super) type Known = HashMap<(Vec<usize>, String), Arc<str>>;

/// What decides whether an element is seen: kept of a block with more declarations than are read
/// ([`MAX_DECLS`]), wherever in it they are.
const HIDES: &[&str] = &[
    "display",
    "visibility",
    "opacity",
    "font",
    "font-size",
    "text-indent",
    "overflow",
    "overflow-x",
    "overflow-y",
    "height",
    "min-height",
    "max-height",
    "width",
    "min-width",
    "max-width",
    "position",
    "left",
    "top",
    "mso-hide",
];

/// `decls`, of a block with no end of them: of each property the ones that count, and the last
/// [`MAX_DECLS`] of those, what hides an element always among them (`display: none !important`
/// with three hundred of anything after it wasn't read, and hid what it's for from everyone told).
pub(super) fn most(mut decls: Vec<Decl>) -> Vec<Decl> {
    if decls.len() <= MAX_DECLS {
        return decls;
    }
    // Where each property is first, with the last it's given: one is written over the other.
    let mut at: HashMap<(String, bool), usize> = HashMap::new();
    let mut kept: Vec<Decl> = Vec::new();
    for d in decls.drain(..) {
        match at.get(&(d.prop.clone(), d.important)).and_then(|i| kept.get_mut(*i)) {
            Some(first) => first.value = d.value,
            None => {
                at.insert((d.prop.clone(), d.important), kept.len());
                kept.push(d);
            }
        }
    }
    let hides = |d: &Decl| HIDES.contains(&d.prop.as_str());
    let others = kept.iter().filter(|d| !hides(d)).count();
    let mut over = others.saturating_sub(MAX_DECLS.saturating_sub(kept.len() - others));
    kept.retain(|d| {
        let left = !hides(d) && over > 0;
        over -= usize::from(left);
        !left
    });
    kept
}

/// The rules without those whose block is there before them and after them: what one of those
/// sets, the other sets again (two thousand selectors of one block, as many copies of it for each
/// element: seconds for a message of 6 KB).
fn needed<'r>(rules: &[&'r Rule]) -> Vec<&'r Rule> {
    let mut last: HashMap<*const Decl, usize> = HashMap::new();
    for (i, r) in rules.iter().enumerate() {
        last.insert(r.decls.as_ptr(), i);
    }
    let mut had = std::collections::HashSet::new();
    let all = rules.iter().enumerate();
    all.filter(|(i, r)| last.get(&r.decls.as_ptr()) == Some(i) || had.insert(r.decls.as_ptr())).map(|(_, r)| *r).collect()
}

/// A style as it's put together: each property where it was first set, with what it was set to
/// last.
#[derive(Default)]
struct Style<'d> {
    at: HashMap<&'d str, usize>,
    set: Vec<(&'d str, &'d str)>,
}

impl<'d> Style<'d> {
    fn set(&mut self, decls: impl Iterator<Item = &'d Decl>) {
        for d in decls {
            match self.at.get(d.prop.as_str()).and_then(|i| self.set.get_mut(*i)) {
                Some(had) => had.1 = &d.value,
                None => {
                    self.at.insert(&d.prop, self.set.len());
                    self.set.push((&d.prop, &d.value));
                }
            }
        }
    }
}

impl Sheet {
    /// The `style` of the last element of `chain` with the rules that apply to it in it, its
    /// `own` among them; `None` when none does.
    pub(crate) fn written(&self, chain: &[El], before: &[Vec<El>], own: &str) -> Option<Arc<str>> {
        if self.is_empty() {
            return None;
        }
        let matched = self.counted(self.matched(chain, before));
        if matched.is_empty() {
            return None;
        }
        let key = (matched.iter().map(|r| r.order).collect::<Vec<_>>(), own.to_string());
        if let Some(had) = self.known.borrow().get(&key) {
            return Some(had.clone());
        }
        let rules = needed(&matched);
        let of = |important: bool| rules.iter().flat_map(|r| r.decls.iter()).filter(move |d| d.important == important);
        let own = if self.reads_all() { super::hiding_declarations(own) } else { super::declarations(own) };
        let mut style = Style::default();
        style.set(of(false));
        if self.reads_all() {
            style.set(own.iter().filter(|d| !d.important));
            style.set(of(true));
            style.set(own.iter().filter(|d| d.important));
        } else {
            // (As the layout reads it: a sheet's `!important` over all of an element's own.)
            style.set(own.iter());
            style.set(of(true));
        }
        let written: Arc<str> = style.set.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; ").into();
        let mut known = self.known.borrow_mut();
        if known.len() < KNOWN_MAX && key.0.len() < RULES_MAX && key.1.len() < RULES_MAX {
            known.insert(key, written.clone());
        }
        Some(written)
    }
}
