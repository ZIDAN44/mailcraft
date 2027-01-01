//! The rules that apply to an element made one style, its own among them, as CSS weighs them; and
//! kept, as most elements of a message have one that others have too.

use std::collections::HashMap;
use std::sync::Arc;

use super::pieces::closed;
use super::{Decl, El, MAX_DECLS, Rule, Sheet, work};

/// The styles kept at most, and the rules one was made of.
const KNOWN_MAX: usize = 512;
const RULES_MAX: usize = 4_096;

/// What was made so far.
#[derive(Debug, Default)]
pub(super) struct Known {
    /// Styles, by the rules they're made of and the element's own.
    styles: HashMap<(Arc<[usize]>, String), Arc<str>>,
    /// What rules make together, by those rules: put together once for all the elements that
    /// have them, whatever their own styles are (each with one of its own, two thousand rules
    /// were put together again for each of eight thousand elements: 12 seconds).
    rules: HashMap<Arc<[usize]>, Arc<Together>>,
}

/// What rules set together: of each property the last, what's marked `!important` apart.
#[derive(Debug, Default)]
struct Together {
    plain: Vec<Decl>,
    important: Vec<Decl>,
}

impl Together {
    fn of(rules: &[&Rule]) -> Together {
        let of = |important: bool| {
            let mut style = Style::default();
            style.set(rules.iter().flat_map(|r| r.decls.iter()).filter(move |d| d.important == important));
            style.set.into_iter().flatten().map(|(p, v)| Decl { prop: p.to_string(), value: v.to_string(), important }).collect()
        };
        Together { plain: of(false), important: of(true) }
    }
}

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

/// A style as it's put together: each property where it was last set, as what sets several at
/// once (`margin`) counts over those before it alone (a sheet's `margin-bottom` kept the place of
/// one after the element's own `margin: 0`, which then took its room away).
#[derive(Default)]
struct Style<'d> {
    at: HashMap<&'d str, usize>,
    /// `None` where one set again later was.
    set: Vec<Option<(&'d str, &'d str)>>,
}

impl<'d> Style<'d> {
    fn set(&mut self, decls: impl Iterator<Item = &'d Decl>) {
        for d in decls {
            if let Some(had) = self.at.insert(&d.prop, self.set.len()).and_then(|i| self.set.get_mut(i)) {
                *had = None;
            }
            self.set.push(Some((&d.prop, &d.value)));
        }
    }
}

impl Sheet {
    /// The sheet, with what says whether declarations could hide something: for the elements there
    /// may be no time for all of its rules for.
    pub(crate) fn hiding_by(self, hides: super::Hides) -> Sheet {
        Sheet { hides: Some(hides), ..self }
    }

    /// What of its rules hides something, and what shows it again, for the elements there was no
    /// time for all of them for: what's hidden there is still left out, and told of. `None` when
    /// nothing is, of this one itself, and as it's read for an agent (which is told that not all
    /// was read).
    fn only_hiding(&self) -> Option<&Sheet> {
        let made = self.only_hiding.get_or_init(|| {
            let could_hide = self.hides?;
            let hides = |d: &Decl| could_hide(&super::hiding_declarations(&format!("{}:{}", d.prop, d.value)));
            // (Each block once, however many selectors it's for.)
            let mut blocks: HashMap<*const Decl, Arc<[Decl]>> = HashMap::new();
            let mut props = std::collections::HashSet::new();
            for r in &self.rules {
                if blocks.insert(r.decls.as_ptr(), Arc::new([])).is_none() {
                    props.extend(r.decls.iter().filter(|d| hides(d)).map(|d| d.prop.as_str()));
                }
            }
            for r in &self.rules {
                if let Some(of) = blocks.get_mut(&r.decls.as_ptr()).filter(|of| of.is_empty()) {
                    *of = r.decls.iter().filter(|d| props.contains(d.prop.as_str())).cloned().collect();
                }
            }
            let mut sheet = Sheet { work: work::Work::little(), only_hiding: None.into(), ..Sheet::default() };
            for r in &self.rules {
                if let Some(decls) = blocks.get(&r.decls.as_ptr()).filter(|d| !d.is_empty()) {
                    sheet.add(r.parts.clone(), decls.clone(), r.doubted);
                }
            }
            Some(Box::new(sheet))
        });
        made.as_deref()
    }

