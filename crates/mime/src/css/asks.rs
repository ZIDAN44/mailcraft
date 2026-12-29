//! What a selector asks of an element past its tag, classes and id, as it's read for an AI agent
//! ([`super::seen`], issue #255): its attributes, its place among its siblings (`:nth-child`), and
//! other selectors it is or isn't for (`:is`, `:not`). Each is told once for each element, before
//! any rule is looked at ([`Sheet::meets`]).

use super::selectors::Condition;
use super::{Compound, El, Joined, Sheet};

/// Selectors within selectors, at most (`:not(:is(â€¦))`).
pub(super) const NESTED_MAX: usize = 4;
/// What's looked at for a sheet's sibling combinators and selectors within selectors, at most: each
/// can ask of all the elements before one, and of each of those for all its classes.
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
    pub(super) kind: Kind,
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
    pub(super) fn of(kind: Kind) -> Test {
        let beside = matches!(kind, Kind::Nth { .. } | Kind::NthOf { .. } | Kind::Empty);
        Test { kind, weight: (0, 1, 0), beside }
    }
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

impl Sheet {
    /// Whether a selector goes by how elements are nested: beside each other, or right in one.
    pub(super) fn beside(&self, parts: &[Compound]) -> bool {
        parts.iter().any(|p| p.joined != Joined::Within || self.asked(p).any(|t| t.beside))
    }

    /// Whether the message's elements are asked for their place, and for those before them.
    pub(crate) fn asks_place(&self) -> bool {
        self.asks_beside
    }

    /// Which of the sheet's conditions the last element of `chain` meets, put in it: `attr` gives
    /// its attributes, `before` the elements before each of `chain` in its parent. Told once for
    /// each element: a rule asks it of all those around every element it could be for.
    pub(crate) fn meets<'a>(&self, chain: &mut [El], before: &[Vec<El>], place: Place, attr: impl Fn(&str) -> Option<&'a str>) {
        // (No more than its bits: [`Sheet::asks`].)
        for (n, test) in self.conditions.iter().enumerate().take(64) {
            let Some(me) = chain.last() else { return };
            let at = |last: bool, of_type: bool| match (last, of_type) {
                (false, false) => place.nth,
                (true, false) => place.nth_last,
                (false, true) => place.nth_of_type,
                (true, true) => place.nth_last_of_type,
            };
            // (Those a list asks for come before it: they're told by now.)
            let met = match &test.kind {
                Kind::Attribute(c) => attr(&c.name).is_some_and(|has| c.met(has)),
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
                me.met |= 1 << n;
            }
        }
    }

    /// `steps` more taken, if the sheet hasn't taken too many.
    pub(super) fn step(&self, steps: usize) -> bool {
        let taken = self.steps.get();
        self.steps.set(taken.saturating_add(steps));
        taken < STEPS_MAX
    }

    /// The conditions `part` asks an element to meet.
    pub(super) fn asked(&self, part: &Compound) -> impl Iterator<Item = &Test> {
        let of = part.conditions;
        self.conditions.iter().enumerate().take(64).filter(move |(n, _)| of & (1 << n) != 0).map(|(_, t)| t)
    }

    /// Whether `parts` are for the element at `level` of `chain`, or for its sibling there
    /// (`before[level]`): each part before the last found where the one after it says, whichever
    /// of the elements it could be. (Every way is tried, up to [`STEPS_MAX`] elements for the
    /// sheet; past it, it's for none, and that's told: [`Sheet::unsure`].)
    pub(super) fn fits(&self, parts: &[Compound], chain: &[El], before: &[Vec<El>], level: usize, sibling: Option<usize>) -> bool {
        let Some((last, outer)) = parts.split_last() else { return true };
        if self.steps.get() >= STEPS_MAX {
            return false;
        }
        let beside = before.get(level).map(Vec::as_slice).unwrap_or_default();
        let me = match sibling {
            Some(i) => beside.get(i),
            None => chain.get(level),
        };
        if !me.is_some_and(|e| self.step(1 + last.cost(e)) && last.matches(e)) {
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
