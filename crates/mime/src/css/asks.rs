//! What a selector asks of an element past its tag, classes and id, as it's read for an AI agent
//! ([`super::seen`], issue #255): its attributes, its place among its siblings (`:nth-child`), and
//! other selectors it is or isn't for (`:is`, `:not`). Each is told once for each element, before
//! any rule is looked at ([`Sheet::meets`]).

use super::seen::{Condition, in_name, listed};
use super::{Compound, El, Joined, Sheet};

/// Selectors within selectors, at most (`:not(:is(â€¦))`).
const NESTED_MAX: usize = 4;
/// Elements looked at for a sheet's sibling combinators and selectors within selectors, at most:
/// each can ask of all those before an element.
pub(super) const STEPS_MAX: usize = 10_000_000;

/// (ids, classes, tags), as CSS weighs them.
pub(super) type Weight = (u16, u16, u16);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Attribute(Condition),
    /// `:nth-child(an+b)` and the like: which of its parent's elements it is, from the first or
    /// the last, of all of them or its own tag's.
    Nth {
        a: i32,
        b: i32,
        last: bool,
        of_type: bool,
    },
    /// `:nth-child(an+b of â€¦)`.
    NthOf {
        a: i32,
        b: i32,
        of: Vec<Vec<Compound>>,
    },
    /// Nothing in it, spaces neither.
    Empty,
    /// The page's outermost element.
    Root,
    /// `:is(â€¦)`, `:where(â€¦)`; `:not(â€¦)` when it's to be none of them.
    Any {
        of: Vec<Vec<Compound>>,
        not: bool,
    },
    /// A link with an address.
    Link,
    /// Where the pointer or the keyboard is, or where the reader has been: nowhere, as a message
    /// is read.
    Never,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Test {
    kind: Kind,
    pub(super) weight: Weight,
    /// It goes by how elements are nested: told right only where the tree is a browser's.
    pub(super) beside: bool,
}

/// Which of its parent's elements an element is, counted from one; and whether it holds nothing.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    pub nth: usize,
    pub nth_last: usize,
    pub nth_of_type: usize,
    pub nth_last_of_type: usize,
    pub empty: bool,
}

impl Test {
    fn plain(kind: Kind) -> Test {
        let beside = matches!(kind, Kind::Nth { .. } | Kind::NthOf { .. } | Kind::Empty);
        Test { kind, weight: (0, 1, 0), beside }
    }
}

/// `an+b`, `odd`, `even` or a number, without spaces around it.
fn an_plus_b(text: &str) -> Option<(i32, i32)> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    let number = |t: &str| t.strip_prefix('+').unwrap_or(t).parse::<i32>().ok().filter(|_| !t.starts_with("+-") && !t.starts_with("++"));
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((a, b)) = text.split_once('n') else { return Some((0, number(&text)?)) };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        a => number(a)?,
    };
    let b = match b {
        "" => 0,
        b if b.starts_with(['+', '-']) => number(b)?,
        _ => return None,
    };
    Some((a, b))
}

/// Whether `at` is `aÂ·n + b` for some `n` from nought.
fn is_nth(at: usize, a: i32, b: i32) -> bool {
    let Ok(at) = i64::try_from(at) else { return false };
    let past = at - i64::from(b);
    match i64::from(a) {
        0 => past == 0,
        a => past % a == 0 && past / a >= 0,
    }
}

/// What's in the brackets `text` starts with, and what follows them.
fn bracketed(text: &str) -> Option<(&str, &str)> {
    let mut inside = 0usize;
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match (c, quote) {
            (c, Some(q)) => quote = Some(q).filter(|q| *q != c),
            ('"' | '\'', None) => quote = Some(c),
            ('(', None) => inside += 1,
            (')', None) => {
                inside = inside.checked_sub(1)?;
                if inside == 0 {
                    return Some((text.get(1..i)?, text.get(i + 1..)?));
                }
            }
            _ => {}
        }
    }
    None
}