    /// The `style` of the last element of `chain` with the rules that apply to it in it, its
    /// `own` among them; `None` when none does.
    pub(crate) fn written(&self, chain: &[El], before: &[Vec<El>], own: &str) -> Option<Arc<str>> {
        if self.is_empty() {
            return None;
        }
        if self.work.over() {
            return self.only_hiding()?.written(chain, before, own);
        }
        let matched = self.counted(self.matched(chain, before));
        if matched.is_empty() {
            return None;
        }
        let those: Arc<[usize]> = matched.iter().map(|r| r.order).collect();
        let key = (those.clone(), own.to_string());
        if let Some(had) = self.known.borrow().styles.get(&key) {
            // (What's written is read again, each time it's written.)
            return self.work.take(work::written(had)).then(|| had.clone());
        }
        let had = self.known.borrow().rules.get(&those).cloned();
        let together = match had {
            Some(had) => had,
            None => {
                let rules = needed(&matched);
                if !self.work.take(rules.iter().map(|r| r.decls.len()).fold(0, usize::saturating_add).saturating_mul(work::DECLARATION)) {
                    return None;
                }
                let made = Arc::new(Together::of(&rules));
                let known = &mut self.known.borrow_mut().rules;
                if known.len() < KNOWN_MAX && those.len() < RULES_MAX {
                    known.insert(those, made.clone());
                }
                made
            }
        };
        let of = |important: bool| if important { together.important.iter() } else { together.plain.iter() };
        let set = together.plain.len().saturating_add(together.important.len());
        if !self.work.take(own.len().saturating_add(set.saturating_mul(work::DECLARATION))) {
            return None;
        }
        let own = if self.reads_all() { super::hiding_declarations(own) } else { super::declarations(own) };
        let mut style = Style::default();
        style.set(of(false));
        style.set(own.iter().filter(|d| !d.important));
        style.set(of(true));
        style.set(own.iter().filter(|d| d.important));
        let written: Arc<str> = style.set.iter().flatten().map(|(k, v)| format!("{k}: {}", closed(v))).collect::<Vec<_>>().join("; ").into();
        if !self.work.take(work::written(&written)) {
            return None;
        }
        let known = &mut self.known.borrow_mut().styles;
        if known.len() < KNOWN_MAX && key.0.len() < RULES_MAX && key.1.len() < RULES_MAX {
            known.insert(key, written.clone());
        }
        Some(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found in review: a table of 700 rows out of Excel lost its colours after 5,918 cells: the
    /// same style written again was counted as dear as one made anew.
    #[test]
    fn a_big_table_keeps_its_colours() {
        let long: String = (0..16).map(|n| format!("mso-setting-{n}:General, as Excel writes;")).collect();
        let sheet = Sheet::parse(&format!("td{{{long}}}.xl65{{color:red;font-weight:700}}"));
        let cell = [El { tag: "td".into(), classes: vec!["xl65".into()], ..El::default() }];
        let coloured = (0..20_000).filter(|_| sheet.written(&cell, &[], "border-left:none").is_some_and(|s| s.contains("color: red")));
        assert_eq!(coloured.count(), 20_000);
    }

    /// A property set again is where it was set last, as `margin` and `margin-bottom` count by
    /// which comes after: a sheet's rule for one took away the room an element gave itself.
    #[test]
    fn a_property_counts_where_its_last_set() {
        let p = [El { tag: "p".into(), ..El::default() }];
        for (sheet, own, written) in [
            ("p{margin-bottom:1rem;color:red}", "margin:0;margin-bottom:16px", "color: red; margin: 0; margin-bottom: 16px"),
            ("p{padding-top:1px}p{padding:0}p{padding-top:9px}", "", "padding: 0; padding-top: 9px"),
            ("p{margin:0 !important}", "margin-bottom:16px", "margin-bottom: 16px; margin: 0"),
        ] {
            assert_eq!(Sheet::parse(sheet).written(&p, &[], own).as_deref(), Some(written), "{sheet} {own}");
        }
    }

    /// Found in review: once a message's styles had taken all the time there is, what a rule hides
    /// after that was shown in the window, and its notice didn't count it.
    #[test]
    fn whats_hidden_is_still_told_past_the_limit() {
        let el = |tag: &str, class: &str| El { tag: tag.into(), classes: vec![class.into()], ..El::default() };
        let css = "td{color:red;font-size:11pt}.x{DISPLAY:None;color:blue}.y{display:none}div.y{display:block}.z{visibility:hidden}.y{color:red}";
        let sheet = Sheet::parse(css).hiding_by(|d| d.iter().any(|d| matches!(d.value.as_str(), "none" | "hidden")));
        let of = |tag: &str, class: &str| sheet.written(&[el(tag, class)], &[], "margin:0").map(|s| s.to_string());
        assert_eq!(of("td", "a").as_deref(), Some("color: red; font-size: 11pt; margin: 0"));
        assert!(sheet.work.take(usize::MAX) && sheet.work.over());
        assert_eq!(of("td", "a"), None);
        assert_eq!(of("td", "x").as_deref(), Some("display: None; margin: 0"));
        assert_eq!(of("td", "z").as_deref(), Some("visibility: hidden; margin: 0"));
        // Shown again by another.
        assert_eq!((of("p", "y").as_deref(), of("div", "y").as_deref()), (Some("display: none; margin: 0"), Some("display: block; margin: 0")));
        // That has a limit of its own.
        assert!(sheet.only_hiding().is_some_and(|s| s.work.take(usize::MAX) && s.only_hiding().is_none()));
        assert_eq!(of("td", "x"), None);
    }
}