impl Sheet {
    /// The pseudo-class `text` starts with (past its `:`), the places of what it asks put in
    /// `asks`; and what follows it. `None` when it's one that isn't read.
    pub(super) fn pseudo<'t>(&mut self, text: &'t str, asks: &mut Vec<usize>, nested: usize) -> Option<&'t str> {
        let end = text.find(|c| !in_name(c)).unwrap_or(text.len());
        let (name, rest) = (text.get(..end)?.to_ascii_lowercase(), text.get(end..)?);
        let (inside, rest) = match rest.starts_with('(') {
            true => bracketed(rest).map(|(i, r)| (Some(i), r))?,
            false => (None, rest),
        };
        let nth = |a, b, last, of_type| Kind::Nth { a, b, last, of_type };
        let kinds = match (name.as_str(), inside) {
            ("first-child", None) => vec![nth(0, 1, false, false)],
            ("last-child", None) => vec![nth(0, 1, true, false)],
            ("only-child", None) => vec![nth(0, 1, false, false), nth(0, 1, true, false)],
            ("first-of-type", None) => vec![nth(0, 1, false, true)],
            ("last-of-type", None) => vec![nth(0, 1, true, true)],
            ("only-of-type", None) => vec![nth(0, 1, false, true), nth(0, 1, true, true)],
            ("nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type", Some(which)) => {
                let (last, of_type) = (name.contains("last"), name.contains("type"));
                match which.split_once(" of ") {
                    None => an_plus_b(which).map(|(a, b)| vec![nth(a, b, last, of_type)])?,
                    Some((which, of)) if !last && !of_type => {
                        let (a, b) = an_plus_b(which)?;
                        vec![Kind::NthOf { a, b, of: self.list(of, nested)? }]
                    }
                    Some(_) => return None,
                }
            }
            ("empty", None) => vec![Kind::Empty],
            ("root", None) => vec![Kind::Root],
            ("is" | "where" | "not", Some(of)) => vec![Kind::Any { of: self.list(of, nested)?, not: name == "not" }],
            ("link" | "any-link", None) => vec![Kind::Link],
            ("hover" | "active" | "focus" | "focus-within" | "focus-visible" | "visited" | "target", None) => vec![Kind::Never],
            // What's drawn beside an element's words, not the words (`::before`).
            ("before" | "after", None) if nested == 0 => vec![Kind::Never],
            ("", None) if nested == 0 => {
                let of = rest.strip_prefix(':')?;
                let end = of.find(|c| !in_name(c)).unwrap_or(of.len());
                let drawn = of.get(..end)?.to_ascii_lowercase();
                if !matches!(drawn.as_str(), "before" | "after" | "marker" | "placeholder" | "selection") {
                    return None;
                }
                asks.push(self.asks(Test::plain(Kind::Never))?);
                return of.get(end..);
            }
            _ => return None,
        };
        for kind in kinds {
            let mut test = Test::plain(kind);
            if let Kind::Any { of, .. } | Kind::NthOf { of, .. } = &test.kind {
                let most = of.iter().map(|s| self.weight(s)).max().unwrap_or_default();
                let one = u16::from(matches!(test.kind, Kind::NthOf { .. }));
                test.beside = test.beside || of.iter().any(|s| self.beside(s));
                test.weight = if name == "where" { (0, 0, 0) } else { (most.0, most.1.saturating_add(one), most.2) };
            }
            asks.push(self.asks(test)?);
        }
        Some(rest)
    }

    /// The selectors of a list in a pseudo-class, all of them read.
    fn list(&mut self, text: &str, nested: usize) -> Option<Vec<Vec<Compound>>> {
        if nested >= NESTED_MAX {
            return None;
        }
        listed(text).into_iter().map(|s| self.selector_in(s, nested + 1)).collect()
    }

    /// The place of the condition `text` (`name=value`) on an attribute.
    pub(super) fn attribute(&mut self, text: &str) -> Option<usize> {
        let condition = Condition::read(text)?;
        self.asks(Test::plain(Kind::Attribute(condition)))
    }

    /// Whether a selector goes by how elements are nested: beside each other, or right in one.
    pub(super) fn beside(&self, parts: &[Compound]) -> bool {
        parts.iter().any(|p| p.joined != Joined::Within || p.conditions.iter().any(|n| self.conditions.get(*n).is_some_and(|t| t.beside)))
    }

    /// Whether the message's elements are asked for their place, and for those before them.
    pub(crate) fn asks_place(&self) -> bool {
        self.asks_beside
    }

    /// Which of the sheet's conditions the last element of `chain` meets, put in it: `attr` gives
    /// its attributes, `before` the elements before each of `chain` in its parent. Told once for
    /// each element: a rule asks it of all those around every element it could be for.
    pub(crate) fn meets<'a>(&self, chain: &mut [El], before: &[Vec<El>], place: Place, attr: impl Fn(&str) -> Option<&'a str>) {
        for (n, test) in self.conditions.iter().enumerate() {
            let Some(me) = chain.last() else { return };
            let at = |last: bool, of_type: bool| match (last, of_type) {
                (false, false) => place.nth,
                (true, false) => place.nth_last,
                (false, true) => place.nth_of_type,
                (true, true) => place.nth_last_of_type,
            };
            // (Those a list asks for come before it: they're told by now.)
            let met = match &test.kind {
                Kind::Attribute(c) => attr(&c.name.to_ascii_lowercase()).is_some_and(|has| c.met(has)),
                Kind::Nth { a, b, last, of_type } => is_nth(at(*last, *of_type), *a, *b),
                Kind::NthOf { a, b, of } => {
                    let level = chain.len().saturating_sub(1);
                    let is = |sibling: Option<usize>| of.iter().any(|s| self.fits(s, chain, before, level, sibling));
                    let earlier = before.get(level).map_or(0, Vec::len);
                    is(None) && is_nth((0..earlier).filter(|i| is(Some(*i))).count().saturating_add(1), *a, *b)
                }
                Kind::Empty => place.empty,
                Kind::Root => chain.len() == 1,
                Kind::Any { of, not } => of.iter().any(|s| self.fits(s, chain, before, chain.len().saturating_sub(1), None)) != *not,
                Kind::Link => matches!(me.tag.as_str(), "a" | "area") && attr("href").is_some(),
                Kind::Never => false,
            };
            if met && let Some(me) = chain.last_mut() {
                me.met.push(n);
            }
        }
    }

    /// Whether `parts` are for the element at `level` of `chain`, or for its sibling there
    /// (`before[level]`): each part before the last found where the one after it says, whichever
    /// of the elements it could be. (Every way is tried, up to [`STEPS_MAX`] elements for the
    /// sheet; past it, it's for none, and that's told: [`Sheet::unsure`].)
    pub(super) fn fits(&self, parts: &[Compound], chain: &[El], before: &[Vec<El>], level: usize, sibling: Option<usize>) -> bool {
        let Some((last, outer)) = parts.split_last() else { return true };
        let steps = self.steps.get();
        if steps >= STEPS_MAX {
            return false;
        }
        self.steps.set(steps + 1);
        let beside = before.get(level).map(Vec::as_slice).unwrap_or_default();
        let me = match sibling {
            Some(i) => beside.get(i),
            None => chain.get(level),
        };
        if !me.is_some_and(|e| last.matches(e)) {
            return false;
        }
        if outer.is_empty() {
            return true;
        }
        let earlier = sibling.unwrap_or(beside.len());
        match last.joined {
            Joined::Within => (0..level).rev().any(|l| self.fits(outer, chain, before, l, None)),
            Joined::Child => level.checked_sub(1).is_some_and(|l| self.fits(outer, chain, before, l, None)),
            Joined::Next => earlier.checked_sub(1).is_some_and(|i| self.fits(outer, chain, before, level, Some(i))),
            Joined::After => (0..earlier).rev().any(|i| self.fits(outer, chain, before, level, Some(i))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_counted_as_css_counts_them() {
        for (text, want) in [
            ("2", Some((0, 2))),
            ("+3", Some((0, 3))),
            ("odd", Some((2, 1))),
            (" EVEN ", Some((2, 0))),
            ("n", Some((1, 0))),
            ("-n + 3", Some((-1, 3))),
            ("2n+1", Some((2, 1))),
            ("-2n-1", Some((-2, -1))),
            ("+n", Some((1, 0))),
            ("", None),
            ("x", None),
            ("2n1", None),
            ("+-2", None),
            ("99999999999", None),
        ] {
            assert_eq!(an_plus_b(text), want, "{text}");
        }
        let those = |a, b| (1..=7).filter(|n| is_nth(*n, a, b)).collect::<Vec<_>>();
        assert_eq!(those(0, 2), [2]);
        assert_eq!(those(2, 1), [1, 3, 5, 7]);
        assert_eq!(those(-1, 3), [1, 2, 3]);
        assert_eq!(those(3, -1), [2, 5]);
        assert_eq!(those(1, 0).len(), 7);
        assert_eq!(those(-1, 0), [0usize; 0]);
        assert_eq!(those(i32::MIN, i32::MIN), [0usize; 0]);
    }
}
